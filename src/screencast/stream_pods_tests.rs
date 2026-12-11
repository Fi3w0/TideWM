use super::*;

fn rate() -> StreamRate {
    StreamRate::for_refresh(Some(60_000))
}

fn modifier_property(object: &Object) -> Option<&Property> {
    object
        .properties
        .iter()
        .find(|property| property.key == FormatProperties::VideoModifier.as_raw())
}

fn parse(object: Object) -> Option<ModifierOffer> {
    let bytes = serialize(object).expect("pod serializes");
    modifier_offer(Pod::from_bytes(&bytes).expect("pod parses"))
}

#[test]
fn memfd_buffer_sizes_saturate_instead_of_overflowing() {
    assert_eq!(memfd_layout(1920, 1080), (1920 * 1080 * 4, 1920 * 4));
    assert_eq!(memfd_layout(0, 0), (0, 0));
    assert_eq!(memfd_layout(20_000, 30_000), (i32::MAX, 80_000));
    assert_eq!(memfd_layout(u32::MAX, u32::MAX), (i32::MAX, i32::MAX));
}

#[test]
fn shared_memory_is_always_offered_and_dmabuf_comes_first() {
    let modifiers = [Modifier::Linear, Modifier::Invalid];
    let formats = offered_formats(64, 32, rate(), &modifiers);
    assert_eq!(formats.len(), 2);
    assert!(modifier_property(&formats[0]).is_some());
    assert!(modifier_property(&formats[1]).is_none());

    let shm_only = offered_formats(64, 32, rate(), &[]);
    assert_eq!(shm_only.len(), 1);
    assert!(modifier_property(&shm_only[0]).is_none());
}

#[test]
fn several_modifiers_ask_the_producer_to_fixate() {
    let property = video_format(8, 8, rate(), &[Modifier::Linear, Modifier::Invalid]);
    let property = modifier_property(&property).expect("modifier property");
    assert!(property.flags.contains(PropertyFlags::MANDATORY));
    assert!(property.flags.contains(PropertyFlags::DONT_FIXATE));

    let single = video_format(8, 8, rate(), &[Modifier::Linear]);
    let single = modifier_property(&single).expect("modifier property");
    assert!(single.flags.contains(PropertyFlags::MANDATORY));
    assert!(!single.flags.contains(PropertyFlags::DONT_FIXATE));
}

#[test]
fn modifier_offers_round_trip_through_a_pod() {
    let offer = parse(video_format(
        8,
        8,
        rate(),
        &[Modifier::Linear, Modifier::Invalid, Modifier::Linear],
    ))
    .expect("offer");
    assert!(offer.needs_fixation);
    // The default repeats as the first alternative; it is listed once.
    assert_eq!(offer.modifiers, vec![Modifier::Linear, Modifier::Invalid]);

    let fixed = parse(video_format(8, 8, rate(), &[Modifier::Invalid])).expect("offer");
    assert!(!fixed.needs_fixation);
    assert_eq!(fixed.modifiers, vec![Modifier::Invalid]);

    assert_eq!(parse(video_format(8, 8, rate(), &[])), None);
}

#[test]
fn buffers_param_names_the_data_type_and_dmabuf_omits_sizes() {
    let keys = |object: &Object| -> Vec<u32> {
        object
            .properties
            .iter()
            .map(|property| property.key)
            .collect()
    };
    let memfd = buffers_param(BufferKind::MemFd, 4, 2);
    assert_eq!(
        keys(&memfd),
        vec![
            BUFFERS_BUFFERS,
            BUFFERS_BLOCKS,
            BUFFERS_SIZE,
            BUFFERS_STRIDE,
            BUFFERS_DATA_TYPE
        ]
    );
    let dmabuf = buffers_param(BufferKind::DmaBuf { planes: 2 }, 4, 2);
    assert_eq!(
        keys(&dmabuf),
        vec![BUFFERS_BUFFERS, BUFFERS_BLOCKS, BUFFERS_DATA_TYPE]
    );
    let blocks = dmabuf
        .properties
        .iter()
        .find(|property| property.key == BUFFERS_BLOCKS)
        .map(|property| property.value.clone());
    assert_eq!(blocks, Some(Value::Int(2)));
    let data_type = dmabuf
        .properties
        .iter()
        .find(|property| property.key == BUFFERS_DATA_TYPE)
        .map(|property| property.value.clone());
    let mask = 1 << spa::buffer::DataType::DmaBuf.as_raw();
    assert_eq!(
        data_type,
        Some(Value::Choice(ChoiceValue::Int(Choice(
            ChoiceFlags::empty(),
            ChoiceEnum::Flags {
                default: mask,
                flags: vec![mask],
            },
        ))))
    );
}

#[test]
fn every_offered_pod_serializes() {
    let formats = offered_formats(1920, 1080, rate(), &[Modifier::Linear]);
    let bytes = serialize_all(formats);
    assert_eq!(bytes.len(), 2);
    assert_eq!(as_pods(&bytes).len(), 2);
}

#[test]
fn cursor_meta_param_asks_for_a_sized_cursor_meta() {
    let object = cursor_meta_param();
    assert_eq!(object.type_, SpaTypes::ObjectParamMeta.as_raw());
    assert_eq!(object.id, ParamType::Meta.as_raw());

    // Read the serialized pod back, the way PipeWire sees it.
    let bytes = serialize(object).expect("pod serializes");
    let (_, Value::Object(object)) = PodDeserializer::deserialize_any_from(&bytes).unwrap() else {
        panic!("an object pod");
    };
    let property = |key: u32| {
        object
            .properties
            .iter()
            .find(|property| property.key == key)
            .map(|property| property.value.clone())
            .expect("property present")
    };
    assert_eq!(
        property(spa::sys::SPA_PARAM_META_type),
        Value::Id(Id(spa::sys::SPA_META_Cursor))
    );
    let Value::Choice(ChoiceValue::Int(Choice(_, ChoiceEnum::Range { default, min, max }))) =
        property(spa::sys::SPA_PARAM_META_size)
    else {
        panic!("size is an int range");
    };
    assert!(min < default && default < max);
    assert_eq!(min, 52, "one pixel plus both headers");
}
