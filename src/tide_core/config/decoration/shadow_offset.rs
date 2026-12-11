pub(super) fn parse_shadow_offset(value: &str) -> Option<(f32, f32)> {
    let trimmed = value
        .trim()
        .trim_start_matches(['{', '[', '('])
        .trim_end_matches(['}', ']', ')']);
    let parts: Vec<&str> = if trimmed.contains('x') {
        trimmed.splitn(2, 'x').collect()
    } else if trimmed.contains(',') {
        trimmed.splitn(2, ',').collect()
    } else {
        trimmed.split_whitespace().collect()
    };
    if parts.len() != 2 {
        return None;
    }
    let x = parts[0].trim().parse::<f32>().ok()?;
    let y = parts[1].trim().parse::<f32>().ok()?;
    (x.is_finite() && y.is_finite()).then(|| {
        (
            super::clamp_f32_warn(x, -512.0, 512.0, "shadow.offset_x"),
            super::clamp_f32_warn(y, -512.0, 512.0, "shadow.offset_y"),
        )
    })
}
