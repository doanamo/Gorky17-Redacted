
// --- The motion blur (render/motion_blur.rs; Runtime/Motion.md, "The motion blur") ---
// `size`: the twin's; `tile` and `game`: a tile's and a game pixel's size in its pixels; `light`,
// `mist`: 1 where these still wait to be laid over the twin; `debug` 1: the motions as colours.
struct MotionBlur { float2 size; float2 tile; float2 game; uint light; uint mist; uint debug; uint unused; };
struct MotionVertex { packed_float4 place; packed_float2 motion; };
struct MotionOut { float4 position [[position]]; float2 motion [[center_no_perspective]]; };

// How far apart (of the depths' 0 to 1) two surfaces are before one is wholly in front.
#define MOTION_APART 0.004

vertex MotionOut vertex_motion(uint id [[vertex_id]], const device MotionVertex *vertices [[buffer(0)]]) {
    MotionVertex v = vertices[id];
    float4 p = float4(v.place);
    MotionOut o;
    // As `vertex_3d` places it; nothing here needs its perspective.
    o.position = float4((p.x + 0.5) / GAME_HALF_W - 1.0, 1.0 - (p.y + 0.5) / 240.0, p.z, 1.0);
    o.motion = float2(v.motion);
    return o;
}

// A moving point's motion, in twin pixels, where it is seen: not behind the scenery or another body.
fragment float2 fragment_motion(MotionOut in [[stage_in]], DEPTH_TEXTURE depth [[texture(0)]], constant MotionBlur &b [[buffer(0)]]) {
    float seen = DEPTH_READ(uint2(in.position.xy), 0);
    if (in.position.z > seen + 2.0 * fwidth(in.position.z) + 4.0 / 65535.0) discard_fragment();
    return in.motion * b.game;
}

// The twin at `at` (its pixels) with the light and the mist it is still to get, about linear.
static float3 motion_colour(float2 at, texture2d<float> colour, texture2d<float> light, texture2d<float> mist, constant MotionBlur &b) {
    constexpr sampler blend(coord::pixel, filter::linear, address::clamp_to_edge);
    float3 c = colour.sample(blend, at).rgb;
    if (b.light != 0) {   // as `fragment_apply_light`
        float2 l = light.sample(blend, at).xy;
        c = saturate(c * l.x + float3(0.62, 0.78, 1.0) * l.y);
    }
    if (b.mist != 0) {    // as `fragment_apply_mist`
        float4 m = mist.sample(blend, at);
        c = saturate(c * (1.0 - m.a) + m.rgb);
    }
    return c * c;
}

// The twin blurred along the motions, alpha 1; alpha 0 where nothing near moves. A pixel shows, for
// the share of the shutter's time it does, what moves across it from either side, and in a moving
// body what the body uncovers: each place along the longest motion near counts where it lies in
// front and its own motion reaches this pixel, or lies behind and this pixel's reaches it. What is
// left of the time shows the pixel itself.
fragment float4 fragment_motion_blur(Plain in [[stage_in]], texture2d<float> colour [[texture(0)]], texture2d<float> light [[texture(1)]],
                                     texture2d<float> mist [[texture(2)]], texture2d<float> motions [[texture(3)]], texture2d<float> tiles [[texture(4)]],
                                     DEPTH_TEXTURE depth [[texture(5)]], constant MotionBlur &b [[buffer(0)]]) {
    float2 at = in.position.xy, last = b.size - 1.0;
    float2 own = motions.read(uint2(at)).xy;
    if (b.debug != 0) return float4(0.5 + own / (20.0 * b.game), length(own) > 0.0 ? 1.0 : 0.5, 1.0);
    // Each pixel starts at its own part of a step, so few steps show as grain, not as copies; and
    // looks up a tile off its own by up to a quarter, so the tiles' edges don't show.
    float grain = fract(52.9829189 * fract(dot(floor(at), float2(0.06711056, 0.00583715))));
    float other = fract(52.9829189 * fract(dot(floor(at) + 47.0, float2(0.00583715, 0.06711056))));
    float2 tile = clamp(at / b.tile + (float2(grain, other) - 0.5) * 0.5, 0.0, float2(tiles.get_width(), tiles.get_height()) - 1.0);
    float2 longest = tiles.read(uint2(tile)).xy * b.game;
    float far = length(longest);
    if (far < 1.0) return float4(0.0);
    float here = DEPTH_READ(uint2(at), 0);
    // A still pixel at a moving body's edge holds some of its colour (the twin's samples resolved): it
    // moves with it, or a thin line of the outline would stay behind, sharp.
    if (all(own == 0.0)) {
        for (int i = 0; i < 8; i++) {
            const int2 around[8] = { {-1, 0}, {1, 0}, {0, -1}, {0, 1}, {-1, -1}, {1, -1}, {-1, 1}, {1, 1} };
            uint2 p = uint2(clamp(int2(at) + around[i], int2(0), int2(last)));
            float2 m = motions.read(p).xy;
            float d = DEPTH_READ(p, 0);
            if (d < here + 4.0 / 65535.0 && length(m) > length(own)) {
                own = m;
                here = d;
            }
        }
    }
    float reach = length(own) * 0.5;
    // Along the longest motion near and, by turns, the pixel's own: an arm swings its own way.
    float2 ways[2] = { longest, reach > 0.5 ? own : longest };
    int steps = 2 * int(clamp(ceil(far / 4.0), 4.0, 16.0));
    float3 sum = 0.0;
    float all = 0.0;
    for (int i = 0; i < steps; i++) {
        float2 way = ways[i & 1] * ((float(i) + grain) / float(steps) - 0.5);
        float2 p = clamp(at + way, float2(0.5), last + 0.5);
        float off = length(way);
        float there = DEPTH_READ(uint2(p), 0);
        float front = saturate(0.5 + (here - there) / MOTION_APART);
        float crosses = saturate(length(motions.read(uint2(p)).xy) * 0.5 - off + 1.0);
        float uncovers = saturate(reach - off + 1.0);
        float w = front * crosses + (1.0 - front) * uncovers;
        sum += w * motion_colour(p, colour, light, mist, b);
        all += w;
    }
    float3 c = (sum + (float(steps) - all) * motion_colour(at, colour, light, mist, b)) / float(steps);
    return float4(sqrt(c), 1.0);
}

// The blurred picture over the twin, the first draw of its next pass after the light and the mist.
fragment float4 fragment_apply_motion_blur(Plain in [[stage_in]], texture2d<float> blurred [[texture(0)]]) {
    float4 c = blurred.read(uint2(in.position.xy));
    if (c.a == 0.0) discard_fragment();
    return c;
}
