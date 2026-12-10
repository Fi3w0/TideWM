use super::*;

#[test]
fn the_label_fits_its_text_at_any_scale() {
    for k in [1.0, 1.25, 2.0] {
        let label = draw_label("320 \u{d7} 200".to_string(), k);
        assert_eq!(label.size.1, LABEL_H);
        assert!(label.size.0 > LABEL_PAD * 2);
        assert!(label.size.0 < LABEL_PAD * 2 + LABEL_MAX_TEXT);
    }
}

#[test]
fn a_huge_label_is_cut_to_its_maximum() {
    let label = draw_label("9".repeat(10_000), 1.0);
    assert!(label.size.0 <= LABEL_PAD * 2 + LABEL_MAX_TEXT);
}

#[test]
fn the_label_names_both_sizes() {
    assert_eq!(
        label_text(Size::from((464, 288)), Some((580, 360))),
        "464 \u{d7} 288 (580 \u{d7} 360 px)"
    );
    // The same at scale 1, and the longest sizes still fit the label.
    assert_eq!(
        label_text(Size::from((320, 200)), Some((320, 200))),
        "320 \u{d7} 200 (320 \u{d7} 200 px)"
    );
    assert_eq!(label_text(Size::from((7, 9)), None), "7 \u{d7} 9");
    for k in [1.0, 1.25, 2.0] {
        let text = label_text(Size::from((7680, 4320)), Some((15360, 8640)));
        let label = draw_label(text, k);
        assert!(label.size.0 <= LABEL_PAD * 2 + LABEL_MAX_TEXT, "{k}");
    }
}
