// Output shader (scope = output): a simple CRT look with a curved screen,
// scanlines and a vignette.
// Params: curvature (float, 0 to 0.3), scanlines (float, 0 to 1),
//         vignette (float, 0 to 1).
// Uses no clock, so it redraws only when the screen's content changes. Read
// `u_time` for a flicker and the output redraws every frame instead.
vec4 tide_effect(vec2 uv) {
    // Barrel distortion around the centre of the screen.
    vec2 centered = uv * 2.0 - 1.0;
    vec2 bent = centered * (1.0 + curvature * dot(centered, centered));
    vec2 source = bent * 0.5 + 0.5;
    if (source.x < 0.0 || source.x > 1.0 || source.y < 0.0 || source.y > 1.0) {
        return vec4(0.0, 0.0, 0.0, 1.0);
    }
    vec4 color = texture2D(tex, source);
    // One dark line per two physical rows.
    float row = 0.5 + 0.5 * sin(source.y * u_size.y * 3.14159265);
    color.rgb *= 1.0 - scanlines * (1.0 - row);
    // Darken toward the corners.
    color.rgb *= 1.0 - vignette * 0.5 * dot(bent, bent);
    return color;
}
