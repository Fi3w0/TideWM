// Prism (experimental): a glassy edge. Toward the window's border the
// backdrop is pulled inward like a thick lens, and the red, green and blue
// channels separate slightly. The middle of the window stays clear.
// Params: bend (float, 0 to 0.1, how far the edge pulls the backdrop),
//         split (float, 0 to 1, color separation), edge_width (float, 0.05
//         to 1, how far in the effect reaches).
// Uses no clock, so the effect stays idle until the backdrop changes.
vec4 tide_effect(vec2 uv) {
    vec2 centered = uv * 2.0 - 1.0;
    float reach = max(abs(centered.x), abs(centered.y));
    float edge = smoothstep(1.0 - edge_width, 1.0, reach);
    vec2 offset = centered * edge * edge * bend;
    vec2 base = uv - offset;
    float red = texture2D(tex, clamp(base - offset * split, 0.0, 1.0)).r;
    vec4 mid = texture2D(tex, clamp(base, 0.0, 1.0));
    float blue = texture2D(tex, clamp(base + offset * split, 0.0, 1.0)).b;
    return vec4(red, mid.g, blue, mid.a);
}
