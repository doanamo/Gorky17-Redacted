
// --- The motion blur (render/motion_blur.rs; Runtime/Motion.md, "The motion blur") ---
// `size`: the twin's; `tile` and `game`: a tile's and a game pixel's size in its pixels; `light`,
// `mist`: 1 where these still wait to be laid over the twin; `debug` 1: the motions as colours.
struct MotionBlur { float2 size; float2 tile; float2 game; uint light; uint mist; uint debug; uint unused; };
struct MotionVertex { packed_float4 place; packed_float2 motion; };
struct MotionOut { float4 position [[position]]; float2 motion [[center_no_perspective]]; };

// How far apart (of the depths' 0 to 1) two surfaces are before one is wholly in front.
#define MOTION_APART 0.004

static MotionOut motion_placed(float4 p, float2 motion) {
    MotionOut o;
    // As `vertex_3d` places it; nothing here needs its perspective.
    o.position = float4((p.x + 0.5) / GAME_HALF_W - 1.0, 1.0 - (p.y + 0.5) / 240.0, p.z, 1.0);
    o.motion = motion;
    return o;
}

vertex MotionOut vertex_motion(uint id [[vertex_id]], const device MotionVertex *vertices [[buffer(0)]]) {
    MotionVertex v = vertices[id];
    return motion_placed(float4(v.place), float2(v.motion));
}

// A moving point's motion, in twin pixels, where it is seen: not behind the scenery or another body.
fragment float2 fragment_motion(MotionOut in [[stage_in]], depth2d<float> depth [[texture(0)]], constant MotionBlur &b [[buffer(0)]]) {
    float seen = depth.read(uint2(in.position.xy));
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

// How much of the shutter's time a point is seen `x` of half its motion away from its place: the
// shutter opens and closes softly, so a blur fades out instead of ending in an edge. Its mean over
// the motion is 1.
static float motion_shutter(float x) {
    return (1.0 - smoothstep(0.4, 1.0, x)) / 0.7;
}

// Samples for a blur of `far` twin pixels: near enough to each other that the grain between them
// does not show.
static int motion_steps(float far) {
    return int(clamp(ceil(far / 2.5), 4.0, 32.0));
}

// The twin blurred along the motions; alpha: how blurred, 0 where nothing is. First what the
// pixel itself shows while the shutter is open: itself where it stands still, else its body along
// its own motion, with what that uncovers behind it. Over that, for the share of the time they
// take, the points in front whose motion crosses the pixel, looked for along the longest motion near.
fragment float4 fragment_motion_blur(Plain in [[stage_in]], texture2d<float> colour [[texture(0)]], texture2d<float> light [[texture(1)]],
                                     texture2d<float> mist [[texture(2)]], texture2d<float> motions [[texture(3)]], texture2d<float> tiles [[texture(4)]],
                                     depth2d<float> depth [[texture(5)]], constant MotionBlur &b [[buffer(0)]]) {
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
    float here = depth.read(uint2(at));
    // A still pixel at a moving body's edge holds some of its colour (the twin's samples resolved): it
    // moves with it, or a thin line of the outline would stay behind, sharp. So does a hole of a
    // pixel in a body, where the nearest of its samples lies in front of the motion drawn there.
    if (all(own == 0.0)) {
        float2 most = 0.0;
        int moving = 0;
        for (int i = 0; i < 8; i++) {
            const int2 around[8] = { {-1, 0}, {1, 0}, {0, -1}, {0, 1}, {-1, -1}, {1, -1}, {-1, 1}, {1, 1} };
            uint2 p = uint2(clamp(int2(at) + around[i], int2(0), int2(last)));
            float2 m = motions.read(p).xy;
            float d = depth.read(p);
            moving += any(m != 0.0);
            if (length(m) > length(most)) most = m;
            if (d < here + 4.0 / 65535.0 && length(m) > length(own)) {
                own = m;
                here = d;
            }
        }
        if (moving >= 6 && all(own == 0.0)) own = most;
    }
    float3 still = motion_colour(at, colour, light, mist, b), c = still;
    float along = length(own);
    if (along > 1.0) {
        int steps = motion_steps(along);
        float3 sum = 0.001 * still;
        float all = 0.001;
        for (int i = 0; i < steps; i++) {
            float t = (float(i) + grain) / float(steps) - 0.5;
            float2 p = clamp(at + own * t, float2(0.5), last + 0.5);
            // Not what is in front: that is not this body's.
            float w = motion_shutter(abs(t) * 2.0) * saturate(1.5 + (depth.read(uint2(p)) - here) / MOTION_APART);
            if (w <= 0.0) continue;
            sum += w * motion_colour(p, colour, light, mist, b);
            all += w;
        }
        c = sum / all;
    }
    int steps = motion_steps(far);
    float3 sum = 0.0;
    float all = 0.0;
    for (int i = 0; i < steps; i++) {
        float2 way = longest * ((float(i) + grain) / float(steps) - 0.5);
        float2 p = clamp(at + way, float2(0.5), last + 0.5);
        float moves = length(motions.read(uint2(p)).xy);
        float front = saturate(0.5 + (here - depth.read(uint2(p))) / MOTION_APART);
        if (moves < 1.0 || front <= 0.0) continue;
        // A shorter motion passes fewer samples, each for more of the time.
        float w = front * motion_shutter(length(way) * 2.0 / moves) * min(far / moves, 4.0);
        if (w <= 0.0) continue;
        sum += w * motion_colour(p, colour, light, mist, b);
        all += w;
    }
    float share = min(all / float(steps), 1.0);
    if (all > 0.0) c = mix(c, sum / all, share);
    return float4(sqrt(c), saturate(max((along - 1.0) / 3.0, share * 4.0)));
}

// The blurred picture over the twin, the first draw of its next pass after the light and the mist.
// Each pixel started at its own part of a step: over 3 x 3 pixels these parts even out, so the mean
// of the blurred ones has no grain. The less a pixel is blurred, the more it keeps its own colour.
fragment float4 fragment_apply_motion_blur(Plain in [[stage_in]], texture2d<float> blurred [[texture(0)]]) {
    int2 at = int2(in.position.xy), last = int2(blurred.get_width(), blurred.get_height()) - 1;
    float4 c = blurred.read(uint2(at));
    if (c.a == 0.0) discard_fragment();
    float4 sum = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            float4 n = blurred.read(uint2(clamp(at + int2(x, y), int2(0), last)));
            sum += float4(n.rgb, 1.0) * n.a;
        }
    }
    return float4(mix(c.rgb, sum.rgb / max(sum.a, 1e-4), c.a), 1.0);
}
