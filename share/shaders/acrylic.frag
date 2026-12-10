// Acrylic finish (experimental), the last stage after blur-h.frag and
// blur-v.frag: adjusts saturation, pulls the blurred backdrop toward
// `tint_color` and lays a fine static grain on top.
// Params: tint_color (color), tint_strength (float, 0 to 1),
//         saturation (float, 1 keeps the colors), grain (float, 0 to 0.2).
// The grain is fixed to the screen pixels and uses no clock, so the effect
// stays idle until the backdrop changes.
float acrylic_noise(vec2 pixel) {
    return fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715))));
}

vec4 tide_effect(vec2 uv) {
    vec4 color = texture2D(tex, uv);
    float luma = dot(color.rgb, vec3(0.2126, 0.7152, 0.0722));
    vec3 rgb = mix(vec3(luma) * color.a, color.rgb, saturation);
    rgb = mix(rgb, tint_color.rgb * color.a, tint_strength);
    rgb += (acrylic_noise(floor(uv * u_size)) - 0.5) * grain * color.a;
    return vec4(rgb, color.a);
}
