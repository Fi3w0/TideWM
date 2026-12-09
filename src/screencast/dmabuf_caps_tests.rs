use smithay::backend::allocator::Format;

use super::*;

#[test]
fn only_argb8888_modifiers_are_offered_in_renderer_order() {
    let formats: FormatSet = [
        Format {
            code: Fourcc::Xrgb8888,
            modifier: Modifier::Linear,
        },
        Format {
            code: Fourcc::Argb8888,
            modifier: Modifier::Invalid,
        },
        Format {
            code: Fourcc::Abgr8888,
            modifier: Modifier::Invalid,
        },
        Format {
            code: Fourcc::Argb8888,
            modifier: Modifier::Linear,
        },
    ]
    .into_iter()
    .collect();
    assert_eq!(
        argb_modifiers(&formats),
        vec![Modifier::Invalid, Modifier::Linear]
    );
    assert!(argb_modifiers(&FormatSet::default()).is_empty());
}
