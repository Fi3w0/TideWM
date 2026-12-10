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
