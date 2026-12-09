//! PipeWire pods for the offered framerate and the negotiated one.

use pipewire::spa::{
    self,
    param::format::FormatProperties,
    pod::{ChoiceValue, Pod, Property, PropertyFlags, Value},
    utils::{Choice, ChoiceEnum, ChoiceFlags, Fraction},
};

use super::stream_rate::{Rate, StreamRate};

fn range_property(key: FormatProperties, default: u32, min: u32, max: u32) -> Property {
    let fraction = |num| Fraction { num, denom: 1 };
    Property {
        key: key.as_raw(),
        flags: PropertyFlags::empty(),
        value: Value::Choice(ChoiceValue::Fraction(Choice(
            ChoiceFlags::empty(),
            ChoiceEnum::Range {
                default: fraction(default),
                min: fraction(min),
                max: fraction(max),
            },
        ))),
    }
}

/// `VideoFramerate` and `VideoMaxFramerate` as ranges up to the offered rate.
/// The default is the top of the range, so a client with no preference gets
/// the output's full rate and one asking for less gets what it asked for.
pub(super) fn framerate_properties(rate: StreamRate) -> [Property; 2] {
    let max = rate.offered_fps();
    [
        range_property(FormatProperties::VideoFramerate, max, 0, max),
        range_property(FormatProperties::VideoMaxFramerate, max, 1, max),
    ]
}

/// The framerate and maximum framerate of a negotiated raw video format.
pub(super) fn negotiated_rates(param: &Pod) -> Option<(Rate, Rate)> {
    let mut info = spa::param::video::VideoInfoRaw::new();
    info.parse(param).ok()?;
    let rate = |fraction: Fraction| Rate {
        num: fraction.num,
        denom: fraction.denom,
    };
    Some((rate(info.framerate()), rate(info.max_framerate())))
}
