// --- The depth of field (render/depth_of_field.rs; Runtime/DepthOfField.md) ---
// `size`: the twin's; `game`: a game pixel's size in its pixels; `way`: a point's distance from the
// camera is way.x + way.y * its row (game pixels) + way.z * its depth; `line`: where line.z is 1, the
// scenery's depth z is the characters' line.x + line.y * z, and it is told from them by its depths, upscaled ones where line.w is 1; `floor`: the level ground's depth
// is floor.x + floor.y / (floor.z + floor.w * the row), not known where floor.z is 0; `frame`: the part of the
// frame (left, top, right, bottom in game pixels) clear of the blur toward its edges, which is edges.x game
// pixels once a point lies 1 / edges.yz past it; `rise`: the height of depth 0 and by how much it
// grows with the depth, the lowest and the highest that are sharp (walking maps); `span`: the distances that are
// sharp; `gain`: game pixels of blur for each share of its distance a point lies off them; `most`: the
// most; `light`, `mist`, `motion`: 1 where these still wait to be laid over the twin; `debug` 1: near red, far blue.
struct DepthOfField { float4 way; float4 line; float4 floor; float4 frame; float4 rise; float4 edges; float2 size; float2 game; float2 span; float gain; float most; uint light; uint mist; uint motion; uint debug; };

// The blurred picture's pixels are 2 of the twin's a side; a tile is 8 of those.
#define DOF_TILE 8
// How many places a pixel's disc is looked up at, at most, and where: a spiral that covers the disc evenly
// however many of them are taken, each as far from the middle as the square root of its number.
#define DOF_TAPS 48
constant float2 dof_spiral[DOF_TAPS] = {
    {0.7071f, 0.0000f}, {-0.9031f, 0.8273f}, {0.1382f, -1.5751f}, {1.1383f, 1.4847f},
    {-2.0889f, -0.3695f}, {1.9788f, -1.2587f}, {-0.6619f, 2.4621f}, {-1.2622f, -2.4304f},
    {2.7386f, 1.0001f}, {-2.8490f, 1.1760f}, {1.3734f, -2.9349f}, {1.0149f, 3.2357f},
    {-3.0590f, -1.7727f}, {3.5885f, -0.7889f}, {-2.1900f, 3.1151f}, {-0.5059f, -3.9044f},
    {3.1060f, 2.6178f}, {-4.1797f, 0.1728f}, {3.0488f, -3.0340f}, {-0.2040f, 4.4112f},
    {-2.9009f, -3.4763f}, {4.5954f, 0.6183f}, {-3.8937f, 2.7091f}, {1.0640f, -4.7295f},
    {2.4609f, 4.2946f}, {-4.8109f, -1.5348f}, {4.6731f, -2.1591f}, {-2.0245f, 4.8375f},
    {-1.8068f, -5.0235f}, {4.8078f, 2.5268f}, {-5.3403f, 1.4077f}, {3.0354f, -4.7208f},
    {0.9656f, 5.6185f}, {-4.5761f, -3.5440f}, {5.8536f, -0.4850f}, {-4.0461f, 4.3737f},
    {0.0295f, -6.0415f}, {4.1144f, 4.5356f}, {-6.1784f, -0.5726f}, {5.0063f, -3.7996f},
    {-1.1390f, 6.2612f}, {-3.4311f, -5.4523f}, {6.2874f, 1.7231f}, {-5.8679f, 3.0113f},
    {2.3189f, -6.2548f}, {2.5433f, 6.2475f}, {-6.1621f, -2.9203f}, {6.5861f, -2.0306f},
};
// How much of the most blur what lies before the sharp distances gets: a character there must still be known.
#define DOF_BEFORE 0.6

// Whether twin pixel `at` with depth `z` shows the scenery, whose depths are not the characters' (`line`).
static bool is_painted(float2 at, float z, const device float *scenery, texture2d<float> fine, texture2d<float> low,
                       constant Plane &plane, constant Fit &fit, constant DepthOfField &f) {
    return f.line.z != 0.0 && (z >= 1.0 || !before_scenery(game_position(at, fit), z, scenery, fine, low, plane, f.line.w != 0.0));
}

