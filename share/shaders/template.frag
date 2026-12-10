// Starter window shader (experimental), written by `tidectl shader new`.
// TideWM adds the version header, precision, uniforms, `main`, rounding and
// opacity; this file only defines tide_effect. `tex` is the stage input (the
// backdrop behind the window for the first stage), `uv` runs 0 to 1 across it
// with (0, 0) at the top-left, and the result is premultiplied RGBA.
// Params (set in the shader block): strength (float, 0 to 1),
//         wash_color (color).
// Other uniforms: u_size, u_texel, u_corner_radii, and u_time (reading it
// makes the window redraw every frame, so keep it out of effects you leave on).
vec4 tide_effect(vec2 uv) {
    vec4 color = texture2D(tex, uv);
    vec3 rgb = mix(color.rgb, wash_color.rgb * color.a, strength);
    return vec4(rgb, color.a);
}
