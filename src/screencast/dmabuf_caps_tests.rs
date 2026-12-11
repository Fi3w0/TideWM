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

#[test]
fn offer_respects_dmabuf_switch_and_capture_exclusions() {
    let export = Arc::new(DmabufExport {
        render_node: PathBuf::from("/dev/dri/renderD128"),
        modifiers: vec![Modifier::Linear],
    });

    assert_eq!(
        offer(Some(Arc::clone(&export)), true, false, false),
        Some(Arc::clone(&export))
    );
    assert_eq!(
        offer(Some(Arc::clone(&export)), true, false, true),
        Some(Arc::clone(&export))
    );
    assert_eq!(offer(Some(Arc::clone(&export)), false, false, false), None);
    assert_eq!(offer(Some(Arc::clone(&export)), false, false, true), None);
    assert_eq!(offer(Some(Arc::clone(&export)), false, true, false), None);
    assert_eq!(offer(Some(Arc::clone(&export)), false, true, true), None);
    assert_eq!(offer(Some(Arc::clone(&export)), true, true, false), None);
    assert_eq!(
        offer(Some(Arc::clone(&export)), true, true, true),
        Some(Arc::clone(&export))
    );
    assert_eq!(offer(None, true, false, false), None);
    assert_eq!(offer(None, true, false, true), None);
}