// How far out of focus what is seen at twin pixel `at` with depth `z`, the scenery's if `painted`, is: a radius in twin pixels,
// below 0 for what lies before the sharp distances. The first of the way off them hardly blurs, so
// the zone has no edge to be seen on the ground.
static float out_of_focus(float2 at, float z, bool painted, constant DepthOfField &f) {
    float row = at.y / f.game.y;
    // Nothing is painted there, in a crack of the floor or around the scenery: as far as the ground would be.
    bool nothing = z >= 1.0;
    if (nothing) {
        z = f.floor.x + f.floor.y / max(f.floor.z + f.floor.w * row, 1e-3);
    }
    if (painted) z = f.line.x + f.line.y * z;
    float d = max(f.way.x + f.way.y * row + f.way.z * z, 1e-4);
    if (nothing && f.floor.z == 0.0) d = f.span.y;   // the ground isn't known
    float off = d > f.span.y ? 1.0 - f.span.y / d : (d < f.span.x ? 1.0 - f.span.x / d : 0.0);
    // On a walking map: how far above (nearer) or below the heights that are sharp.
    float h = f.rise.x + f.rise.y * z;
    float up = max(h - f.rise.w, 0.0) + min(h - f.rise.z, 0.0);
    float far = length(float2(off, up)) * f.gain;
    float2 g = at / f.game, past = max(max(f.frame.xy - g, g - f.frame.zw), 0.0) * f.edges.yz;
    float edge = f.edges.x * smoothstep(0.0, 1.0, length(past));
    float much = length(float2(far * far / (far + 0.4), edge));
    return off < up ? -min(much, DOF_BEFORE * f.most) * f.game.y : min(much, f.most) * f.game.y;
}

// The twin with all it is still to get, squared (about linear).
static float3 focus_colour(float2 at, texture2d<float> colour, texture2d<float> light, texture2d<float> mist, texture2d<float> motion, constant DepthOfField &f) {
    constexpr sampler blend(coord::pixel, filter::linear, address::clamp_to_edge);
    float3 c = colour.sample(blend, at).rgb;
    if (f.light != 0) {   // as `fragment_apply_light`
        float2 l = light.sample(blend, at).xy;
        c = saturate(c * l.x + float3(0.62, 0.78, 1.0) * l.y);
    }
    if (f.mist != 0) {    // as `fragment_apply_mist`
        float4 m = mist.sample(blend, at);
        c = saturate(c * (1.0 - m.a) + m.rgb);
    }
    if (f.motion != 0) {  // as `fragment_apply_motion_blur`
        float4 m = motion.sample(blend, at);
        c = mix(c, m.rgb, m.a);
    }
    return c * c;
}

// The twin at half its size, with how far out of focus each pixel is (in these pixels). One on the
// edge of something sharp holds only what lies around it, or the sharp thing's colour would glow in the blur.
fragment float4 fragment_focus_half(Plain in [[stage_in]], texture2d<float> colour [[texture(0)]], texture2d<float> light [[texture(1)]],
                                    texture2d<float> mist [[texture(2)]], texture2d<float> motion [[texture(3)]], depth2d<float> depth [[texture(4)]],
                                    texture2d<float> fine [[texture(5)]], texture2d<float> low [[texture(6)]], const device float *scenery [[buffer(1)]],
                                    constant Plane &plane [[buffer(2)]], constant Fit &fit [[buffer(3)]], constant DepthOfField &f [[buffer(0)]]) {
    float2 middle = floor(in.position.xy) * 2.0 + 1.0;
    const float2 corners[4] = { {-0.5, -0.5}, {0.5, -0.5}, {-0.5, 0.5}, {0.5, 0.5} };
    float off[4], most = 0.0, least = 1e4;
    for (int i = 0; i < 4; i++) {
        float2 p = clamp(middle + corners[i], float2(0.5), f.size - 0.5);
        float z = depth.read(uint2(p));
        off[i] = out_of_focus(p, z, is_painted(p, z, scenery, fine, low, plane, fit, f), f);
        if (abs(off[i]) > abs(most)) most = off[i];
        least = min(least, abs(off[i]));
    }
    // The same all over, as nearly everywhere.
    if (abs(most) - least < 0.75) return float4(focus_colour(middle, colour, light, mist, motion, f), most * 0.5);
    float3 sum = 0.0;
    float all = 0.0;
    for (int i = 0; i < 4; i++) {
        float w = saturate(1.0 - abs(off[i] - most) / 1.5) + 1e-4;
        sum += w * focus_colour(middle + corners[i], colour, light, mist, motion, f);
        all += w;
    }
    return float4(sum / all, most * 0.5);
}

