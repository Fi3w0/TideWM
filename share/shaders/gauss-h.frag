// Horizontal half of a smooth Gaussian blur (17 taps in 9 fetches). Pair it
// with gauss-v.frag as the next stage. Unlike blur-h.frag the taps sit about
// one texel apart, so there are no gaps to show as streaks or ghosted lines.
// Params: sigma (float, blur spread in texels of the stage texture, 0.5 to 3;
//         a smaller render_scale makes the same sigma blur more).
vec4 tide_effect(vec2 uv) {
    float spread = max(sigma, 0.3);
    float falloff = -0.5 / (spread * spread);
    vec4 sum = texture2D(tex, uv);
    float total = 1.0;
    // Each pair of neighbouring taps becomes one linear fetch between them.
    for (int pair = 0; pair < 4; pair++) {
        float tap_a = float(2 * pair + 1);
        float tap_b = tap_a + 1.0;
        float weight_a = exp(tap_a * tap_a * falloff);
        float weight_b = exp(tap_b * tap_b * falloff);
        float weight = weight_a + weight_b;
        vec2 offset = vec2(u_texel.x * (tap_a * weight_a + tap_b * weight_b) / weight, 0.0);
        sum += (texture2D(tex, uv + offset) + texture2D(tex, uv - offset)) * weight;
        total += 2.0 * weight;
    }
    return sum / total;
}
