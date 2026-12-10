// Output shader (scope = output): drains the colour from the whole frame.
// Params: amount (float, 0 keeps the colours, 1 is fully gray).
// Uses no clock, so it redraws only when the screen's content changes.
vec4 tide_effect(vec2 uv) {
    vec4 color = texture2D(tex, uv);
    // Rec. 709 luma weights; the frame is opaque, so premultiplying is a no-op.
    float luma = dot(color.rgb, vec3(0.2126, 0.7152, 0.0722));
    return vec4(mix(color.rgb, vec3(luma) * color.a, amount), color.a);
}