// For each tile, how far out of focus the furthest off in it is: before the sharp distances (x) and in all (y).
fragment float2 fragment_focus_tiles(Plain in [[stage_in]], texture2d<float> half_size [[texture(0)]]) {
    constexpr sampler near_by(coord::pixel, filter::nearest, address::clamp_to_edge);
    float2 first = floor(in.position.xy) * DOF_TILE, most = 0.0;
    for (int y = 1; y < DOF_TILE; y += 2) {
        for (int x = 1; x < DOF_TILE; x += 2) {
            float4 off = half_size.gather(near_by, first + float2(x, y), int2(0), component::w);
            most = max(most, float2(max(max(-off.x, -off.y), max(-off.z, -off.w)), max(max(abs(off.x), abs(off.y)), max(abs(off.z), abs(off.w)))));
        }
    }
    return most;
}

// The same of all the tiles whose blur can reach it.
fragment float2 fragment_focus_reach(Plain in [[stage_in]], texture2d<float> tiles [[texture(0)]], constant DepthOfField &f [[buffer(0)]]) {
    int2 at = int2(in.position.xy), last = int2(tiles.get_width(), tiles.get_height()) - 1;
    int around = int(ceil((f.most * f.game.y * 0.5 + 1.0) / float(DOF_TILE)));
    float2 most = 0.0;
    for (int y = -around; y <= around; y++) {
        for (int x = -around; x <= around; x++) most = max(most, tiles.read(uint2(clamp(at + int2(x, y), int2(0), last))).xy);
    }
    return most;
}

struct Focused { float4 far [[color(0)]]; float4 near [[color(1)]]; };

// What a lens shows at each pixel of the half-sized picture, in two layers: what lies there or behind,
// spread over its own disc but never over what is sharp before it; and what lies before the sharp
// distances, whose discs go over all else (with how much of it they cover).
fragment Focused fragment_focus_blur(Plain in [[stage_in]], texture2d<float> half_size [[texture(0)]], texture2d<float> tiles [[texture(1)]]) {
    constexpr sampler near_by(coord::pixel, filter::nearest, address::clamp_to_edge);
    float2 at = in.position.xy;
    float4 own = half_size.read(uint2(at));
    float2 most = tiles.read(uint2(at) / DOF_TILE).xy;
    Focused out = { float4(own.rgb, 1.0), float4(0.0) };
    float reach = max(abs(own.a), most.x);
    if (reach < 0.25) return out;
    // As many places as the disc has pixels, about.
    int taps = int(clamp(ceil(4.0 * reach * reach), 8.0, float(DOF_TAPS)));
    float wide = reach / sqrt(float(taps));
    if (most.x == 0.0) {   // nothing lies before the sharp distances here, as nearly everywhere
        float4 sum = float4(own.rgb, 1.0);
        for (int i = 0; i < taps; i++) {
            float2 way = dof_spiral[i] * wide;
            float4 c = half_size.sample(near_by, at + way);
            sum += float4(c.rgb, 1.0) * (saturate(min(c.a, own.a) - length(way) + 0.75) * saturate(4.0 * c.a));
        }
        out.far = float4(sum.rgb / sum.a, 1.0);
        return out;
    }
    bool before = own.a < 0.0;
    float4 far = before ? float4(0.0) : float4(own.rgb, 1.0), near = 0.0;
    // Each place stands for its share of the disc.
    float share = reach * reach / float(taps);
    for (int i = 0; i < taps; i++) {
        float2 way = dof_spiral[i] * wide;
        float r = length(way);
        float4 c = half_size.sample(near_by, at + way);
        if (c.a < 0.0) {
            near += float4(c.rgb, 1.0) * (saturate(-c.a - r + 0.75) * share / max(c.a * c.a, 0.5));
        } else {
            far += float4(c.rgb, 1.0) * (before ? 1.0 : saturate(min(c.a, own.a) - r + 0.75) * saturate(4.0 * c.a));
        }
    }
    if (far.a > 0.0) out.far = float4(far.rgb / far.a, 1.0);
    // One that lies before them itself hides what is behind it, but for its edge.
    float covers = before && far.a == 0.0 ? 1.0 : saturate(near.a);
    if (near.a > 0.0) out.near = float4(near.rgb / near.a * covers, covers);
    return out;
}

