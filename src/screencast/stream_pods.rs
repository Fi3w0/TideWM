//! PipeWire pods a screencast stream offers: its video formats, with and
//! without DMA-BUF modifiers, and the buffer layout for the negotiated one.
//! Plain data in and out so negotiation is tested without a daemon.

use pipewire::spa::{
    self,
    param::{
        format::{FormatProperties, MediaSubtype, MediaType},
        video::VideoFormat,
        ParamType,
    },
    pod::{
        deserialize::PodDeserializer, serialize::PodSerializer, ChoiceValue, Object, Pod,
        PodPropFlags, Property, PropertyFlags, Value,
    },
    utils::{Choice, ChoiceEnum, ChoiceFlags, Id, Rectangle, SpaTypes},
};
use smithay::backend::allocator::Modifier;

use super::{cursor_meta, stream_rate::StreamRate, stream_rate_pod};

/// `SPA_PARAM_BUFFERS_*` keys.
const BUFFERS_BUFFERS: u32 = 1;
const BUFFERS_BLOCKS: u32 = 2;
const BUFFERS_SIZE: u32 = 3;
const BUFFERS_STRIDE: u32 = 4;
const BUFFERS_DATA_TYPE: u32 = 6;

/// How many buffers a stream asks PipeWire for.
const BUFFER_COUNT: i32 = 4;

/// The memory a negotiated stream's buffers live in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BufferKind {
    /// One mapped ARGB8888 plane in a memfd.
    MemFd,
    /// A GBM buffer with this many planes.
    DmaBuf { planes: usize },
}

/// The modifiers a consumer's chosen format carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ModifierOffer {
    /// Every modifier the format still allows, the default first.
    pub(super) modifiers: Vec<Modifier>,
    /// The consumer left the choice to the producer (`DONT_FIXATE`), which
    /// must pick one and offer it back before buffers are allocated.
    pub(super) needs_fixation: bool,
}

/// One `EnumFormat` for BGRA video. With modifiers it offers DMA-BUF in
/// them (a choice the producer fixates when it has more than one); without,
/// it is the shared-memory format.
pub(super) fn video_format(
    width: u32,
    height: u32,
    rate: StreamRate,
    modifiers: &[Modifier],
) -> Object {
    let mut properties = vec![
        spa::pod::property!(FormatProperties::MediaType, Id, MediaType::Video),
        spa::pod::property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        spa::pod::property!(FormatProperties::VideoFormat, Id, VideoFormat::BGRA),
        spa::pod::property!(
            FormatProperties::VideoSize,
            Rectangle,
            Rectangle { width, height }
        ),
    ];
    properties.extend(stream_rate_pod::framerate_properties(rate));
    if let Some(&first) = modifiers.first() {
        let mut flags = PropertyFlags::MANDATORY;
        if modifiers.len() > 1 {
            flags |= PropertyFlags::DONT_FIXATE;
        }
        let raw: Vec<i64> = modifiers.iter().map(|&m| u64::from(m) as i64).collect();
        properties.push(Property {
            key: FormatProperties::VideoModifier.as_raw(),
            flags,
            value: Value::Choice(ChoiceValue::Long(Choice(
                ChoiceFlags::empty(),
                ChoiceEnum::Enum {
                    default: u64::from(first) as i64,
                    alternatives: raw,
                },
            ))),
        });
    }
    Object {
        type_: SpaTypes::ObjectParamFormat.as_raw(),
        id: ParamType::EnumFormat.as_raw(),
        properties,
    }
}

/// The formats a stream offers: DMA-BUF in `modifiers` first when there
/// are any, then shared memory, so a consumer that cannot import DMA-BUF
/// still finds a format.
pub(super) fn offered_formats(
    width: u32,
    height: u32,
    rate: StreamRate,
    modifiers: &[Modifier],
) -> Vec<Object> {
    let mut formats = Vec::with_capacity(2);
    if !modifiers.is_empty() {
        formats.push(video_format(width, height, rate, modifiers));
    }
    formats.push(video_format(width, height, rate, &[]));
    formats
}

