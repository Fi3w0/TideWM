// Gradient tint (experimental): washes the backdrop with a color that fades
// from `top_color` to `bottom_color`. Best as the last stage after a blur.
// Params: top_color (color), bottom_color (color), strength (float, 0 to 1),
//         angle (float, degrees: 0 runs top to bottom, 90 left to right).
// Each color's own alpha scales how much of it is applied.
vec4 tide_effect(vec2 uv) {
    vec4 color = texture2D(tex, uv);
    float turn = angle * 0.01745329252;
    vec2 direction = vec2(sin(turn), cos(turn));
    float along = clamp(dot(uv - 0.5, direction) + 0.5, 0.0, 1.0);
    vec4 wash = mix(top_color, bottom_color, along);
    vec3 rgb = mix(color.rgb, wash.rgb * color.a, strength * wash.a);
    return vec4(rgb, color.a);
}