// The blurred layers at the twin's own size, premultiplied, for `fragment_apply_focus`: clear where the
// twin's pixel is sharp and nothing before it is spread over it.
fragment float4 fragment_focus_layer(Plain in [[stage_in]], texture2d<float> far [[texture(0)]], texture2d<float> near [[texture(1)]],
                                     texture2d<float> tiles [[texture(2)]], depth2d<float> depth [[texture(3)]], texture2d<float> half_size [[texture(4)]],
                                     texture2d<float> fine [[texture(5)]], texture2d<float> low [[texture(6)]], const device float *scenery [[buffer(1)]],
                                     constant Plane &plane [[buffer(2)]], constant Fit &fit [[buffer(3)]], constant DepthOfField &f [[buffer(0)]]) {
    constexpr sampler blend(coord::pixel, filter::linear, address::clamp_to_edge);
    float2 at = in.position.xy, most = tiles.read(uint2(at * 0.5) / DOF_TILE).xy;
    if (most.y < 0.125 && f.debug == 0) discard_fragment();
    float4 four = half_size.gather(blend, at * 0.5, int2(0), component::w);
    float least = min(min(four.x, four.y), min(four.z, four.w)), furthest = max(max(four.x, four.y), max(four.z, four.w));
    float own = 0.5 * (least + furthest) * 2.0, off = abs(own);
    // Beside an edge the pixel's own depth tells. One on a sharp body's edge holds some of its colour but
    // may have the depth behind it: it is as sharp as the sharpest beside it, or the outline would lose
    // its smoothness.
    if (furthest - least > 0.4) {
        off = 1e4;
        const float2 around[5] = { {0, 0}, {-1, 0}, {1, 0}, {0, -1}, {0, 1} };
        for (int i = 0; i < 5; i++) {
            float2 p = clamp(at + around[i], float2(0.5), f.size - 0.5);
            float z = depth.read(uint2(p));
            float o = out_of_focus(p, z, is_painted(p, z, scenery, fine, low, plane, fit, f), f);
            if (i == 0) own = o;
            off = min(off, abs(o));
        }
    }
    if (f.debug == 1) {
        float much = saturate(abs(own) / (f.most * f.game.y)), shows = 0.75 * smoothstep(0.0, 0.05, much);
        return float4((own < 0.0 ? float3(much, 0.0, 0.0) : float3(0.0, 0.0, much)) * shows, shows);
    }
    float blurred = smoothstep(0.25, 1.75, off);
    float4 before = most.x > 0.0 ? near.sample(blend, at * 0.5) : float4(0.0);
    if (blurred == 0.0 && before.a == 0.0) discard_fragment();
    float3 behind = sqrt(far.sample(blend, at * 0.5).rgb);
    float3 front = before.a > 0.001 ? sqrt(max(before.rgb / before.a, 0.0)) * before.a : float3(0.0);
    return float4(behind * blurred * (1.0 - before.a) + front, 1.0 - (1.0 - blurred) * (1.0 - before.a));
}

// The layer over the twin, the last of its next pass's first draws.
fragment float4 fragment_apply_focus(Plain in [[stage_in]], texture2d<float> layer [[texture(0)]]) {
    float4 c = layer.read(uint2(in.position.xy));
    if (c.a == 0.0) discard_fragment();
    return c;
}