/// The `Buffers` param for a negotiated format. DMA-BUF buffers report no
/// size or stride: the allocator picks them per plane.
pub(super) fn buffers_param(kind: BufferKind, width: u32, height: u32) -> Object {
    let (blocks, data_type) = match kind {
        BufferKind::MemFd => (1, spa::buffer::DataType::MemFd),
        BufferKind::DmaBuf { planes } => (
            i32::try_from(planes).unwrap_or(1),
            spa::buffer::DataType::DmaBuf,
        ),
    };
    let mask = 1i32 << data_type.as_raw();
    let mut properties = vec![
        Property::new(BUFFERS_BUFFERS, Value::Int(BUFFER_COUNT)),
        Property::new(BUFFERS_BLOCKS, Value::Int(blocks)),
    ];
    if kind == BufferKind::MemFd {
        let (size, stride) = memfd_layout(width, height);
        properties.push(Property::new(BUFFERS_SIZE, Value::Int(size)));
        properties.push(Property::new(BUFFERS_STRIDE, Value::Int(stride)));
    }
    properties.push(Property::new(
        BUFFERS_DATA_TYPE,
        Value::Choice(ChoiceValue::Int(Choice(
            ChoiceFlags::empty(),
            ChoiceEnum::Flags {
                default: mask,
                flags: vec![mask],
            },
        ))),
    ));
    Object {
        type_: SpaTypes::ObjectParamBuffers.as_raw(),
        id: ParamType::Buffers.as_raw(),
        properties,
    }
}

/// The `Meta` param that asks PipeWire for a `SPA_META_Cursor` in every
/// buffer, sized for a pointer bitmap. The consumer picks a size in the
/// range; a consumer that does not want cursor metadata ignores the param.
pub(super) fn cursor_meta_param() -> Object {
    let (default, min, max) = cursor_meta::offered_sizes();
    let size = |bytes: usize| i32::try_from(bytes).unwrap_or(i32::MAX);
    Object {
        type_: SpaTypes::ObjectParamMeta.as_raw(),
        id: ParamType::Meta.as_raw(),
        properties: vec![
            Property::new(
                spa::sys::SPA_PARAM_META_type,
                Value::Id(Id(spa::sys::SPA_META_Cursor)),
            ),
            Property::new(
                spa::sys::SPA_PARAM_META_size,
                Value::Choice(ChoiceValue::Int(Choice(
                    ChoiceFlags::empty(),
                    ChoiceEnum::Range {
                        default: size(default),
                        min: size(min),
                        max: size(max),
                    },
                ))),
            ),
        ],
    }
}

/// The byte size and row stride of one ARGB8888 MemFd buffer, as the `i32`
/// values `SPA_PARAM_BUFFERS` carries. The arithmetic saturates instead of
/// overflowing: an overflow would panic inside a C callback in debug builds.
/// Real sizes are far below `i32::MAX`.
pub(super) fn memfd_layout(width: u32, height: u32) -> (i32, i32) {
    let stride = u64::from(width) * 4;
    let size = stride.saturating_mul(u64::from(height));
    (
        i32::try_from(size).unwrap_or(i32::MAX),
        i32::try_from(stride).unwrap_or(i32::MAX),
    )
}

/// The modifier property of a negotiated format, `None` for a
/// shared-memory format (or one this parser cannot read, which is then
/// treated as shared memory too).
pub(super) fn modifier_offer(format: &Pod) -> Option<ModifierOffer> {
    let object = format.as_object().ok()?;
    let property = object.find_prop(Id(FormatProperties::VideoModifier.as_raw()))?;
    let (_, value) = PodDeserializer::deserialize_any_from(property.value().as_bytes()).ok()?;
    let raw = match value {
        Value::Long(modifier) => vec![modifier],
        Value::Choice(ChoiceValue::Long(Choice(_, ChoiceEnum::None(modifier)))) => vec![modifier],
        Value::Choice(ChoiceValue::Long(Choice(
            _,
            ChoiceEnum::Enum {
                default,
                alternatives,
            },
        ))) => std::iter::once(default).chain(alternatives).collect(),
        _ => return None,
    };
    let mut modifiers: Vec<Modifier> = Vec::with_capacity(raw.len());
    for modifier in raw.into_iter().map(|m| Modifier::from(m as u64)) {
        if !modifiers.contains(&modifier) {
            modifiers.push(modifier);
        }
    }
    Some(ModifierOffer {
        needs_fixation: property.flags().contains(PodPropFlags::DONT_FIXATE),
        modifiers,
    })
}

/// Serializes a pod object for `connect`/`update_params`.
pub(super) fn serialize(object: Object) -> Option<Vec<u8>> {
    PodSerializer::serialize(std::io::Cursor::new(Vec::new()), &Value::Object(object))
        .ok()
        .map(|(cursor, _)| cursor.into_inner())
}

/// Serializes several objects; empty when any of them fails.
pub(super) fn serialize_all(objects: Vec<Object>) -> Vec<Vec<u8>> {
    objects
        .into_iter()
        .map(serialize)
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

/// Borrows serialized pods as the `&Pod`s PipeWire takes.
pub(super) fn as_pods(bytes: &[Vec<u8>]) -> Vec<&Pod> {
    bytes.iter().filter_map(|b| Pod::from_bytes(b)).collect()
}

#[cfg(test)]
#[path = "stream_pods_tests.rs"]
mod tests;
