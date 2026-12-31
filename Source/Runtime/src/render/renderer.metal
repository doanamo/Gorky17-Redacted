#include <metal_stdlib>
using namespace metal;

// --- The game's triangles ---
struct InVertex { float4 p; uint diffuse; uint specular; float2 uv; };
struct Out {
    float4 position [[position]];
    float4 diffuse INTERPOLATION;
    float4 specular INTERPOLATION;
    float2 uv INTERPOLATION;
    float3 normal INTERPOLATION;                 // in the viewer's axes (render/model_light.rs), of a smoothed model
    float point_size [[point_size]];
};

static Out placed(InVertex v, float point_size) {
    // Direct3D's pixel centres are at whole coordinates, Metal's at .5.
    float2 ndc = float2((v.p.x + 0.5) / GAME_HALF_W - 1.0, 1.0 - (v.p.y + 0.5) / 240.0);
    float w = v.p.w > 0.0 ? 1.0 / v.p.w : 1.0;
    Out o;
    o.position = float4(ndc * w, v.p.z * w, w);
    o.diffuse = unpack_unorm4x8_to_float(v.diffuse).zyxw;   // 0xAARRGGBB
    o.specular = unpack_unorm4x8_to_float(v.specular).zyxw;
    o.uv = v.uv;
    o.normal = 0.0;
    o.point_size = point_size;
    return o;
}

vertex Out vertex_3d(uint id [[vertex_id]], const device InVertex *vertices [[buffer(0)]],
                     constant float &point_size [[buffer(1)]]) {
    return placed(vertices[id], point_size);
}

// texture_alpha: 0 none, 1 the texture's own, 2 from `alpha_tex` (an upscaled texture: MetalFX
// gives colour only, its alpha comes from the game's texture; render/textures/upscale.rs), 3 a 3D font's:
// `alpha_tex` holds its distance fields (alpha: the shape, red: the fill; 128 + 32 per texel,
// positive inside), drawn as edges one screen pixel wide, the outline between them in its colour
// and opacity (text_edges.rs); 4 the same, its colour premultiplied by its opacity: for a blend
// that ignores the source's alpha (additive, the battle's status labels), where the game's font is
// black outside its letters. `fill` and `outline` are the font's (modes 3 and 4 only). The
// scenery's light on the draw (render/scenery_light.rs; 1 unlit), factors on its colours:
// `light` the body's, w 1 to show the light alone, as grey for 1, 2 the rim light alone (`--scenery-light-debug`);
// `legs` a grid of LEG_COLUMNS × LEG_ROWS lights over the legs (row by row from the feet up),
// `feet.xy` its first row's middle in game pixels and `feet.zw` its spacing; above its last row
// the light gives way to the body's within one more row. `scale.xy`: game pixels per twin pixel.
// `rim`: the light along its outline (linear), its w how much of it is wanted (`--rim-light-strength`, in the rest already), where `scale.z` is above 0: the object's number in
// `outlines` (`fragment_outline`); `rim_from.xy` where it stands (right, down), z how far it
// reaches into the body and w how tall that is (game pixels). `flame`, on the flame over a burning
// character (render/flame.rs; `flame_fades.x` above 0): the places (half their number in
// `outlines`, less 1) of the bodies it covers by where they stand (x, y) and of its own (z, w), as
// 64 bits each; it fades by its alpha (`flame_fades.x` 1) or its colours (2). `flame_across`,
// `flame_along`: a pixel's place on the ground, its depth times these times (x, y, 1);
// `flame_line`: the burning body's there (`flame_left`). `mist`: x the layer (`Renderer::mist_layer`); on
// a body drawn after the frame's light and mist (renderer.rs, `Own`) y 1 to put its light on it, z 1
// its mist, and w 1 where the clouds' rays stand before that; `flame_fades.y` 1 to put the fires on it. `finer.x`: the weight of the model's picture
// of the texture, fading in (`Renderer::finer_texture`); `finer.y`: how much depth one of the models' lengths is (0 unknown).
#define LEG_COLUMNS 3
#define LEG_ROWS 4
#define RIM_SHEEN 0.22
#define RIM_DARKEST 0.42
#define RIM_ROOT 12.0
#define RIM_LEGS 0.5
// How far behind a body its weapon must be before it is no part of its outline: from none to wholly, in the models' lengths (a person is 27).
#define RIM_BEHIND_FROM 0.5
#define RIM_BEHIND 1.5
// The rim light where it goes by the surface (`back_light`): how much of it.
#define RIM_TURNED 0.7
// The light at each pixel, the materials and the place's colour (render/model_light.rs, `Look`).
#define SHINES 3
struct Look { float4 on; float4 light; float4 up; float4 steps[3]; float4 place; float4 shines[SHINES]; float4 shine_colours[SHINES]; };
struct Shading { uint textured; uint blend; uint specular; uint texture_alpha; float4 fill; float4 outline; float4 light; float4 feet; float4 scale; float4 legs[LEG_COLUMNS * LEG_ROWS]; float4 rim; float4 rim_from; uint4 flame; uint4 flame_fades; float4 flame_across; float4 flame_along; float4 flame_line; uint4 mist; float4 finer; Look look; };
struct Out;
static float3 model_light(float3 c, Out in, constant Shading &s, texture2d<uint> outlines, texture2d<float> slopes, texture2d<float> surfaces, thread float4 &edge);   // model_light.metal
static float back_light(constant Shading &s, float3 n);
static float body_rim_width(constant Shading &s, float3 at);
static float body_rim_high(constant Shading &s, float3 at);
struct Shone { float3 to; float3 colour; float share; float strong; };
static Shone shone_on(constant Shading &s, float3 at, float around);
static float shone_dark(Shone o, float3 n);
static float3 shone_rim(Shone o, float3 c, float3 own, float3 n, float near);
static float3 body_rim(constant Shading &s, float3 c, float3 own, float3 rim, float high, float3 n, float near, float far);
static float3 fire_laid(float3 behind, float3 glow, float2 through);    // fire.metal
// The moon's, of the clouds' rays (`fragment_apply_light`).
constant float3 RAY_COLOUR = float3(0.62, 0.78, 1.0);

static float luminance(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }

// The pass's bodies, drawn before it (`Renderer::draw_outlines`): the
// object's number in the top 8 bits, its depth below.
fragment uint fragment_outline(Out in [[stage_in]], constant uint &object [[buffer(0)]]) {
    return (object << 24) | uint(saturate(in.position.z) * 16777215.0);
}

// The same for a body added to those of the pass before (`Renderer::outlines_added`): what is
// there, `before`, stays where it is nearer.
fragment uint fragment_outline_added(Out in [[stage_in]], constant uint &object [[buffer(0)]], uint before [[color(0)]]) {
    uint depth = uint(saturate(in.position.z) * 16777215.0);
    return before != 0 && (before & 0xffffff) < depth ? before : (object << 24) | depth;
}

// Where `rim_light` looks, the light toward +x: places in a cone 1.15 radians to either side, from
// 0.08 to 1 of the reach, and each one's weight, the cosine of its angle. The farthest first.
constant float3 RIM_TAPS[] = {
    float3(0.879, -0.413, 0.905), float3(0.507, 0.760, 0.555), float3(0.852, 0.089, 0.995), float3(0.571, -0.559, 0.715),
    float3(0.592, 0.447, 0.798), float3(0.665, -0.157, 0.973), float3(0.278, -0.561, 0.444), float3(0.541, 0.174, 0.952),
    float3(0.431, -0.275, 0.843), float3(0.298, 0.342, 0.657), float3(0.396, -0.010, 1.000), float3(0.210, -0.266, 0.619),
    float3(0.244, 0.139, 0.869), float3(0.209, -0.079, 0.936), float3(0.081, 0.145, 0.488), float3(0.107, 0.020, 0.983),
};

// How much of the rim light falls at `at` (twin pixels), 0 to 1: by how much of the ground toward
// the light, `rim_from.z` game pixels far (`RIM_TAPS`), lies outside the object's outline, to a power (`from`: the light's side, or the one opposite):
// brightest at the outline, falling off from the first pixel. (`from`: the light's side, or the one opposite it.) So the light follows the outline of
// the whole figure, as wide on a thin arm as on a broad back and thinning where the outline turns
// from the light; an arm before the body, a pocket or a fold has none. Another body in front is no outline.
// A held weapon (an odd number, its holder's the even one before) belongs to the figure's outline,
// but has its own too, so a gun held before the body is lit along its length. Where it passes behind the body it is background:
// as part of the figure it took the light off the body's edge there, and so showed through it as a dark band.
static float rim_light(constant Shading &s, texture2d<uint> outlines, float3 at, float2 from, float wider, float power) {
    constexpr sampler nearest(coord::normalized, address::clamp_to_edge, filter::nearest);
    float2 size = float2(outlines.get_width(), outlines.get_height());
    float2 here = at.xy * s.scale.xy / float2(GAME_W, 480.0) * size;       // in `outlines`' texels
    uint own = uint(s.scale.z), front = uint(saturate(at.z) * 16777215.0);
    float reach = wider * s.rim_from.z * size.y / 480.0, open = 0.0, all = 0.0;
    bool body = (own & 1) == 0 && s.finer.y > 0.0;
    for (int i = 0; i < 16; i++) {
        float3 tap = RIM_TAPS[i];
        float2 way = float2(from.x * tap.x - from.y * tap.y, from.y * tap.x + from.x * tap.y);
        float2 p = here + reach * way;
        // Not downward: the light stands above, so a sole or another underside has none.
        float w = tap.z * (from.y > 0.0 ? 1.0 : 1.0 - smoothstep(0.0, 0.35 * length(tap.xy), way.y));
        // The four texels around it, blended: single ones would show as steps in the line.
        float2 f = fract(p - 0.5);
        uint4 t = outlines.gather(nearest, p / size);
        uint4 whose = t >> 24;
        bool4 inside = (own & 1) != 0 ? whose == own : (whose >> 1) == (own >> 1);
        float4 outside = float4(!inside && ((t >> 24) == 0 || (t & 0xffffff) > front));
        if (body && any(whose == own + 1)) {
            float4 behind = (float4(t & 0xffffff) - float(front)) / (16777215.0 * s.finer.y);
            outside = max(outside, float4(whose == own + 1) * smoothstep(RIM_BEHIND_FROM, RIM_BEHIND, behind));
        }
        float2 row = mix(outside.wx, outside.zy, f.x);
        open += w * mix(row.x, row.y, f.y);
        all += w;
        // Inside the figure, most of it, the farthest alone tell.
        if (i == 4 && open == 0.0) return 0.0;
    }
    return pow(open / max(all, 1e-3), power);
}

static bool among(uint2 bits, uint texel) {
    uint i = (texel >> 25) - 1;                     // a body and its weapon alike; none: past the end
    return i < 64 && (bits[i / 32] >> (i % 32) & 1) != 0;
}

// The flame at a pixel: how much of it is left, and its depth. On its own body all of it; on
// another it grows from none to all with how much of the burning body lies nearer the camera than
// this pixel does, on the ground, whatever their heights (`flame_line`: the body's middle line there
// and how far to either side). Both by the bodies' own depths, a little before them (a body's depth
// differs between a pixel's samples), so that only what hides the body hides the flame. Weighted
// over the pixels around as a tent, as the outlines have one sample a pixel.
#define FLAME_BEFORE (8.0 / 65535.0)
static float flame_left(constant Shading &s, texture2d<uint> outlines, float2 at, thread float &depth) {
    float2 size = float2(outlines.get_width(), outlines.get_height());
    int2 here = int2(at), last = int2(size) - 1;
    uint own = outlines.read(uint2(clamp(here, int2(0), last))).r;
    if (among(s.flame.xy | s.flame.zw, own)) depth = min(depth, float(own & 0xffffff) / 16777215.0 - FLAME_BEFORE);
    float left = 0.0;
    for (int y = -1; y <= 1; y++) {
        for (int x = -1; x <= 1; x++) {
            uint2 p = uint2(clamp(here + int2(x, y), int2(0), last));
            uint texel = outlines.read(p).r;
            float part = 1.0;
            if (among(s.flame.xy, texel)) {
                float3 g = float3((float2(p) + 0.5) / size * float2(GAME_W, 480.0) - 0.5, 1.0);
                float z = float(texel & 0xffffff) / 16777215.0;
                float across = z * dot(s.flame_across.xyz, g), along = z * dot(s.flame_along.xyz, g);
                float behind = along - s.flame_line.x - s.flame_line.y * across;
                part = smoothstep(-s.flame_line.z, s.flame_line.z, behind);
            }
            left += part * float((2 - abs(x)) * (2 - abs(y))) / 16.0;
        }
    }
    return left;
}

// The scenery's light at a pixel (`Shading`): between the legs' grid's four nearest samples,
// clamped at its sides and its foot, then toward the body's above its top.
static float3 scenery_light(constant Shading &s, float2 pixel) {
    float2 game = pixel * s.scale.xy - 0.5;
    float column = clamp((game.x - s.feet.x) / s.feet.z + float(LEG_COLUMNS - 1) / 2.0, 0.0, float(LEG_COLUMNS - 1));
    float row = max((s.feet.y - game.y) / s.feet.w, 0.0);
    if (row >= float(LEG_ROWS)) return s.light.rgb;
    float r = min(row, float(LEG_ROWS - 1));
    int c0 = int(column), r0 = int(r);
    int c1 = min(c0 + 1, LEG_COLUMNS - 1), r1 = min(r0 + 1, LEG_ROWS - 1);
    float fc = column - float(c0), fr = r - float(r0);
    float3 low = mix(s.legs[r0 * LEG_COLUMNS + c0].rgb, s.legs[r0 * LEG_COLUMNS + c1].rgb, fc);
    float3 high = mix(s.legs[r1 * LEG_COLUMNS + c0].rgb, s.legs[r1 * LEG_COLUMNS + c1].rgb, fc);
    float3 legs = mix(low, high, fr);
    return mix(legs, s.light.rgb, saturate(row - float(LEG_ROWS - 1)));
}

// A distance field's coverage: its zero level as an edge one screen pixel wide.
static float field_coverage(float v) {
    float d = (v * 255.0 - 128.0) / 32.0;                   // texels, positive inside
    float change = length(float2(dfdx(d), dfdy(d)));        // per screen pixel
    return change > 0.0 ? saturate(d / change + 0.5) : step(0.0, d);
}

struct Shaded { float4 color [[color(0)]]; float depth [[depth(any)]]; };
// How much of what must show through the ground mist is drawn over it again, where the mist hides all.
#define MIST_SHOWS 0.8

fragment Shaded fragment_3d(Out in [[stage_in]], texture2d<float> tex [[texture(0)]],
                            sampler smp [[sampler(0)]], constant Shading &s [[buffer(0)]],
                            texture2d<float> alpha_tex [[texture(1)]], texture2d<uint> outlines [[texture(2)]],
                            texture2d<float> mist [[texture(3)]], texture2d<float> own_light [[texture(4)]],
                            texture2d<float> own_fire [[texture(5)]], texture2d<float> own_rest [[texture(6)]],
                            texture2d<float> finer [[texture(7)]], texture2d<float> slopes [[texture(8)]],
                            texture2d<float> surfaces [[texture(9)]]) {
    float4 c = in.diffuse;
    if (s.textured != 0) {
        float4 t = tex.sample(smp, in.uv);
        if (s.finer.x > 0.0) t.rgb = mix(t.rgb, finer.sample(smp, in.uv).rgb, s.finer.x);
        if (s.texture_alpha == 2) t.a = alpha_tex.sample(smp, in.uv).a;
        if (s.texture_alpha >= 3) {
            float4 f = alpha_tex.sample(smp, in.uv);
            float inner = field_coverage(f.r);
            t = mix(s.outline, s.fill, inner) * float4(1.0, 1.0, 1.0, field_coverage(f.a));
            if (s.texture_alpha == 4) t.rgb *= t.a;
        }
        switch (s.blend) {                                  // D3DTEXTUREBLEND
            case 1: case 7: c = t; break;                   // decal, copy
            case 3: c = float4(mix(c.rgb, t.rgb, t.a), c.a); break; // decal alpha
            case 4: c = c * t; break;                       // modulate alpha
            case 8: c = float4(c.rgb + t.rgb, c.a); break;  // add
            default: c = float4(c.rgb * t.rgb, s.texture_alpha != 0 ? t.a : c.a); // modulate
        }
    }
    // The rim light falls on the material without the game's specular colour, a shot's flash.
    float3 light = scenery_light(s, in.position.xy), own = c.rgb;
    float4 edge = float4(0.0, 0.0, 1.0, 1.0);
    if (any(s.look.on.xyz > 0.0)) c.rgb = model_light(c.rgb, in, s, outlines, slopes, surfaces, edge);
    if (s.specular != 0) c.rgb += in.specular.rgb;
    c.rgb = s.light.w != 0.0 ? light * 0.5 : c.rgb * light;
    // A strong light of an attack or a fire close by: against it the side turned away is dark.
    Shone shone = { float3(0.0), float3(0.0), 0.0, 0.0 };
    if (s.look.on.x > 0.0 && s.look.shine_colours[0].w > 0.0) {
        shone = shone_on(s, in.position.xyz, luminance(pow(s.light.rgb, 2.2)));
        if (s.light.w == 0.0) c.rgb *= shone_dark(shone, edge.xyz);
    }
    if (s.scale.z != 0.0) {
        // Less on the legs by how much darker than the body they are (`light`, here linear), as on a leg
        // standing in a hard shadow. For the shadow the whole figure stands in, `rim` is dimmed
        // already (scenery_light.rs, `Rim::shade`).
        float body = luminance(pow(s.light.rgb, 2.2));
        float shade = smoothstep(0.15, 1.0, luminance(pow(light, 2.2)) / max(body, 1e-3));
        // Fading out toward the character's root on the ground, none below it: on the boots it drew
        // their outline on the ground.
        float above = s.feet.y - (in.position.y * s.scale.y - 0.5);
        // And weaker down the legs, as light from above: as strong from head to foot it was a line
        // drawn around the figure.
        float high = mix(RIM_LEGS, 1.0, smoothstep(0.1, 0.75, above / max(s.rim_from.w, 1.0)));
        float3 rim = s.rim.rgb * shade * smoothstep(0.0, RIM_ROOT, above);
        // With the light at each pixel, by how the surface is turned; the outline only tells folds inside the body from its edge.
        bool turned = s.look.on.x > 0.0;
        if (turned && (uint(s.look.up.w) & 1) != 0) {
            rim = s.rim.rgb * shade * (1.0 - 0.9 * shone.share);
            float tall = body_rim_high(s, in.position.xyz);
            bool some = tall > 0.0 && any(rim > 0.0);
            float wide = body_rim_width(s, in.position.xyz) / max(s.rim_from.z, 1e-3);
            float near = some ? rim_light(s, outlines, in.position.xyz, s.rim_from.xy, wide, 1.0) : 0.0;
            float far = some ? rim_light(s, outlines, in.position.xyz, -s.rim_from.xy, wide, 1.0) : 0.0;
            c.rgb = body_rim(s, c.rgb, own, rim, tall, edge.xyz, near, far);
            // Then its light is the main rim, on its own side.
            if (tall > 0.0 && shone.share > 0.01 && s.rim.w > 0.0 && s.rim_from.z > 0.0) {
                float2 from = normalize(float2(shone.to.x, -shone.to.y) + 1e-5);
                c.rgb = shone_rim(shone, c.rgb, own, edge.xyz, s.rim.w * tall * rim_light(s, outlines, in.position.xyz, from, wide, 1.0));
            }
        } else {
            float lit_side = turned ? back_light(s, edge.xyz) * edge.w : 0.0;
            rim *= high;
            if (any(rim > 0.0)) rim *= turned ? RIM_TURNED * lit_side : rim_light(s, outlines, in.position.xyz, s.rim_from.xy, 1.0, 4.0) * 1.35;
            // Partly on the material's own colour as drawn unlit, partly a sheen, for black clothes.
            // On cloth darker than a middling one (RIM_DARKEST) it dims only half as much as the cloth, in
            // its tint: as bright as on the middling one, it looked painted on black.
            float3 cloth = RIM_SHEEN + (1.0 - RIM_SHEEN) * 4.0 * pow(saturate(own), 2.2);
            // Little of its colour: a sheen has the light's (a rusty barrel's rim was orange).
            // Over a whole side of a crate that sheen is a grey veil: there it is the material's colour, with a sheen at the very edge.
            rim *= turned ? 4.0 * pow(saturate(own), 2.2) + RIM_SHEEN * lit_side * lit_side : mix(float3(luminance(cloth)), cloth, 0.35) * max(1.0, pow(RIM_DARKEST / luminance(cloth), 0.5));
            // Added so that it nears white softly: a plain sum was cut off there on bright textures.
            float3 under = pow(saturate(c.rgb), 2.2);
            c.rgb = s.light.w == 2.0 ? pow(rim, 1.0 / 2.2) : pow(1.0 - (1.0 - under) * exp(-rim), 1.0 / 2.2);
        }
    }
    Shaded o;
    float depth = in.position.z;
    if (s.flame_fades.x != 0) {
        float left = flame_left(s, outlines, in.position.xy, depth);
        if (left == 0.0) discard_fragment();
        if (s.flame_fades.x == 1) c.a *= left; else c.rgb *= left;
    }
    o.color = saturate(c);
    // As `fragment_apply_light` and `fragment_apply_mist` lay them over the twin.
    if (s.mist.y != 0 || s.mist.z != 0) {
        float2 l = s.mist.y != 0 ? own_light.read(uint2(in.position.xy)).xy : float2(1.0, 0.0);
        o.color.rgb = saturate(o.color.rgb * l.x + RAY_COLOUR * l.y);
        if (s.mist.z != 0) {
            float4 m = mist.read(uint2(in.position.xy));
            if (s.mist.w != 0) m.rgb += RAY_COLOUR * l.y * m.a;
            o.color.rgb = saturate(m.rgb + o.color.rgb * (1.0 - m.a));
        }
    }
    if (s.flame_fades.y != 0) {
        float2 through = own_rest.read(uint2(in.position.xy)).rg;
        o.color.rgb = fire_laid(o.color.rgb, own_fire.read(uint2(in.position.xy)).rgb, float2(exp(-through.x), through.y));
    }
    if (s.mist.x != 0) {
        // The frame's ground mist here (render/mist.rs; premultiplied, its alpha what it hides).
        float4 m = mist.read(uint2(in.position.xy));
        // What must show through the mist (the battle's squares) is drawn once more over it, as much
        // of it as the mist hid.
        if (s.mist.x == 1) o.color.a *= MIST_SHOWS * m.a;
        else o.color *= MIST_SHOWS * m.a;
    }
    // The original hardware look, a blend that leaves the source's colour of what lies under it:
    // that share, for the twin's alpha (renderer.rs, `through_colour`).
    if (s.scale.w != 0.0) o.color.a = dot(o.color.rgb, float3(1.0 / 3.0));
    // The game's Z-buffer has 16 bits, and the game writes the backgrounds' depths into it: a
    // triangle lying on the ground (the battle grid) passes the test only if its depth is
    // rounded to 16 bits as well, as the hardware did.
    o.depth = round(saturate(depth) * 65535.0) / 65535.0;
    return o;
}

// --- Clearing rectangles (Clear2): x1, y1, x2, y2 in game pixels ---
struct Clear { float4 rect; float4 color; float z; };
struct Plain { float4 position [[position]]; };

vertex Plain vertex_clear(uint id [[vertex_id]], constant Clear &c [[buffer(0)]]) {
    const float2 corners[6] = { {0,0}, {1,0}, {0,1}, {1,0}, {1,1}, {0,1} };
    float2 p = mix(c.rect.xy, c.rect.zw, corners[id]);
    Plain o;
    o.position = float4(p.x / GAME_HALF_W - 1.0, 1.0 - p.y / 240.0, c.z, 1.0);
    return o;
}
fragment float4 fragment_clear(Plain in [[stage_in]], constant Clear &c [[buffer(0)]]) { return c.color; }

// --- Whole-picture passes: one triangle over everything ---
vertex Plain vertex_full(uint id [[vertex_id]]) {
    float2 uv = float2((id << 1) & 2, id & 2);
    Plain o;
    o.position = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    return o;
}

// Where a twin pixel lies in the game's 640x480 picture: the twin's size, and the whole
// number each game pixel is first blown up by in sharp bilinear scaling (display.rs); `shift`:
// how far the game's picture is moved on the twin, in game pixels (the location's world between
// whole pixels of the camera, camera.rs; 0 for everything else).
struct Fit { float2 size; float prescale; float smooth; float2 shift; };

float2 game_position(float2 twin_position, constant Fit &f) {
    return twin_position * float2(GAME_W, 480.0) / f.size - f.shift;
}

uint2 game_pixel(float2 p) {
    return min(uint2(max(p, 0.0)), uint2(GAME_LAST, 479));
}

float4 game_color(const device uint *pixels, int2 p) {
    p = clamp(p, int2(0), int2(GAME_LAST, 479));
    return unpack_unorm4x8_to_float(pixels[p.y * GAME_COLS + p.x]).zyxw;
}

// The game's own drawing into the twin: one 32-bit value per game pixel, 0xAARRGGBB, alpha 0 =
// not drawn by the game (keep the twin's pixels). Scaled like the window's software picture:
// sharp bilinear (flat inside a game pixel, a narrow smooth band at its edges).
float4 filtered(const device uint *pixels, float2 texel, float prescale, float smooth);
fragment float4 fragment_paint(Plain in [[stage_in]], const device uint *pixels [[buffer(0)]],
                               constant Fit &f [[buffer(1)]]) {
    float2 texel = game_position(in.position.xy, f);
    uint2 n = game_pixel(texel);
    if ((pixels[n.y * GAME_COLS + n.x] >> 24) == 0) discard_fragment();
    return filtered(pixels, texel, f.prescale, f.smooth);
}

// The game's colour at `texel` (game pixels, centres at .5): sharp bilinear (flat inside a game
// pixel, a narrow smooth band at its edges, `prescale` twin pixels per game pixel), or with
// `smooth` Catmull-Rom bicubic.
float4 filtered(const device uint *pixels, float2 texel, float prescale, float smooth) {
    if (smooth != 0.0) {
        // --filter smooth: Catmull-Rom bicubic over the 4x4 game pixels around.
        float2 t = texel - 0.5;
        int2 i = int2(floor(t));
        float2 g = t - floor(t);
        float2 w[4] = { g * (-0.5 + g * (1.0 - 0.5 * g)), 1.0 + g * g * (-2.5 + 1.5 * g),
                        g * (0.5 + g * (2.0 - 1.5 * g)), g * g * (-0.5 + 0.5 * g) };
        float3 sum = 0.0;
        for (int y = 0; y < 4; y++)
            for (int x = 0; x < 4; x++)
                sum += game_color(pixels, i + int2(x - 1, y - 1)).rgb * w[x].x * w[y].y;
        return float4(saturate(sum), 1.0);
    }
    float2 d = fract(texel) - 0.5;
    float range = 0.5 - 0.5 / prescale;
    float2 t = floor(texel) + (d - clamp(d, -range, range)) * prescale + 0.5 - 0.5;
    int2 i = int2(floor(t));
    float2 w = t - floor(t);
    float4 top = mix(game_color(pixels, i), game_color(pixels, i + int2(1, 0)), w.x);
    float4 bottom = mix(game_color(pixels, i + int2(0, 1)), game_color(pixels, i + int2(1, 1)), w.x);
    return float4(mix(top, bottom, w.y).rgb, 1.0);
}

// --filter metalfx: the same, with each pixel taken from MetalFX's upscaled picture of the
// whole 640x480 picture (`upscaled`, the twin's size).
fragment float4 fragment_paint_upscaled(Plain in [[stage_in]], const device uint *pixels [[buffer(0)]],
                                        constant Fit &f [[buffer(1)]], texture2d<float> upscaled [[texture(0)]]) {
    uint2 n = game_pixel(game_position(in.position.xy, f));
    if ((pixels[n.y * GAME_COLS + n.x] >> 24) == 0) discard_fragment();
    if (all(f.shift == 0.0)) return float4(upscaled.read(uint2(in.position.xy)).rgb, 1.0);
    // Shifted (the world between whole pixels of the camera): bilinear, its edge repeated where
    // the shift uncovers the twin's border.
    constexpr sampler linear(filter::linear, address::clamp_to_edge);
    float2 size = float2(upscaled.get_width(), upscaled.get_height());
    return float4(upscaled.sample(linear, (in.position.xy - f.shift * f.size / float2(GAME_W, 480.0)) / size).rgb, 1.0);
}

// The location's background drawn from its whole map (background_plane.rs), upscaled once:
// each twin pixel's place in the game's picture (`Fit`, moved with the world), its map point
// (`map_point`) sampled bilinear from `map` (the map's `map_size` pixels, upscaled). Only inside
// the clip rectangle (`clip_from` to `clip_to` in game pixels, the end exclusive; its
// sides at the frame's edges stay there when the world moves, `moved_clip`): outside it the game keeps what is there (the panel's rows, which it redraws
// only when they change), and so it does outside the map (the camera may go 50 rows below it,
// where the panel lies) by more than `past` map pixels (zoomed; the map's edge is repeated there).
struct Plane {
    float2 size; float prescale; float smooth; float2 shift; float2 camera; float2 map_size; float2 clip_from; float2 clip_to;
    float2 centre; float pull; float past;
};
// The map point seen at game position `game`: from the camera's whole-pixel position `camera`,
// zoomed around the frame's middle `centre` (`pull`: 1 / the zoom, less 1; zoom.rs, `View`).
static float2 map_point(constant Plane &p, float2 game) { return p.camera + game + (game - p.centre) * p.pull; }
static bool on_map(constant Plane &p, float2 at) { return all(at >= -p.past) && all(at <= p.map_size + p.past); }

fragment float4 fragment_background_plane(Plain in [[stage_in]], constant Plane &p [[buffer(1)]],
                                          constant float2 &finer_weight [[buffer(2)]],
                                          texture2d<float> map [[texture(0)]], texture2d<float> finer [[texture(1)]],
                                          texture2d<float> there [[texture(2)]]) {
    float2 game = in.position.xy * float2(GAME_W, 480.0) / p.size - p.shift;
    float2 at = map_point(p, game);
    if (any(game < p.clip_from) || any(game >= p.clip_to) || !on_map(p, at)) discard_fragment();
    constexpr sampler linear(filter::linear, address::clamp_to_edge);
    float3 c = map.sample(linear, at / p.map_size).rgb;
    // The model's picture fading in, or growing: then `there` has the weight of each 16 pixels' square (renderer.rs, `map_textures`).
    float weight = finer_weight.x;
    if (finer_weight.y > 0.0) weight *= there.sample(linear, at / 16.0 / float2(there.get_width(), there.get_height())).r;
    if (weight > 0.0) c = mix(c, finer.sample(linear, at / p.map_size).rgb, weight);
    return float4(c, 1.0);
}

// A background sprite over the plane (background_plane.rs): its frame now and the frame before
// it (each `size` map pixels, its corner at map point `at`), upscaled as the map
// is, sampled bilinear, each premultiplied by its upscaled shape and crossfaded (`t`: the frame
// now's weight); moved with the world and clipped as the plane. The model's colours of both are mixed in by `finer`.
struct PlaneSprite { Plane plane; float2 at; float2 size; float2 before_at; float2 before_size; float t; float finer; };

float4 sprite_layer(texture2d<float> colour, texture2d<float> shape, texture2d<float> finer, float finer_weight, float2 map, float2 at, float2 size) {
    float2 uv = (map - at) / size;
    if (any(uv < 0.0) || any(uv >= 1.0)) return float4(0.0);
    constexpr sampler linear(filter::linear, address::clamp_to_edge);
    float a = shape.sample(linear, uv).r;
    float3 c = colour.sample(linear, uv).rgb;
    if (finer_weight > 0.0) c = mix(c, finer.sample(linear, uv).rgb, finer_weight);
    return float4(c * a, a);
}

fragment float4 fragment_plane_sprite(Plain in [[stage_in]], constant PlaneSprite &s [[buffer(1)]],
                                      texture2d<float> colour [[texture(0)]], texture2d<float> shape [[texture(1)]],
                                      texture2d<float> before_colour [[texture(2)]], texture2d<float> before_shape [[texture(3)]],
                                      texture2d<float> finer [[texture(4)]], texture2d<float> before_finer [[texture(5)]]) {
    float2 game = in.position.xy * float2(GAME_W, 480.0) / s.plane.size - s.plane.shift;
    if (any(game < s.plane.clip_from) || any(game >= s.plane.clip_to)) discard_fragment();
    float2 map = map_point(s.plane, game);
    float4 now = sprite_layer(colour, shape, finer, s.finer, map, s.at, s.size);
    float4 before = s.t < 1.0 ? sprite_layer(before_colour, before_shape, before_finer, s.finer, map, s.before_at, s.before_size) : float4(0.0);
    float4 o = mix(before, now, s.t);
    if (o.a <= 0.0) discard_fragment();
    return o;
}

// The colours of a rectangle of the map, its corner at map point `from`, `scale` pixels to a map pixel, with a background sprite's
// frame laid over them as `fragment_plane_sprite` does (renderer/placed_sprites.rs). `under`: a picture of the map from
// `under_at` on, `under_size` large, of any resolution.
struct PlaceSprite { float2 from; float2 under_at; float2 under_size; float2 at; float2 size; float scale; float unused; };
kernel void place_sprite(texture2d<float> under [[texture(0)]], texture2d<float> colour [[texture(1)]], texture2d<float> shape [[texture(2)]],
                         texture2d<float, access::write> out [[texture(3)]], constant PlaceSprite &p [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {
    constexpr sampler linear(filter::linear, address::clamp_to_edge);
    float2 at = p.from + (float2(g) + 0.5) / p.scale;
    float3 c = under.sample(linear, (at - p.under_at) / p.under_size).rgb;
    float2 uv = (at - p.at) / p.size;
    if (all(uv >= 0.0) && all(uv < 1.0)) c = mix(c, colour.sample(linear, uv).rgb, shape.sample(linear, uv).r);
    out.write(float4(c, 1.0), g);
}

// The hardware zoom (ddraw.rs, Blt): the rectangle `rect` (x1, y1, x2, y2 in game pixels,
// fractions allowed) of a 640x480 picture stretched over the whole twin, with the same filters
// as the painting. The picture's pixels outside the rectangle repeat its edge (`stretch`).
struct Stretch { float2 size; float prescale; float smooth; float4 rect; };

float2 stretch_position(float2 twin_position, constant Stretch &s) {
    return s.rect.xy + twin_position / s.size * (s.rect.zw - s.rect.xy);
}

fragment float4 fragment_stretch(Plain in [[stage_in]], const device uint *pixels [[buffer(0)]],
                                 constant Stretch &s [[buffer(1)]]) {
    return filtered(pixels, stretch_position(in.position.xy, s), s.prescale, s.smooth);
}

// --filter metalfx: from MetalFX's upscaled picture of the whole 640x480 picture, bilinear.
fragment float4 fragment_stretch_upscaled(Plain in [[stage_in]], constant Stretch &s [[buffer(1)]],
                                          texture2d<float> upscaled [[texture(0)]]) {
    constexpr sampler linear(filter::linear, address::clamp_to_edge);
    return float4(upscaled.sample(linear, stretch_position(in.position.xy, s) / float2(GAME_W, 480.0)).rgb, 1.0);
}

// The game's depths into the depth twin: negative = not written by the game. Nearest.
struct Depth { float depth [[depth(any)]]; };
fragment Depth fragment_paint_depth(Plain in [[stage_in]], const device float *depths [[buffer(0)]],
                                    constant Fit &f [[buffer(1)]]) {
    uint2 p = game_pixel(game_position(in.position.xy, f));
    float z = depths[p.y * GAME_COLS + p.x];
    if (z < 0.0) discard_fragment();
    Depth o;
    o.depth = z;
    return o;
}

// The location's background's depths drawn from its whole depth map (background_plane.rs), placed
// as the colours (`Plane`), each twin pixel's depth from `depths`
// (the map's depths upscaled by `recut_depths`, or the game's own values), nearest.
fragment Depth fragment_plane_depth(Plain in [[stage_in]], constant Plane &p [[buffer(1)]],
                                    texture2d<float> depths [[texture(0)]]) {
    float2 game = in.position.xy * float2(GAME_W, 480.0) / p.size - p.shift;
    float2 at = map_point(p, game);
    if (any(game < p.clip_from) || any(game >= p.clip_to) || !on_map(p, at)) discard_fragment();
    float2 scale = float2(depths.get_width(), depths.get_height()) / p.map_size;
    Depth o;
    o.depth = depths.read(min(uint2(max(at, 0.0) * scale), uint2(depths.get_width() - 1, depths.get_height() - 1))).r;
    return o;
}

// Drawn after it with multisampling and upscaled depths: near an edge the samples that lie on its
// other side than their pixel get the depth there, by the edge's soft form (`edges`,
// `recut_edges`: the near side's share, a half on the edge), so what stands behind scenery ends
// along a smooth edge as its own outline does. Sample 0 keeps the pixel's one depth: the passes
// over the picture read that one and compare it with the map's (`before_scenery`,
// `fragment_mist_upscale`).
struct EdgeDepth { float depth [[depth(any)]]; uint samples [[sample_mask]]; };
fragment EdgeDepth fragment_plane_depth_edges(Plain in [[stage_in]], constant Plane &p [[buffer(1)]],
                                              texture2d<float> depths [[texture(0)]], texture2d<float> edges [[texture(1)]]) {
    float2 to_game = float2(GAME_W, 480.0) / p.size;
    float2 game = in.position.xy * to_game - p.shift;
    float2 at = map_point(p, game);
    if (any(game < p.clip_from) || any(game >= p.clip_to) || !on_map(p, at)) discard_fragment();
    float2 scale = float2(depths.get_width(), depths.get_height()) / p.map_size;
    int2 last = int2(depths.get_width() - 1, depths.get_height() - 1);
    uint2 q = uint2(min(int2(max(at, 0.0) * scale), last));
    float2 edge = edges.read(q).rg;
    EdgeDepth o;
    o.depth = edge.g;
    o.samples = 0;
    // No edge near, or a pixel wholly on one side.
    if (edge.g == 0.0 || edge.r < 0.02 || edge.r > 0.98) {
        discard_fragment();
        return o;
    }
    bool near_side = depths.read(q).r < edge.g;
    float2 corner = floor(in.position.xy);
    for (uint n = 1; n < SAMPLES; n++) {
        float2 t = map_point(p, (corner + get_sample_position(n)) * to_game - p.shift) * scale - 0.5;
        int2 i = int2(floor(t));
        float2 f = t - floor(t);
        float share = 0.0;
        for (int k = 0; k < 4; k++) {
            int2 c = int2(k & 1, k >> 1);
            float2 e = edges.read(uint2(clamp(i + c, int2(0), last))).rg;
            // Beyond the edge's window: as this pixel.
            share += (c.x == 0 ? 1.0 - f.x : f.x) * (c.y == 0 ? 1.0 - f.y : f.y) * (e.g == 0.0 ? edge.r : e.r);
        }
        if ((share >= 0.5) != near_side) o.samples |= 1u << n;
    }
    if (o.samples == 0) discard_fragment();
    return o;
}

// The background's depths upscaled `scale` times (scenery_depths.rs), their edges cut again along the upscaled colours: the
// game's depth picture is a rough hull of its scenery, blocky and off by several pixels. Around each of its pixels it has up
// to four layers (`recut_layers`): one surface each, whatever its slope. With one alone a fine pixel takes the bilinear blend of
// the 2 x 2 nearest game pixels, its depth steps smoothed. With more, each game pixel within `radius` votes for its layer
// (`recut_votes`), with a weight for how alike its colour is to this pixel's and how close it is, the game's own layer ahead (`prior`,
// `trust`: where colours tell little, the hull stays); the layer with the most votes among the pixels around has it
// (`recut_depths`), and its depth is that of the layer's game pixels nearest.
//
// Done for a rectangle of the map at a time. What the steps hand on holds it with a margin: the first texel lies at the map's fine
// pixel `from` (or game pixel `low_from`), which may be beyond the map's sides. The results' first texel lies at `out_from`. A
// kernel's grid begins at `grid_from`. `last`, `low_last`: the map's last pixels.
struct Recut {
    uint scale; float near; int radius; float colour; float space; float prior; float trust; float along;
    int2 from; int2 low_from; int2 out_from; int2 last; int2 low_last;
};
// The texel of what the steps hand on for the map's fine pixel `q`, or the nearest on the map.
static uint2 recut_texel(constant Recut &p, int2 q) { return uint2(clamp(q, int2(0), p.last) - p.from); }
// Colours are compared by their square roots: most of the scenery is dark, and its edges differ by little there. Not down to black,
// where the noise the model leaves would count.
static float3 recut_colour(float3 c) { return sqrt(c + 0.02); }

// For each game pixel the depths of the layers around it, the nearest first (0: no more), and its mean colour with its depth. A layer is begun by the
// nearest pixel that lies on none yet.
// `edges`: whether the depths around it differ by more than a surface.
kernel void recut_layers(texture2d<float> depths [[texture(0)]], texture2d<float> edges [[texture(1)]], texture2d<float> fine_colours [[texture(2)]],
                         texture2d<float, access::write> layers [[texture(3)]], texture2d<float, access::write> colours [[texture(4)]],
                         constant Recut &p [[buffer(0)]], constant int2 &grid_from [[buffer(1)]], uint2 grid [[thread_position_in_grid]]) {
    int2 g = int2(grid) + grid_from;
    if (any(g < int2(0)) || any(g > p.low_last)) return;
    uint2 to = uint2(g - p.low_from);
    float3 sum = 0.0;
    for (uint y = 0; y < p.scale; y++) {
        for (uint x = 0; x < p.scale; x++) sum += recut_colour(fine_colours.read(uint2(g) * p.scale + uint2(x, y)).rgb);
    }
    float own = depths.read(uint2(g)).r;
    colours.write(float4(sum / float(p.scale * p.scale), own), to);
    if (edges.read(uint2(g)).r == 0.0) {
        layers.write(float4(max(own, 1.0 / 65535.0), 0.0, 0.0, 0.0), to);
        return;
    }
    constexpr int side = 17;
    float d[side * side];
    int count = 0;
    int2 low = max(g - p.radius, int2(0)), high = min(g + p.radius, p.low_last);
    bool one = true;
    for (int y = low.y; y <= high.y; y++) {
        for (int x = low.x; x <= high.x; x++) {
            float v = depths.read(uint2(x, y)).r;
            one = one && abs(v - own) <= p.near;
            d[count++] = v;
        }
    }
    float4 all = float4(max(own, 1.0 / 65535.0), 0.0, 0.0, 0.0);
    for (int k = 1; k < 4 && !one; k++) {
        float nearest = 1e9;
        int i = 0;
        for (int y = low.y; y <= high.y; y++) {
            for (int x = low.x; x <= high.x; x++, i++) {
                float v = d[i];
                bool on = false;
                for (int j = 0; j < k; j++) on = on || abs(v - all[j]) <= p.near;
                int2 away = int2(x, y) - g;
                float far = float(away.x * away.x + away.y * away.y);
                if (!on && far < nearest) {
                    nearest = far;
                    all[k] = max(v, 1.0 / 65535.0);
                }
            }
        }
        if (nearest == 1e9) break;
    }
    layers.write(all, to);
}

// The layer of `all` (0: none) nearest to depth `d`.
static int recut_layer(float4 all, float d) {
    float4 off = select(abs(all - d), float4(2.0), all == 0.0);
    int best = 0;
    for (int k = 1; k < 4; k++) if (off[k] < off[best]) best = k;
    return best;
}

// For each fine pixel the depth it has on each layer (`out`; 0: no such), and the layer's share of the votes.
kernel void recut_votes(texture2d<float> depths [[texture(0)]], texture2d<float> layers [[texture(1)]], texture2d<float> colours [[texture(2)]],
                        texture2d<float> fine_colours [[texture(3)]],
                        texture2d<float, access::write> out [[texture(4)]], texture2d<float, access::write> shares [[texture(5)]],
                        constant Recut &p [[buffer(0)]], constant int2 &grid_from [[buffer(1)]], uint2 grid [[thread_position_in_grid]]) {
    int2 q = int2(grid) + grid_from;
    if (any(q < int2(0)) || any(q > p.last)) return;
    uint2 to = uint2(q - p.from);
    int2 last = p.low_last;
    float2 pg = (float2(q) + 0.5) / float(p.scale);
    int2 gp = clamp(int2(floor(pg)), int2(0), last);
    float2 t = pg - 0.5;
    int2 i = int2(floor(t));
    float2 f = t - floor(t);
    float w[4] = { (1.0 - f.x) * (1.0 - f.y), f.x * (1.0 - f.y), (1.0 - f.x) * f.y, f.x * f.y };
    float d[4];
    for (int k = 0; k < 4; k++) d[k] = depths.read(uint2(clamp(i + int2(k & 1, k >> 1), int2(0), last))).r;
    float4 all = layers.read(uint2(gp - p.low_from));
    if (all.y == 0.0) {
        out.write(float4(max(w[0] * d[0] + w[1] * d[1] + w[2] * d[2] + w[3] * d[3], 1.0 / 65535.0), 0.0, 0.0, 0.0), to);
        shares.write(float4(1.0, 0.0, 0.0, 0.0), to);
        return;
    }
    float3 c = recut_colour(fine_colours.read(uint2(q)).rgb);
    float4 score = 0.0, depth = 0.0, close = 0.0;
    int2 low = max(gp - p.radius, int2(0)), high = min(gp + p.radius, last);
    for (int y = low.y; y <= high.y; y++) {
        for (int x = low.x; x <= high.x; x++) {
            float2 away = float2(x, y) + 0.5 - pg;
            float far = dot(away, away);
            // Hardly counts: a third of the square's pixels.
            if (far > 58.0) continue;
            float4 n = colours.read(uint2(int2(x, y) - p.low_from));
            float3 e = n.rgb - c;
            float nearby = exp(-0.5 * far) + 1e-30;
            float4 on = float4(int4(0, 1, 2, 3) == recut_layer(all, n.a));
            score += on * exp(-dot(e, e) / p.colour - far / p.space);
            close += on * nearby;
            depth += on * nearby * n.a;
        }
    }
    // The game's own layer's head start, by how much of the four nearest lie on each: by the
    // pixel's own game pixel alone the edge kept that pixel's corners wherever colours tell nothing.
    // And by a share of all the votes (`trust`): only colours that clearly differ move the edge.
    float4 hull = 0.0, blend = 0.0;
    for (int k = 0; k < 4; k++) {
        int on = recut_layer(all, d[k]);
        hull[on] += w[k];
        blend[on] += w[k] * d[k];
    }
    score += hull * (p.prior + p.trust * dot(score, 1.0));
    float4 z = select(depth / max(close, 1e-30), blend / max(hull, 1e-30), hull > 0.0);
    out.write(select(max(z, 1.0 / 65535.0), float4(0.0), close == 0.0), to);
    shares.write(score / max(dot(score, 1.0), 1e-12), to);
}

// How far a pixel settles its layer across the edge, and how far around it looks for the way the
// edge runs (game pixels).
constant float EDGE_ACROSS = 0.4;
constant float EDGE_AROUND = 1.5;
constant int EDGE_SIDE = 8;  // the places it looks at each way, a game pixel apart, the pixel in their middle

// The share of the votes the layer at depth `z` has where the layers lie at `all` with `shares`.
static float recut_share(float4 all, float4 shares, float z, float near) {
    int k = recut_layer(all, z);
    return abs(all[k] - z) <= near ? shares[k] : 0.0;
}

// A pixel's layer is the one with the most votes around it, not of its own
// alone (a Gaussian, `EDGE_ACROSS` wide and up to `along` long
// where the edge runs straight): each pixel voting for itself left the edge frayed, with hairs and
// islands of a pixel or two on the wrong side, and a round Gaussian this narrow still left it
// ragged where colours tell little (a ladder's rungs before a floor as dark as their shaded
// edges).
kernel void recut_depths(texture2d<float> layers [[texture(0)]], texture2d<float> shares [[texture(1)]],
                         texture2d<float, access::write> out [[texture(2)]],
                         constant Recut &p [[buffer(0)]], constant int2 &grid_from [[buffer(1)]], uint2 grid [[thread_position_in_grid]]) {
    int2 q = int2(grid) + grid_from;
    if (any(q < int2(0)) || any(q > p.last)) return;
    uint2 to = uint2(q - p.from);
    float4 all = layers.read(to), own = shares.read(to);
    if (all.y == 0.0 && all.z == 0.0 && all.w == 0.0) {
        out.write(float4(all.x), to);
        return;
    }
    int top = 0;
    for (int k = 1; k < 4; k++) if (own[k] > own[top]) top = k;
    // That layer's share of the votes around. Most of them everywhere: it has this pixel.
    float share[EDGE_SIDE * EDGE_SIDE];
    float least = 1.0;
    for (int y = 0; y < EDGE_SIDE; y++) {
        for (int x = 0; x < EDGE_SIDE; x++) {
            uint2 at = recut_texel(p, q + int2(round((float2(x, y) - 0.5 * float(EDGE_SIDE - 1)) * float(p.scale))));
            float of = recut_share(layers.read(at), shares.read(at), all[top], p.near);
            share[y * EDGE_SIDE + x] = of;
            least = min(least, of);
        }
    }
    if (least > 0.5) {
        out.write(float4(all[top]), to);
        return;
    }
    // The way the edge runs here: across it the votes change the most (their structure tensor, of the squares between four places).
    float xx = 0.0, xy = 0.0, yy = 0.0;
    for (int y = 0; y < EDGE_SIDE - 1; y++) {
        for (int x = 0; x < EDGE_SIDE - 1; x++) {
            int k = y * EDGE_SIDE + x;
            float falling = share[k + EDGE_SIDE + 1] - share[k], rising = share[k + 1] - share[k + EDGE_SIDE];
            float2 g = float2(falling + rising, falling - rising);
            float2 o = float2(x, y) - 0.5 * float(EDGE_SIDE - 2);
            float weight = exp(-dot(o, o) / (2.0 * EDGE_AROUND * EDGE_AROUND));
            xx += weight * g.x * g.x;
            xy += weight * g.x * g.y;
            yy += weight * g.y * g.y;
        }
    }
    // How much it runs one way (0: a corner, 1: straight), and that way.
    float apart = sqrt((xx - yy) * (xx - yy) + 4.0 * xy * xy);
    float straight = apart / max(xx + yy, 1e-6);
    float angle = 0.5 * atan2(2.0 * xy, xx - yy);
    float2 across = float2(cos(angle), sin(angle)), along = float2(-across.y, across.x);
    float length = mix(EDGE_ACROSS, p.along, straight * straight);
    // Out to 2.2 times each spread: a fine pixel apart across the edge, half a game pixel along it.
    float step_across = 1.0 / float(p.scale), step_along = max(0.5, step_across);
    int wide = int(2.2 * EDGE_ACROSS / step_across), reach = int(2.2 * length / step_along);
    float4 sum = 0.0;
    for (int l = -reach; l <= reach; l++) {
        for (int a = -wide; a <= wide; a++) {
            // Every second line half a step on, or along an upright edge every second row would settle for itself.
            float on = (float(l) + 0.5 * float(a & 1)) * step_along;
            float2 o = float2(a * step_across / EDGE_ACROSS, on / length);
            float far = dot(o, o);
            if (far > 4.84) continue;
            uint2 at = recut_texel(p, q + int2(round((across * (a * step_across) + along * on) * float(p.scale))));
            float4 there = layers.read(at), of = shares.read(at);
            float weight = exp(-0.5 * far);
            for (int k = 0; k < 4; k++) if (all[k] > 0.0) sum[k] += weight * recut_share(there, of, all[k], p.near);
        }
    }
    int best = 0;
    for (int k = 1; k < 4; k++) if (sum[k] > sum[best]) best = k;
    out.write(float4(all[best]), to);
}

// The results: the depths, and their edges' soft form, for what must meet the scenery softly (the ground mist): the depth on the
// other side of the nearest edge (0: none within a game pixel), and how much of what is around the pixel lies on the edge's near side
// (a Gaussian half a game pixel wide: 1/2 on the edge itself, 0 and 1 a game pixel off it).
kernel void recut_edges(texture2d<float> settled [[texture(0)]], texture2d<float> layers [[texture(1)]],
                        texture2d<float, access::write> out [[texture(2)]], texture2d<float, access::write> edges [[texture(3)]],
                        constant Recut &p [[buffer(0)]], constant int2 &grid_from [[buffer(1)]], uint2 grid [[thread_position_in_grid]]) {
    int2 q = int2(grid) + grid_from;
    if (any(q < int2(0)) || any(q > p.last)) return;
    uint2 to = uint2(q - p.out_from);
    float own = settled.read(uint2(q - p.from)).r;
    out.write(float4(own), to);
    if (layers.read(uint2(q / int(p.scale) - p.low_from)).y == 0.0) {
        edges.write(float4(1.0, 0.0, 0.0, 0.0), to);
        return;
    }
    float spread = 0.5 * float(p.scale);
    int reach = int(ceil(2.2 * spread));
    float other = 0.0, nearest = 1e9;
    for (int dy = -reach; dy <= reach; dy++) {
        for (int dx = -reach; dx <= reach; dx++) {
            float d = settled.read(recut_texel(p, q + int2(dx, dy))).r;
            float far = float(dx * dx + dy * dy);
            if (abs(d - own) > p.near && far < nearest) {
                nearest = far;
                other = d;
            }
        }
    }
    if (other == 0.0) {
        edges.write(float4(1.0, 0.0, 0.0, 0.0), to);
        return;
    }
    float middle = 0.5 * (own + other), sum = 0.0, total = 0.0;
    for (int dy = -reach; dy <= reach; dy++) {
        for (int dx = -reach; dx <= reach; dx++) {
            float weight = exp(-float(dx * dx + dy * dy) / (2.0 * spread * spread));
            sum += settled.read(recut_texel(p, q + int2(dx, dy))).r < middle ? weight : 0.0;
            total += weight;
        }
    }
    edges.write(float4(sum / total, other, 0.0, 0.0), to);
}

// The scenery's depths for the shadow pass (render/shadows/map.rs) as the game's Z-buffer would
// hold them, one float (0..1) per game pixel (`GAME_COLS` × 480, `out`): the depth map at the
// pixel's middle (`map_point`) inside the clip rectangle and the map; elsewhere, and where the
// world objects wrote their own depths this frame (`objects`, 0..1; negative where none), those.
// `objects` is all negative but for the objects' pixels, `outside` the value outside (far).
struct PlaneScenery { Plane plane; float outside; uint use_objects; };
static float low_depth(texture2d<float> depths, constant Plane &p, uint2 g) {
    return depths.read(uint2(clamp(map_point(p, float2(g) + 0.5), 0.0, p.map_size - 1.0))).r;
}
kernel void plane_scenery(texture2d<float> depths [[texture(0)]], const device float *objects [[buffer(0)]],
                          device float *out [[buffer(1)]], constant PlaneScenery &p [[buffer(2)]],
                          uint2 g [[thread_position_in_grid]]) {
    if (g.x >= GAME_COLS || g.y >= 480) return;
    uint i = g.y * GAME_COLS + g.x;
    float2 game = float2(g) + 0.5;
    float z = p.outside;
    if (all(game >= p.plane.clip_from) && all(game < p.plane.clip_to) && on_map(p.plane, map_point(p.plane, game)))
        z = low_depth(depths, p.plane, g);
    if (p.use_objects != 0 && objects[i] >= 0.0) z = objects[i];
    out[i] = z;
}

// The shadow maps' pass (render/shadows/map.rs, step 3): every pixel the 3D scene shows (scenery and
// characters) is taken back into camera space from its depth and darkened by how much of the light
// the shadow map's casters hide from it. A character's depth is its camera depth; the scenery's goes
// through the location's line (calibrated from the feet).
struct ShadowParams {
    float4 light[4];                       // camera space to the map: rows; z linear 0..1
    float frame_w; float frame_h; float k; uint perspective;
    float slope; float offset; float strength; float bias;
    uint feet; float light_size; float widest; float map_size;   // the light's radius by its distance; the soft edge's widest radius (`along`'s lengths)
    uint debug; float inv_range; float lit_scale; float body;   // --shadow-debug; 1 / the map's depth range (camera units); facing buffer pixels per game pixel
    float4 light_at;                       // the light: a point (w 1) or toward it (w 0), camera space
    uint fine_scenery; uint only_clouds; uint lit_apart; uint unused;   // the scenery's depths upscaled (background_plane.rs); no shadows (`cloud_light` alone)
    float4 along; float4 beside;           // two directions on the ground at right angles, as long as each other in the world; w: 1 / the sine of the light's height, model units in a length
    float4 up;                             // height over the ground in those lengths: up . p + w
    float4 bridge[3];                      // of what hides the light from a point: its place along and across a bridge (0 to 1 on it), how far off
};
float4 light_clip(constant ShadowParams &s, float3 p) {
    return float4(dot(s.light[0].xyz, p) + s.light[0].w, dot(s.light[1].xyz, p) + s.light[1].w,
                  dot(s.light[2].xyz, p) + s.light[2].w, dot(s.light[3].xyz, p) + s.light[3].w);
}
float2 map_uv(float4 c) { return float2(c.x / c.w * 0.5 + 0.5, 0.5 - c.y / c.w * 0.5); }
// The scenery's Z at game position `g` (pixel centres at + 0.5) from the smoothed picture (no
// terraces): each of the four nearest pixels' depths carried on to `g` along its slopes, blended
// where they meet the nearest one's (the same surface).
static float smooth_scenery(float2 g, const device float4 *smooth) {
    uint2 gp = game_pixel(g);
    float2 q = clamp(g - 0.5, float2(0.0), float2(GAME_LAST, 479));
    float2 a = floor(q), t = q - a;
    float4 v = smooth[gp.y * GAME_COLS + gp.x];
    float own = v.x + dot(v.yz, q - float2(gp));
    float sum = 0.0, weights = 0.0;
    for (int j = 0; j <= 1; j++)
        for (int i = 0; i <= 1; i++) {
            float2 at = min(a + float2(i, j), float2(GAME_LAST, 479));
            float4 u = smooth[uint(at.y) * GAME_COLS + uint(at.x)];
            float z = u.x + dot(u.yz, q - at);
            float w = (i == 0 ? 1.0 - t.x : t.x) * (j == 0 ? 1.0 - t.y : t.y);
            if (abs(z - own) < 256.0 / 65535.0) { sum += w * z; weights += w; }
        }
    return weights > 0.0 ? sum / weights : own;
}
// The scenery's Z at game position `g` where the twin shows it at depth `d`: `smooth_scenery`, but where the upscaled depths moved
// an edge past `g` the game's pixel there lies on the surface across it. Then that of the pixels around that lie on the one
// seen, carried on to `g`: or a shadow on the floor ended in the game's pixels beside whatever stands before it.
constant int MOVED = 8;                         // as far as the depths' cut moves an edge (scenery_depths.rs, `RADIUS`)
constant float ACROSS = 2.0 * 440.0 / 65535.0;  // farther apart than one surface's depths there (`SURFACE`)
static float seen_scenery(float2 g, float d, const device float *scenery, const device float4 *smooth, bool fine_scenery) {
    int2 gp = int2(game_pixel(g));
    if (!fine_scenery || abs(scenery[gp.y * GAME_COLS + gp.x] - d) <= ACROSS) return smooth_scenery(g, smooth);
    float sum = 0.0, weights = 0.0;
    // Most often some lie close by, and the nearest count by far.
    for (int reach = 2; reach <= MOVED && weights == 0.0; reach *= 2) {
        int2 from = max(gp - reach, int2(0)), to = min(gp + reach, int2(GAME_LAST, 479));
        for (int y = from.y; y <= to.y; y++)
            for (int x = from.x; x <= to.x; x++) {
                int i = y * GAME_COLS + x;
                if (abs(scenery[i] - d) > ACROSS) continue;
                float2 away = g - 0.5 - float2(x, y);
                float w = 1.0 / (dot(away, away) * dot(away, away) + 0.01);
                sum += w * (smooth[i].x + dot(smooth[i].yz, away));
                weights += w;
            }
    }
    return weights > 0.0 ? sum / weights : smooth_scenery(g, smooth);
}
// The camera-space point at game position `g` and camera depth `depth`. Screen x, y are 0.998 x
// the camera's, as its depth (render/shadows/map.rs, SCREEN_DEPTH). Direct3D's pixel centres lie
// at whole coordinates.
static float3 camera_point(float2 g, float depth, constant ShadowParams &s) {
    float2 sc = g - 0.5;
    float nx = 2.0 * sc.x / s.frame_w - 1.0, ny = 1.0 - 2.0 * sc.y / s.frame_h;
    float cz = -depth;
    return s.perspective != 0 ? float3(nx * cz / (s.k * 0.998), ny * cz / (s.k * 0.998), cz) : float3(nx / 0.998, ny / 0.998, cz);
}
// How far a floor may lie off a caster's ground and still count as it, and how far the scenery
// seen must lie above a step of the way to the light to hide it (model units: a character is
// about 25 tall). A point lies under the ground from `BELOW` down, wholly (in the walk) from `LOWER`: the
// walk's depths put a walkway's floor within 1.5 of its characters' ground, the water beside it 2 to 4 lower.
constant float FLOOR_GAP = 3.0;
constant float BELOW = 1.5;
constant float LOWER = 2.0;
// How much of a caster's own offset the ground takes at a point `h` (model units) over the caster's ground. With a
// bridge in the location, none on the floors well below: whoever crossed it bent them, and moved its shadow there.
static float bends(float h, constant ShadowParams &s) {
    return any(s.bridge[0].xyz != 0.0) ? 1.0 - smoothstep(LOWER, 2.0 * LOWER, -h) : 1.0;
}
// The scenery's camera depth at game position `g`: its Z `z` through the location's line,
// bent toward each caster's own offset near its feet (render/shadows/map.rs, feet_offset): weighted
// by 1 / distance², so at a caster's feet exactly its offset, and smoothly between casters.
// Casters whose offset is unknown (w 1e9) don't count.
static float scenery_depth_of(float z, float2 g, constant ShadowParams &s, constant float4 *feet) {
    float wsum = 0.0, wbend = 0.0;
    for (uint i = 0; i < s.feet; i++) {
        if (abs(feet[i].w) >= 1.0) continue;
        float2 to = feet[i].xy - (g - 0.5);
        float w = 1.0 / (dot(to, to) + 1.0);
        wsum += w;
        float4 ground = feet[s.feet + i];
        wbend += w * feet[i].w * bends(dot(ground.xyz, camera_point(g, (z - s.offset - feet[i].w) / s.slope, s)) + ground.w, s);
    }
    float bend = wsum > 0.0 ? wbend / wsum : 0.0;
    return (z - s.offset - bend) / s.slope;
}
static float scenery_depth(float2 g, constant ShadowParams &s, constant float4 *feet, const device float4 *smooth) {
    return scenery_depth_of(smooth_scenery(g, smooth), g, s, feet);
}
// Where camera-space point `p` lies on screen, as a game position (the inverse of `camera_point`).
static float2 game_of(float3 p, constant ShadowParams &s) {
    float2 n = s.perspective != 0 ? p.xy * (s.k * 0.998) / p.z : p.xy * 0.998;
    return float2((n.x + 1.0) * 0.5 * s.frame_w, (1.0 - n.y) * 0.5 * s.frame_h) + 0.5;
}
// Whether what is seen at game position `g` with depth `d` stands before the scenery: a character or
// an object (its depth is the camera depth).
static bool before_scenery(float2 g, float d, const device float *scenery, texture2d<float> fine, texture2d<float> low,
                           constant Plane &plane, bool fine_scenery) {
    uint2 gp = game_pixel(g);
    float zs = scenery[gp.y * GAME_COLS + gp.x];
    if (fine_scenery) {
        // The scenery's depth as the depth twin got it from the upscaled map (`fragment_plane_depth`,
        // edges cut along the colours), unless a background sprite's own were painted here (the
        // scenery's game-pixel depth is then not the map's).
        float2 at = map_point(plane, g);
        if (all(g >= plane.clip_from) && all(g < plane.clip_to) && on_map(plane, at) && abs(zs - low_depth(low, plane, gp)) < 1e-6) {
            float2 scale = float2(fine.get_width(), fine.get_height()) / plane.map_size;
            zs = fine.read(min(uint2(max(at, 0.0) * scale), uint2(fine.get_width() - 1, fine.get_height() - 1))).r;
        }
    }
    return d < zs - 0.0002;
}
// Whether a bridge stands between the light and camera point `p`.
static bool under_bridge(float3 p, constant ShadowParams &s) {
    float3 at = float3(dot(s.bridge[0].xyz, p) + s.bridge[0].w, dot(s.bridge[1].xyz, p) + s.bridge[1].w, dot(s.bridge[2].xyz, p) + s.bridge[2].w);
    return all(at.xy >= 0.0) && all(at.xy <= 1.0) && at.z > 0.0;
}
// Points spread evenly over a disc of radius 1 (a sunflower's seeds), turned by `turn` (cosine, sine).
static float2 on_disc(int i, int of, float2 turn) {
    float r = sqrt((float(i) + 0.5) / float(of)), a = 2.3999632 * float(i);
    float2 p = r * float2(cos(a), sin(a));
    return float2(p.x * turn.x - p.y * turn.y, p.x * turn.y + p.y * turn.x);
}
// Every pixel turns its points differently (interleaved gradient noise, 0 to 1): their pattern is a fine grain that the
// upscale blends away, not bands along the edge.
static float grain(float2 pixel) { return fract(52.9829189 * fract(dot(floor(pixel), float2(0.06711056, 0.00583715)))); }
static float2 turned(float2 pixel) { float a = 6.2831853 * grain(pixel); return float2(cos(a), sin(a)); }
constant int SEARCHED = 16;
constant int LOOKED_UP = 32;
// The narrowest and the widest soft edge's radius on a body, in the map's texels.
constant float2 BODY_EDGE = float2(2.5, 14.0);
// How much of the light (0 all, 1 none) the casters hide from the scenery at camera point `p`,
// game position `g`, and whose shadow it is (`whose`: the caster's feet's index + 1, 0 none). The light
// is a disc, so a shadow is sharp where the caster touches the ground and softer the farther above it
// what casts it is (percentage-closer soft shadows): first the casters over the widest area that can matter
// say how high above the point they are (`SEARCHED`), then the share of the light is taken over the
// area the disc covers through a hole that high (`LOOKED_UP`). The areas lie on the ground (`along`,
// `beside`), not in the map or on the screen: seen along the ground they are as flat as the ground is, and in
// the walk's flattened world, where the light sees the ground nearly edge-on, still round on it.
// Every point of them is held to its own depth in the map, so no bias is needed. `radius`: the soft edge's (debug).
static float scenery_shadow(float2 pixel, float2 g, float3 p, constant ShadowParams &s, constant float4 *feet, depth2d<float> map,
                            texture2d<ushort> owners, texture2d<float> min_map, thread uint &whose, thread float &radius) {
    constexpr sampler nearest(coord::normalized, filter::nearest, address::clamp_to_edge);
    constexpr sampler lit(coord::normalized, filter::linear, address::clamp_to_edge, compare_func::less_equal);
    whose = 0;
    radius = 0.0;
    float4 c = light_clip(s, p);
    if (c.w <= 0.0) return 0.0;
    float4 ca = light_clip(s, p + s.along.xyz) - c, cb = light_clip(s, p + s.beside.xyz) - c;
    // What a screen pixel covers of the ground: never sampled finer than that, or the edges are steps
    // again. `side`, `down`: most of a game pixel each way on the ground (in `along`, `beside`).
    const float tiny = 0.001;
    float2 ja = (game_of(p + tiny * s.along.xyz, s) - game_of(p, s)) / tiny, jb = (game_of(p + tiny * s.beside.xyz, s) - game_of(p, s)) / tiny;
    float det = ja.x * jb.y - ja.y * jb.x;
    float2 side = 0.0, down = 0.0;
    if (abs(det) > 1e-3) {
        side = 0.7 * float2(jb.y, -ja.y) / det;
        down = 0.7 * float2(-jb.x, ja.x) / det;
        down *= min(1.0, 0.5 * s.widest / max(length(down), 1e-9));
    }
    // Early out: no caster nearer to the light over the whole area that can matter (`min_map`,
    // `Gpu::close`: level l holds the minimum of 2^(l+1) texels square).
    float2 uv = map_uv(c);
    float over = s.widest + length(side) + length(down);
    float2 reach = over * 0.5 * (abs(ca.xy - ca.w * c.xy / c.w) + abs(cb.xy - cb.w * c.xy / c.w)) / max(c.w - over * (abs(ca.w) + abs(cb.w)), 0.1 * c.w);
    if (any(uv + reach < 0.0) || any(uv - reach > 1.0)) return 0.0;
    int last = int(s.map_size) - 1;
    int2 lo = clamp(int2(floor((uv - reach) * s.map_size)) - 1, int2(0), int2(last));
    int2 hi = clamp(int2(floor((uv + reach) * s.map_size)) + 1, int2(0), int2(last));
    int span = max(hi.x - lo.x + 1, hi.y - lo.y + 1);
    int level = clamp(int(ceil(log2(float(span)))) - 1, 0, int(min_map.get_num_mip_levels()) - 1);
    int2 i0 = lo >> (level + 1), i1 = hi >> (level + 1);
    float m = 1.0;
    for (int y = i0.y; y <= i1.y; y++)
        for (int x = i0.x; x <= i1.x; x++) m = min(m, min_map.read(uint2(x, y), uint(level)).r);
    if (m >= c.z + over * (abs(ca.z) + abs(cb.z))) return 0.0;
    float2 turn = turned(pixel);
    float sum = 0.0, found = 0.0, best = 1e30;
    for (int i = 0; i < SEARCHED; i++) {
        float2 o = on_disc(i, SEARCHED, turn);
        float2 q = s.widest * o + side * o.x + down * o.y;
        float4 t = c + q.x * ca + q.y * cb;
        float2 at = map_uv(t);
        if (any(at < 0.0) || any(at >= 1.0)) continue;
        float z = map.sample(nearest, at);
        if (z >= t.z) continue;
        // How far below what hides the light from it this point is, as a share of the way to the light.
        float gap = (t.z - z) / s.inv_range;
        sum += s.light_at.w != 0.0 ? gap / t.w : gap;
        found += 1.0;
        uint who = owners.read(uint2(at * s.map_size)).r;
        if (who == 0 || who > s.feet) continue;
        float2 to = feet[who - 1].xy - (g - 0.5);
        if (dot(to, to) < best) { best = dot(to, to); whose = who; }
    }
    if (found == 0.0) return 0.0;
    float3 way = s.light_at.w != 0.0 ? s.light_at.xyz - p : normalize(s.light_at.xyz);
    float height = max(dot(s.up.xyz, way), 0.0) * sum / found;
    radius = min(s.light_size * height * s.along.w, s.widest);
    float hidden = 0.0;
    for (int i = 0; i < LOOKED_UP; i++) {
        float2 o = on_disc(i, LOOKED_UP, turn);
        float2 q = radius * o + side * o.x + down * o.y;
        float4 t = c + q.x * ca + q.y * cb;
        float2 at = map_uv(t);
        if (all(at > 0.0) && all(at < 1.0)) hidden += 1.0 - map.sample_compare(lit, at, min(t.z - 1e-5, 1.0));
    }
    return hidden / float(LOOKED_UP);
}
// The painted ground at game position `g`, camera depth `depth`, taken as the ground the characters around
// it stand on (their planes, by 1 / distance² from their feet) where it lies about as high: it is painted
// only to within a step or so, and a shadow on it began a few pixels off the boot that casts
// it. What is higher or lower (a wall, a crate, a lower floor) keeps its own depth.
constant float2 AT_GROUND = float2(1.0, 2.5);  // model units, all to nothing
static float grounded(float2 g, float depth, constant ShadowParams &s, constant float4 *feet) {
    float3 p = camera_point(g, depth, s);
    // The way along the line of sight as the depth grows by 1.
    float3 on = camera_point(g, depth + 1.0, s) - p;
    float sum = 0.0, weights = 0.0;
    for (uint i = 0; i < s.feet; i++) {
        float4 ground = feet[s.feet + i];
        float h = dot(ground.xyz, p) + ground.w, per = dot(ground.xyz, on);
        if (abs(per) < 1e-6) continue;
        float2 to = feet[i].xy - (g - 0.5);
        float w = 1.0 / (dot(to, to) + 1.0);
        sum += w * (1.0 - smoothstep(AT_GROUND.x, AT_GROUND.y, abs(h))) * -h / per;
        weights += w;
    }
    return weights > 0.0 ? depth + sum / weights : depth;
}
// Where a light falls on the painted scenery at game position `g`, seen at depth `d` (its camera depth): what every light
// that casts shadows takes.
static float lit_ground(float2 g, float d, const device float *scenery, constant ShadowParams &s, constant float4 *feet, const device float4 *smooth) {
    return grounded(g, scenery_depth_of(seen_scenery(g, d, scenery, smooth, s.fine_scenery != 0), g, s, feet), s, feet);
}
// The walk's "not through floors" (`shadow_light`): how much of `shadowed`, the shadow of caster `whose` (from 1),
// stays at a point at game position `g` that lies `h` under that caster's ground.
static float past_ledge(float shadowed, float h, float2 g, uint whose, constant ShadowParams &s, constant float4 *feet, const device float4 *smooth) {
    float4 ground = feet[s.feet + whose - 1];
    float whole = shadowed;
    // Unless the ground goes down to it from the caster's feet in a slope (a bridge between
    // two floors), without a ledge: a drop of half the way or more at once. Only up the
    // screen, or on stairs: what gets lower down the screen may be a wall's front.
    float2 from = feet[whose - 1].xy + 0.5;
    uint2 gp = game_pixel(g);
    if (g.y > from.y && smooth[gp.y * GAME_COLS + gp.x].w == 0.0) shadowed = 0.0;
    float last = 0.0;
    for (int i = 1; i <= 8 && shadowed > 0.0; i++) {
        float2 gs = mix(from, g, float(i) / 8.0);
        float seen = dot(ground.xyz, camera_point(gs, scenery_depth(gs, s, feet, smooth), s)) + ground.w;
        if (last - seen > -0.5 * h) shadowed = 0.0;
        last = seen;
    }
    // Who walks on stairs or a bridge has nothing under them to stop it (render/shadows/ramps.rs, `share`).
    // And at the limit it is no switch, or a floor's rim lost and got its shadow with each step.
    return mix(shadowed, whole, max(feet[whose - 1].z, 1.0 - smoothstep(BELOW, LOWER, -h)));
}
// Whose shadow a place in the map holds (from 1), looked for a few texels around, too: the map's closed gaps
// have no owner. 0 for none, and a bridge's.
static uint shadow_of(texture2d<ushort> owners, float2 uv, constant ShadowParams &s) {
    int2 at = int2(uv * s.map_size);
    const int2 around[9] = { int2(0, 0), int2(-2, 0), int2(2, 0), int2(0, -2), int2(0, 2), int2(-5, 0), int2(5, 0), int2(0, -5), int2(0, 5) };
    for (int i = 0; i < 9; i++) {
        uint who = owners.read(uint2(clamp(at + around[i], int2(0), int2(int(s.map_size) - 1)))).r;
        if (who > 0 && who <= s.feet) return who;
    }
    return 0;
}
// The light at a twin pixel (`fragment_shadow_light`), or with `--shadow-debug` a colour
// (`fragment_shadow`): the twin is multiplied by it. `debug` is `--shadow-debug`: a constant 0 in
// `fragment_shadow_light`, so the compiler drops the debug branches there (with them the shader
// needs more registers and runs slower even where they aren't taken).
static float4 shadow_light(float2 pixel, depth2d<float> depth, depth2d<float> map, const device float *scenery,
                           texture2d<float> fine, texture2d<float> low, constant Plane &plane,
                           constant ShadowParams &s, constant float4 *feet, constant Fit &f,
                           const device float4 *smooth, texture2d<float> facing, texture2d<ushort> owners,
                           texture2d<float> min_map, uint debug) {
    constexpr sampler nearest(coord::normalized, filter::nearest, address::clamp_to_edge);
    // Compares with the map and blends the 2 x 2 nearest texels' answers (hardware filtering):
    // 1 where the point is lit. Outside the map (and where no caster was drawn, depth 1) lit.
    constexpr sampler lit(coord::normalized, filter::linear, address::clamp_to_edge, compare_func::less_equal);
    float d = depth.read(uint2(pixel));
    if (d >= 1.0 || debug == 3) return float4(1.0);
    float2 g = game_position(pixel, f);
    bool character = before_scenery(g, d, scenery, fine, low, plane, s.fine_scenery != 0);
    // A vertex's screen depth is 0.998 x its camera depth (render/shadows/map.rs, SCREEN_DEPTH).
    float camera_depth = character ? d / 0.998 : lit_ground(g, d, scenery, s, feet, smooth);
    if (debug == 1) return character ? float4(1.0, 0.3, 0.3, 1.0) : float4(0.3, 1.0, 0.3, 1.0);
    // On the characters only a share of the strength (`--shadow-body`): lit from behind, nearly
    // all of a body the camera sees is turned from the light (full strength is too dark).
    float strength = character ? s.strength * s.body : s.strength;
    // A character's own lighting from the shadows' light (render/shadows/map.rs, vertex_facing): n · L of
    // its smooth normals, from the facing buffer where its surface there is this pixel's (within
    // 1% of the depth); a side turned from the light darkens like a shadow, by up to `strength`.
    float lit_by = 1.0;
    bool found = false;
    float2 fl = 0.0;
    if (character) {
        uint2 fp = min(uint2(g * s.lit_scale), uint2(facing.get_width() - 1, facing.get_height() - 1));
        fl = facing.read(fp).xy;
        found = fl.y > 0.0 && abs(fl.y - camera_depth) < 0.01 * camera_depth;
        if (found && s.lit_apart == 0) lit_by = smoothstep(-0.1, 0.5, fl.x);
    }
    if (debug == 7) return !character ? float4(0.6, 0.6, 0.6, 1.0) : (found ? float4(float3(lit_by), 1.0) : float4(1.0, 0.2, 0.2, 1.0));
    float2 sc = g - 0.5;                   // Direct3D's pixel centres at whole coordinates
    float3 p = camera_point(g, camera_depth, s);
    // The nearest caster's ground (`--shadow-debug 11`): on it green, below it red, above blue,
    // fading over 10 model units; characters grey.
    if (debug == 11) {
        if (character || s.feet == 0) return float4(0.5, 0.5, 0.5, 1.0);
        float best11 = 1e30; uint at11 = 0;
        for (uint i = 0; i < s.feet; i++) {
            float2 to = feet[i].xy - sc;
            if (dot(to, to) < best11) { best11 = dot(to, to); at11 = i; }
        }
        float h11 = dot(feet[s.feet + at11].xyz, p) + feet[s.feet + at11].w;
        if (abs(h11) < BELOW) return float4(0.3, 1.0, 0.3, 1.0);
        float t11 = clamp(abs(h11) / 10.0, 0.3, 1.0);
        return h11 < 0.0 ? float4(t11, 0.2, 0.2, 1.0) : float4(0.2, 0.2, t11, 1.0);
    }
    if (!character) {
        uint whose; float radius;
        float shadowed = scenery_shadow(pixel, g, p, s, feet, map, owners, min_map, whose, radius);
        // Whose shadow: green where the map named a caster, red where none; the soft edge's radius: black 0, white the widest.
        if (debug == 10) return whose > 0 ? float4(0.3, 1.0, 0.3, 1.0) : float4(1.0, 0.3, 0.3, 1.0);
        if (debug == 8) return float4(float3(radius / max(s.widest, 1e-9)), 1.0);
        if (debug == 2) return shadowed > 0.5 ? float4(1.0, 0.3, 0.3, 1.0) : float4(0.3, 0.3, 1.0, 1.0);
        // Not through a floor: the map holds only the casters, so their shadows reach down through
        // the floor they stand on onto any lower level the camera sees beside it (the original's
        // shadows lie only on the ground around the feet). For a point below the ground of the
        // caster whose shadow it is:
        // - In the walk, lit past a ledge: its world is flattened (characters stand facing the camera, the light
        //   is a made-up direction), so the way to the light says nothing about what lies on it; a
        //   hero on a walkway shadowed the water beside it, the way crossing the floor's height out
        //   over the water.
        // - In a battle, lit if its way up to that ground runs under the scenery: at some step the
        //   scenery seen there lies above the step (inside a floor's side or under it), or where the
        //   way crosses the ground the scenery seen lies on it or higher (the floor, or a railing or
        //   pipe on it). Where the way runs in the open (the scenery seen below it all the way: a
        //   drop beyond a ledge) the shadow stays.
        if (shadowed > 0.0 && whose > 0) {
            float4 ground = feet[s.feet + whose - 1];
            float h = dot(ground.xyz, p) + ground.w;
            float3 way = s.light_at.w != 0.0 ? s.light_at.xyz - p : s.light_at.xyz;
            float rise = dot(ground.xyz, way);
            // The ground is bent to the feet of all around (`scenery_depth`): close to another caster's a floor a
            // step below this one's passed for a lower one, and lost its shadow for some frames.
            if (h < -BELOW && s.perspective == 0 && abs(feet[whose - 1].w) < 1.0)
                h = max(h, dot(ground.xyz, camera_point(g, (seen_scenery(g, d, scenery, smooth, s.fine_scenery != 0) - s.offset - feet[whose - 1].w) / s.slope, s)) + ground.w);
            // A bridge's shadow stays whole where another one falls into it (the map knows the nearest caster only).
            if (h < -BELOW && s.perspective == 0 && !under_bridge(p, s)) {
                shadowed = past_ledge(shadowed, h, g, whose, s, feet, smooth);
            } else if (h < -BELOW && s.perspective != 0 && rise > 0.0) {
                float3 crossing = p + way * (-h / rise);
                for (int i = 1; i <= 8 && shadowed > 0.0; i++) {
                    float k = float(i) / 8.0;
                    float3 step_at = mix(p, crossing, k);
                    float2 gs = game_of(step_at, s);
                    if (any(gs < 0.0) || gs.x >= s.frame_w || gs.y >= s.frame_h) break;
                    float seen = dot(ground.xyz, camera_point(gs, scenery_depth(gs, s, feet, smooth), s)) + ground.w;
                    if (i == 8 ? seen > -FLOOR_GAP : seen > h * (1.0 - k) + FLOOR_GAP) shadowed = 0.0;
                }
            }
        }
        return float4(float3(1.0 - strength * shadowed), 1.0);
    }
    if (debug == 8 || debug == 10) return float4(0.5, 0.5, 0.5, 1.0);
    // The surface's normal from how the rebuilt position changes between neighbouring pixels,
    // turned toward the camera; and the way to the light.
    float3 n = cross(dfdx(p), dfdy(p));
    n = length(n) > 0.0 ? normalize(n) : float3(0.0, 0.0, 1.0);
    if (dot(n, -p) < 0.0 && s.perspective != 0) n = -n;
    if (dot(n, float3(0.0, 0.0, 1.0)) < 0.0 && s.perspective == 0) n = -n;
    float3 to_light = normalize(s.light_at.w != 0.0 ? s.light_at.xyz - p : s.light_at.xyz);
    if (debug == 4) {
        // How well a character's own surface finds itself in the map (no offset, no bias): within
        // a texel's depth green, behind red, in front (the map deeper: geometry missing or moved)
        // blue; scenery grey.
        float4 c4 = light_clip(s, p);
        float2 uv4 = map_uv(c4);
        float m4 = map.sample(nearest, uv4);
        float2 e4 = map_uv(light_clip(s, p + float3(0.01, 0.0, 0.0))) - uv4;
        float tw = 0.01 / (max(length(e4), 1e-6) * s.map_size) * s.inv_range;
        float diff = (c4.z - m4) / tw;
        return abs(diff) < 1.0 ? float4(0.3, 1.0, 0.3, 1.0) : (diff > 0.0 ? float4(1.0, 0.3, 0.3, 1.0) : float4(0.3, 0.3, 1.0, 1.0));
    }
    // The map holds the casters' faces turned from the light (render/shadows/map.rs, away_from_light), so
    // a character's side turned from the light finds itself there, not its other side: it stays
    // the game's lighting's to darken, and what lies between it and the light still shades it.
    if (debug == 6 && dot(n, to_light) < 0.1) return float4(1.0, 1.0, 0.3, 1.0);
    // Normal offset: the point moved by 1.5 map texels along its normal toward the light's side
    // before the lookup (on a side turned from the light into the body, in front of its own
    // face in the map), so a surface doesn't shade itself.
    float4 c0 = light_clip(s, p);
    float2 e1 = map_uv(light_clip(s, p + float3(0.01, 0.0, 0.0))) - map_uv(c0);
    float2 e2 = map_uv(light_clip(s, p + float3(0.0, 0.01, 0.0))) - map_uv(c0);
    float texel_world = 0.01 / (max(max(length(e1), length(e2)), 1e-6) * s.map_size);
    // Measured in the map: the walk's camera space is squashed in depth (height becomes a small
    // depth difference), so a step of texel_world along a normal facing the camera can cross many
    // texels; the step is cut to what moves the lookup 1.5 texels.
    float3 toward = dot(n, to_light) < 0.0 ? -n : n;
    float2 per = map_uv(light_clip(s, p + toward * texel_world)) - map_uv(c0);
    float moved = length(per) * s.map_size;
    p += toward * 1.5 * texel_world / max(moved, 1.0);
    float4 c = light_clip(s, p);
    if (c.w <= 0.0) return float4(float3(1.0 - strength * (1.0 - lit_by)), 1.0);
    float2 uv = map_uv(c);
    if (any(uv < 0.0) || any(uv > 1.0)) return debug == 2 ? float4(0.3, 0.3, 1.0, 1.0) : float4(float3(1.0 - strength * (1.0 - lit_by)), 1.0);
    if (debug == 5) {
        // How far in front of the point (toward the light) the surface that shades it is: lit
        // green; shaded yellow when it is close (its own neighbouring faces), red when far.
        float m = map.sample(nearest, uv);
        if (m >= 1.0 || c.z - s.bias <= m) return float4(0.3, 1.0, 0.3, 1.0);
        float t = clamp((c.z - m) / s.inv_range / 0.02, 0.0, 1.0);
        return float4(1.0, 1.0 - t, 0.2, 1.0);
    }
    if (debug == 2 || debug == 6) {
        float m = map.sample(nearest, uv);
        return m >= 1.0 ? float4(0.3, 0.3, 1.0, 1.0) : (c.z - s.bias > m ? float4(1.0, 0.3, 0.3, 1.0) : float4(0.3, 1.0, 0.3, 1.0));
    }
    // A side that hardly faces the light gets hardly any of it to lose (the light at each pixel has it dark
    // already): there a shadow drew steps and speckles, lying nearly along the surface.
    float faces = s.lit_apart == 0 ? 1.0 : smoothstep(0.0, 0.4, found ? fl.x : 1.0);
    if (faces == 0.0) return float4(1.0);
    // Early out: where no map texel within the widest edge's reach is nearer to the light than this point
    // (less its bias), every tap answers lit (`min_map`, as in `scenery_shadow`).
    // The bias grows with the texel (2 of them), against speckles where texels are large.
    float texel = 1.0 / s.map_size, bias = s.bias + 2.0 * texel_world * s.inv_range;
    // How the surface's own depth in the map changes along the map, up to a steep slope: over a wide edge a flat one shades itself.
    float3 t1 = normalize(abs(n.x) < 0.7 ? cross(n, float3(1.0, 0.0, 0.0)) : cross(n, float3(0.0, 1.0, 0.0))) * 0.01, t2 = cross(n, t1);
    float4 c1 = light_clip(s, p + t1), c2 = light_clip(s, p + t2);
    float2 u1 = map_uv(c1) - uv, u2 = map_uv(c2) - uv;
    float area = u1.x * u2.y - u1.y * u2.x, steep = 3.0 * texel_world * s.map_size * s.inv_range;
    float2 slope = abs(area) > 1e-14 ? float2((c1.z - c.z) * u2.y - (c2.z - c.z) * u1.y, (c2.z - c.z) * u1.x - (c1.z - c.z) * u2.x) / area : float2(0.0);
    slope *= min(1.0, steep / max(length(slope), 1e-9));
    float widest = BODY_EDGE.y * texel;
    if (debug == 0) {
        int last = int(s.map_size) - 1;
        int2 lo = clamp(int2(floor((uv - widest) * s.map_size - 0.5)) - 1, int2(0), int2(last));
        int2 hi = clamp(int2(floor((uv + widest) * s.map_size - 0.5)) + 2, int2(0), int2(last));
        int2 i0 = lo >> 4, i1 = hi >> 4;
        float m = 1.0;
        for (int y = i0.y; y <= i1.y; y++)
            for (int x = i0.x; x <= i1.x; x++)
                m = min(m, min_map.read(uint2(x, y), 3).r);
        if (m >= min(c.z - bias + length(slope) * widest, 1.0)) return float4(float3(1.0 - strength * (1.0 - min(1.0, lit_by))), 1.0);
    }
    // As soft as on the ground: the farther what hides the light, the wider the edge (`scenery_shadow`).
    float2 turn = turned(pixel);
    float gaps = 0.0, hiding = 0.0;
    for (int i = 0; i < SEARCHED; i++) {
        float2 o = widest * on_disc(i, SEARCHED, turn);
        float own = c.z - bias + dot(slope, o), z = map.sample(nearest, uv + o);
        if (z < own) { gaps += (own - z) / s.inv_range; hiding += 1.0; }
    }
    float shadowed = 0.0;
    if (hiding > 0.0) {
        float radius = clamp(s.light_size * gaps / hiding / texel_world, BODY_EDGE.x, BODY_EDGE.y) * texel;
        for (int i = 0; i < LOOKED_UP; i++) {
            float2 o = radius * on_disc(i, LOOKED_UP, turn);
            shadowed += 1.0 - map.sample_compare(lit, uv + o, min(c.z - bias + dot(slope, o), 1.0));
        }
        shadowed *= faces / float(LOOKED_UP);
    }
    // What is no caster (a chest) takes shadows as the floor it stands on does: not from who stands on a platform above.
    if (!found && shadowed > 0.0 && s.perspective == 0 && !under_bridge(p, s)) {
        uint whose = shadow_of(owners, uv, s);
        float h = whose > 0 ? dot(feet[s.feet + whose - 1].xyz, p) + feet[s.feet + whose - 1].w : 0.0;
        if (h < -BELOW) shadowed = past_ledge(shadowed, h, g, whose, s, feet, smooth);
    }
    return float4(float3(1.0 - strength * (1.0 - min(1.0 - shadowed, lit_by))), 1.0);
}

// The clouds' shadows (render/clouds.rs): `kind` 0 none, 1 a battle's picture in perspective, 2 a
// walking map of heights. The scenery's Z is `z0 + height / (pitch_sin + y pitch_cos)` on a
// battle's ground; a walking map's walls rise `rise` pixels for a Z of 1.
struct Clouds {
    float2 camera; float2 centre; float2 map_size; float2 drift_a; float2 drift_b; float2 moon;
    float pull; float kind; float strength; float per_unit;
    float z0; float height; float focal; float pitch_sin; float pitch_cos; float rise;
    float debug; float cell;
    float rays; float step;   // the Z between two values of the depth picture
};
// Where what is seen at game position `g` with depth `z` lies in the location (render/ground.rs,
// `Ground::place`; `kind` 1 a battle's picture in perspective, 2 a walking map of heights): `at` its
// map point, `below` the map point of the ground under it, `place` across and away over the
// ground and `up` its height over it. A character's depth is near enough to the scenery's: the
// game compares the two.
static void location_place(float2 g, float z, float2 camera, float2 centre, float2 map_size, float pull, float kind,
                           float z0, float height, float focal, float pitch_sin, float pitch_cos, float rise,
                           thread float2 &at, thread float2 &below, thread float2 &place, thread float &up) {
    at = camera + g + (g - centre) * pull;
    below = at;
    if (kind == 2.0) {
        float risen = (z0 - z) * rise;
        below.y = at.y + risen;
        place = float2(at.x, -below.y / pitch_sin);
        up = risen / pitch_cos;
    } else {
        float2 p = (at - 0.5 * map_size) / focal;
        float away = max(z - z0, 1e-4);
        up = height - away * (pitch_sin + p.y * pitch_cos);
        place = float2(p.x * away, away * (pitch_cos - p.y * pitch_sin));
        // Straight down on the ground, and that on the picture.
        float r = place.y / height;
        float y = (pitch_cos - r * pitch_sin) / max(r * pitch_cos + pitch_sin, 1e-3);
        below = float2(place.x * (pitch_sin + y * pitch_cos) / height, y) * focal + 0.5 * map_size;
    }
}
// The depth to take the clouds at for scenery seen at game position `g` with depth `z`: in a battle
// what lies within a step or so of the level ground is on it. The depth picture's steps are rows of
// the picture high there, and a cloud's edge, moved aside by each, was cut into bands.
static float level_depth(float2 g, float z, constant Clouds &c) {
    if (c.kind != 1.0) return z;
    float y = (c.camera.y + g.y + (g.y - c.centre.y) * c.pull - 0.5 * c.map_size.y) / c.focal;
    float ground = c.z0 + c.height / max(c.pitch_sin + y * c.pitch_cos, 1e-3);
    return mix(ground, z, smoothstep(1.0, 3.0, abs(z - ground) / c.step));
}
constant float CLOUD_BEND = 0.10;
// How far the clouds' shapes are bent aside at a place, by the pattern at a pace of its own: their
// edges curl, and change as they go (whole multiples of the drift, which wraps at 1).
static float2 cloud_bend(float2 place, constant Clouds &c, texture2d<float> pattern) {
    constexpr sampler repeated(coord::normalized, filter::linear, address::repeat);
    float2 p = place * c.per_unit;
    return CLOUD_BEND * (float2(pattern.sample(repeated, p * 0.6 + c.drift_a).g, pattern.sample(repeated, p.yx * 0.7 + 2.0 * c.drift_a.yx).g) - 0.5);
}
// How thick the clouds are on the way to the moon from a point of the location (`location_place`'s
// `place` and `up`), 0 to 1.
static float cloud_thickness(float2 place, float up, float2 bend, constant Clouds &c, texture2d<float> pattern) {
    constexpr sampler repeated(coord::normalized, filter::linear, address::repeat);
    // The moon's light comes down slanted, so what stands `up` over the ground is lit as the
    // ground where that light would have landed: away from the moon.
    float2 p = (place - up * c.moon) * c.per_unit + bend;
    // The first lookup is large, to pass for whole clouds; the second changes their outline on the way.
    return 0.76 * pattern.sample(repeated, p * 0.44 + c.drift_a).g + 0.24 * pattern.sample(repeated, float2(p.x * 0.8 - p.y * 0.6, p.x * 0.6 + p.y * 0.8) * 0.8 + c.drift_b).g;
}
// How much cloud stands on that way, 0 to 1, its shadow's edge between the thicknesses `edge`: narrower
// on a body, about the same middle. The ground's edge is about as wide as a body, which then only
// changed its brightness as a whole, with no shadow to be seen on it.
constant float2 CLOUD_EDGE = float2(0.29, 0.55), CLOUD_EDGE_BODY = float2(0.36, 0.48), CLOUD_CORE = float2(0.41, 0.67);
constant float CLOUD_RIM = 0.5;
// How much of the moon's slant a body's height counts for. In full, a head was under the cloud of ground
// half a body's height aside: characters stayed dark on ground that had come out of a shadow, and
// lit in one. The eye goes by the ground at their feet.
constant float CLOUD_LEAN_BODY = 0.25;
static float cloud_cover(float2 place, float up, constant Clouds &c, texture2d<float> pattern, float2 edge) {
    float thick = cloud_thickness(place, up, cloud_bend(place, c, pattern), c, pattern);
    // Thin at its rim, where some light comes through, and darkest in its core.
    return smoothstep(edge.x, edge.y, thick) * mix(CLOUD_RIM, 1.0, smoothstep(CLOUD_CORE.x, CLOUD_CORE.y, thick));
}
// The sky's share of the light at a map point: x the ground's, y for who stands there (clouds.rs, `BODY`).
static float2 cloud_share(float2 map_point, constant Clouds &c, texture2d<float> sky) {
    constexpr sampler near_edge(coord::normalized, filter::linear, address::clamp_to_edge);
    return sky.sample(near_edge, map_point / (c.cell * float2(sky.get_width(), sky.get_height()))).rg;
}
// The depth to take the clouds at for a twin pixel of depth `d`: a character's own, the scenery's
// without its steps (`smooth_scenery`, unless that is of another surface across an edge; `level_depth`).
static float cloud_depth(float2 g, float d, bool character, constant Clouds &c, const device float4 *smooth) {
    if (character || d >= 1.0) return d;
    float z = smooth_scenery(g, smooth);
    return level_depth(g, abs(z - d) < 2.0 * c.step ? z : d, c);
}
// The light the clouds leave at a twin pixel, 0 to 1 (a factor on its gamma-encoded colour): its
// place in the location from its depth, there the cloud on the way to the moon, as much as the
// sky's share of the light. A character's share is that of the ground below it, not of what it
// stands before.
static float cloud_light(float2 pixel, float d, const device float *scenery, texture2d<float> fine, texture2d<float> low,
                         constant Plane &plane, constant ShadowParams &s, constant Clouds &c, constant Fit &f,
                         texture2d<float> sky, texture2d<float> pattern, const device float4 *smooth) {
    if (c.kind == 0.0 || d >= 1.0) return 1.0;
    float2 g = game_position(pixel, f);
    // By the upscaled depths: by the game's own, every step of a car's bonnet passed for a character's
    // edge and stood out as a line.
    bool character = before_scenery(g, d, scenery, fine, low, plane, s.fine_scenery != 0);
    float2 at, below, place; float up;
    location_place(g, cloud_depth(g, d, character, c, smooth), c.camera, c.centre, c.map_size, c.pull, c.kind, c.z0, c.height, c.focal, c.pitch_sin, c.pitch_cos, c.rise, at, below, place, up);
    float share = character ? cloud_share(below, c, sky).y : cloud_share(at, c, sky).x;
    float cloud = cloud_cover(place, character ? up * CLOUD_LEAN_BODY : up, c, pattern, character ? CLOUD_EDGE_BODY : CLOUD_EDGE);
    if (c.debug == 1.0) return share;
    if (c.debug == 2.0 || c.debug == 4.0) return 1.0 - 0.8 * cloud;
    if (c.debug == 3.0) return 0.0;
    return pow(1.0 - c.strength * cloud * share, 1.0 / 2.2);
}
// The light left at a pixel by the clouds and by the shadows together (factors on its gamma-encoded
// colour). On the ground both stop the same moonlight, so the one takes only what the other leaves
// of it, down to the darker of the two; but `SHADOW_KEPT` of their product, or who stands under a
// cloud would have no shadow at the feet and float. A body has the product: its shading is its shape.
#define SHADOW_KEPT 0.5
static float clouds_and_shadow(float cloud, float shadow, bool character, constant ShadowParams &s) {
    if (character) return cloud * shadow;
    float darkest = pow(1.0 - s.strength, 2.2), c = pow(cloud, 2.2);
    float both = c <= darkest ? c : darkest + (c - darkest) * saturate((pow(shadow, 2.2) - darkest) / (1.0 - darkest));
    return mix(pow(both, 1.0 / 2.2), cloud * shadow, SHADOW_KEPT);
}
// Where the point at height `up` on the way from the camera to game position `g` stands over the
// ground (`location_place`'s `place`, for a height instead of a depth).
static float2 ray_place(float2 g, float up, constant Clouds &c) {
    float2 at = c.camera + g + (g - c.centre) * c.pull;
    if (c.kind == 2.0) return float2(at.x, -(at.y + up * c.pitch_cos) / c.pitch_sin);
    float2 p = (at - 0.5 * c.map_size) / c.focal;
    float away = (c.height - up) / max(c.pitch_sin + p.y * c.pitch_cos, 1e-3);
    return float2(p.x * away, away * (c.pitch_cos - p.y * c.pitch_sin));
}
// The moonlight the air before a twin pixel sends to the eye, 0 to `rays`: the gaps between the
// clouds over the way from the camera down to the ground there, up to `RAY_TOP` over it, so the
// light stands over the lit ground between the clouds' shadows and leans toward the moon. That
// alone is as wide as a gap, so it is split into shafts (`ray_shafts`). They end at heights of
// their own, and the air shows them in the upper part of the screen only.
#define RAY_STEPS 16
#define RAY_TOP 0.8     // in widths of a picture at the ground
#define RAY_LOW 0.62    // the part of the screen's height, from the top, where the longest have faded out
// How bright the shafts are at a place across them (x) and along them (y), 0 to 1: bundles of thin
// ones, bright in the middle and soft to both sides. Each lookup goes aslant through the pattern
// (the share of x in its y), which would otherwise repeat every few shafts, as even as a fence.
// The clouds' drift is taken off to go their way at about their pace (whole multiples: it wraps at 1).
static float ray_shafts(float2 at, constant Clouds &c, texture2d<float> pattern) {
    constexpr sampler repeated(coord::normalized, filter::linear, address::repeat);
    float bundle = pattern.sample(repeated, float2(at.x * 1.3, at.x * 0.37 + at.y * 0.05) + float2(-3.0 * c.drift_a.x, 0.0)).r;
    float shaft = pattern.sample(repeated, float2(at.x * 4.7, at.x * 1.13 + at.y * 0.07) + float2(-10.0 * c.drift_a.x, c.drift_b.y)).r;
    float thin = pattern.sample(repeated, float2(at.x * 10.3, at.x * 2.71 + at.y * 0.10) + float2(-12.0 * c.drift_b.x, c.drift_a.y)).r;
    float bright = saturate((0.32 * bundle + 0.48 * shaft + 0.20 * thin - 0.41) / 0.36);
    return bright * bright * (1.5 - 0.5 * bright);
}
static float cloud_rays(float2 pixel, float d, constant Clouds &c, constant Fit &f, texture2d<float> pattern) {
    constexpr sampler repeated(coord::normalized, filter::linear, address::repeat);
    if (c.kind == 0.0 || c.rays == 0.0) return 0.0;
    float2 g = game_position(pixel, f);
    if (g.y >= RAY_LOW * 480.0) return 0.0;
    // Which cloud a point of the way lies under moves this much for each unit it lies higher: a
    // shaft runs along that on the screen, so the shafts are of the place across it (of the
    // ground behind, whatever stands before it).
    float2 run = normalize(float2(c.moon.x, c.moon.y + c.pitch_cos / c.pitch_sin));
    float2 ground = ray_place(g, 0.0, c) * c.per_unit;
    float2 along = float2(dot(ground, float2(-run.y, run.x)), dot(ground, run));
    float shafts = ray_shafts(along, c, pattern);
    float ends = RAY_LOW * mix(0.55, 1.0, pattern.sample(repeated, float2(along.x * 2.3, along.x * 0.71) + float2(-5.0 * c.drift_a.x, 0.0)).r);
    float high = 1.0 - smoothstep(0.0, ends, g.y / 480.0);
    if (shafts * high <= 0.0) return 0.0;
    // A battle's camera stands over the shafts' top.
    float top = RAY_TOP / c.per_unit;
    if (c.kind == 1.0) top = min(top, 0.8 * c.height);
    // The clouds' large shapes only (`cloud_thickness`'s first lookup, not bent), in many steps:
    // their torn edges and curls stood as blotches in the shafts.
    // The lower air counts most: it lies under the same gap as the lit ground a shaft comes down on.
    float sum = 0.0, weights = 0.0;
    for (int i = 0; i < RAY_STEPS; i++) {
        float k = (float(i) + 0.5) / float(RAY_STEPS), h = top * k, weight = 1.0 - k;
        float2 p = (ray_place(g, h, c) - h * c.moon) * c.per_unit;
        sum += weight * (1.0 - smoothstep(0.12, 0.56, pattern.sample(repeated, p * 0.44 + c.drift_a).g));
        weights += weight;
    }
    // What stands up into the shafts has less lit air before it: not in full, or its outline is
    // cut into them.
    float2 at, below, place; float up = 0.0;
    if (d < 1.0) location_place(g, d, c.camera, c.centre, c.map_size, c.pull, c.kind, c.z0, c.height, c.focal, c.pitch_sin, c.pitch_cos, c.rise, at, below, place, up);
    float lit = smoothstep(0.0, 0.36, sum / weights) * (1.0 - 0.25 * saturate(up / top));
    return (c.debug == 3.0 ? 1.0 : (c.debug == 4.0 ? 0.6 : c.rays)) * high * lit * shafts;
}
#define SHADOW_INPUTS depth2d<float> depth [[texture(0)]], depth2d<float> map [[texture(1)]], \
    const device float *scenery [[buffer(0)]], constant ShadowParams &s [[buffer(1)]], \
    constant float4 *feet [[buffer(2)]], constant Fit &f [[buffer(3)]], const device float4 *smooth [[buffer(4)]], \
    texture2d<float> facing [[texture(2)]], texture2d<ushort> owners [[texture(3)]], texture2d<float> min_map [[texture(4)]], \
    texture2d<float> fine [[texture(5)]], texture2d<float> low [[texture(6)]], constant Plane &plane [[buffer(6)]], \
    texture2d<float> sky [[texture(7)]], texture2d<float> pattern [[texture(8)]], constant Clouds &clouds [[buffer(7)]]

// `--shadow-debug`: drawn straight into the twin (its colours), the twin times the result.
fragment float4 fragment_shadow(Plain in [[stage_in]], SHADOW_INPUTS) {
    return shadow_light(in.position.xy, depth, map, scenery, fine, low, plane, s, feet, f, smooth, facing, owners, min_map, s.debug);
}

// The light alone, into a one-sample texture the twin's size (`Renderer::shadow_pass`), and with it
// the clouds' rays (`cloud_rays`): the twin itself is multiplied by the one and gets the other in
// its next pass (`fragment_apply_light`).
fragment float2 fragment_shadow_light(Plain in [[stage_in]], SHADOW_INPUTS) {
    float d = depth.read(uint2(in.position.xy));
    float under = cloud_light(in.position.xy, d, scenery, fine, low, plane, s, clouds, f, sky, pattern, smooth);
    float rays = cloud_rays(in.position.xy, d, clouds, f, pattern);
    if (s.only_clouds != 0) return float2(under, rays);
    bool body = before_scenery(game_position(in.position.xy, f), d, scenery, fine, low, plane, s.fine_scenery != 0);
    return float2(clouds_and_shadow(under, shadow_light(in.position.xy, depth, map, scenery, fine, low, plane, s, feet, f, smooth, facing, owners, min_map, 0).x, body, s), rays);
}

// `--shadow-light-scale N`: the light at every Nth twin pixel (texel i: twin pixel N i + N / 2),
// with that pixel's depth and rays and whether it is a character's (1), for `fragment_light_upscale`.
fragment float4 fragment_shadow_light_low(Plain in [[stage_in]], SHADOW_INPUTS, constant float &scale [[buffer(5)]]) {
    float2 pixel = floor(in.position.xy) * scale + floor(scale * 0.5);
    float d = depth.read(uint2(pixel));
    float under = cloud_light(pixel + 0.5, d, scenery, fine, low, plane, s, clouds, f, sky, pattern, smooth);
    float rays = cloud_rays(pixel + 0.5, d, clouds, f, pattern);
    float body = before_scenery(game_position(pixel + 0.5, f), d, scenery, fine, low, plane, s.fine_scenery != 0) ? 1.0 : 0.0;
    if (s.only_clouds != 0) return float4(under, d, rays, body);
    return float4(clouds_and_shadow(under, shadow_light(pixel + 0.5, depth, map, scenery, fine, low, plane, s, feet, f, smooth, facing, owners, min_map, 0).x, body > 0.5, s), d, rays, body);
}

// Light worked out for some of the pixels, scaled up to every one: the 2 x 2 nearest texels, bilinear, each only
// where it is of the same surface (`apart` below 1; else the nearest of them): a character's light doesn't bleed onto the ground beside it, nor the
// ground's onto it. Two parts of a character are told apart by a small gap in depth; the scenery's depth
// changes by up to 0.008 from pixel to pixel where a low camera looks along the ground, so there only a
// wide one is an edge (told apart by the small one, the ground took its light from the nearest texel
// alone, and the shadows on it were made of blocks). None on this surface, the nearest in depth.
constant float SAME_BODY = 0.0005, SAME_SCENERY = 0.014;
static float apart(float seen, bool seen_body, float d, bool body) {
    return seen_body == body ? abs(seen - d) / (body ? SAME_BODY : SAME_SCENERY) : 1e6 + abs(seen - d);
}
fragment float2 fragment_light_upscale(Plain in [[stage_in]], depth2d<float> depth [[texture(0)]], texture2d<float> light [[texture(1)]],
                                      const device float *scenery [[buffer(0)]], constant ShadowParams &s [[buffer(1)]], constant Fit &f [[buffer(3)]],
                                      texture2d<float> fine [[texture(5)]], texture2d<float> low [[texture(6)]], constant Plane &plane [[buffer(6)]],
                                      constant float &scale [[buffer(5)]]) {
    float d = depth.read(uint2(in.position.xy));
    bool body = before_scenery(game_position(in.position.xy, f), d, scenery, fine, low, plane, s.fine_scenery != 0);
    float2 t = (in.position.xy - floor(scale * 0.5) - 0.5) / scale;
    float2 i0 = floor(t), w = t - i0;
    int2 last = int2(light.get_width() - 1, light.get_height() - 1);
    float2 sum = 0.0, nearest = float2(1.0, 0.0);
    float weight = 0.0, nearest_gap = 1e9;
    for (int j = 0; j <= 1; j++)
        for (int i = 0; i <= 1; i++) {
            float4 v = light.read(uint2(clamp(int2(i0) + int2(i, j), int2(0), last)));
            float gap = apart(v.y, v.w > 0.5, d, body);
            float b = (i == 0 ? 1.0 - w.x : w.x) * (j == 0 ? 1.0 - w.y : w.y);
            if (gap < 1.0) { sum += b * v.xz; weight += b; }
            if (gap < nearest_gap) { nearest_gap = gap; nearest = v.xz; }
        }
    return weight > 0.0 ? sum / weight : nearest;
}

// The light of `fragment_shadow_light` at this pixel, for the twin to be multiplied by (the
// alpha), and its rays in the moon's colour, added to that.
fragment float4 fragment_apply_light(Plain in [[stage_in]], texture2d<float> light [[texture(0)]]) {
    float2 l = light.read(uint2(in.position.xy)).xy;
    return float4(RAY_COLOUR * l.y, l.x);
}

// The twins shrunk to 640x480 for guest memory: the average colour of the twin pixels each game
// pixel covers, the depth at its middle, and whether those depths differ (a "mixed" pixel: see
// `paint_depths`).
struct Shrunk { float4 color [[color(0)]]; float2 depth [[color(1)]]; };
fragment Shrunk fragment_shrink(Plain in [[stage_in]], texture2d<float> color [[texture(0)]],
                                depth2d<float> depth [[texture(1)]], constant Fit &f [[buffer(0)]]) {
    float2 game = floor(in.position.xy);
    float2 per = f.size / float2(GAME_W, 480.0);
    // The twin pixels whose centres lie in this game pixel, as the painting passes take them
    // (`game_pixel(game_position(...))`). From the left edge instead (floor(g x per)), at a scale
    // that isn't whole a column or row on some boundaries counted here for one game pixel but
    // was painted from the one before: a character's depth left there was marked "mixed" on a
    // pixel whose painting never reached it, and stayed until the whole twin was painted again
    // (a camera move): lit specks in the shadows (seen at 4.72 x).
    uint2 from = uint2(max(ceil(game * per - 0.5), 0.0));
    uint2 to = max(uint2(ceil((game + 1.0) * per - 0.5)), from + 1);
    to = min(to, uint2(f.size));
    float4 sum = 0.0;
    float low = 1.0, high = 0.0;
    for (uint y = from.y; y < to.y; y++)
        for (uint x = from.x; x < to.x; x++) {
            sum += color.read(uint2(x, y));
            float z = depth.read(uint2(x, y));
            low = min(low, z);
            high = max(high, z);
        }
    Shrunk o;
    o.color = sum / float((to.x - from.x) * (to.y - from.y));
    uint2 middle = min(uint2((game + 0.5) * per), uint2(f.size) - 1);
    o.depth = float2(depth.read(middle), high - low);
    return o;
}

// The original hardware look's picture as its 16-bit screen shows it (`encode_copy`).
fragment float4 fragment_sixteen_bit(Plain in [[stage_in]], texture2d<float> color [[texture(0)]]) {
    const float3 levels = float3(31.0, 63.0, 31.0);
    return float4(round(color.read(uint2(in.position.xy)).rgb * levels) / levels, 1.0);
}

// The twin's picture and depths as they were, into every sample of a multisampled pass opened over
// them (`Renderer::open_pass`).
struct Carried { float4 color [[color(0)]]; float depth [[depth(any)]]; };
fragment Carried fragment_carry(Plain in [[stage_in]], texture2d<float> color [[texture(0)]], depth2d<float> depth [[texture(1)]]) {
    uint2 p = uint2(in.position.xy);
    return {color.read(p), depth.read(p)};
}

// The original hardware look's 3D over its sharp 2D picture (renderer.rs, `Crisp`), `under`:
// `now`, the twin with the triangles drawn, enlarged with sharp bilinear (`p.z` the whole number
// each of its pixels is blown up by, `p.xy` the picture's size). Where they let the picture under
// them through (`now`'s alpha), it is the sharp one's detail that shows, not the twin's own
// (`before`): the ground under a shadow or the battle's squares stays as sharp as beside it.
fragment float4 fragment_lay_3d(Plain in [[stage_in]], float4 under [[color(0)]], texture2d<float> now [[texture(0)]],
                                texture2d<float> before [[texture(1)]], constant float4 &p [[buffer(1)]]) {
    constexpr sampler linear(filter::linear, address::clamp_to_edge);
    float2 size = float2(now.get_width(), now.get_height());
    float2 texel = in.position.xy * size / p.xy;
    float2 d = fract(texel) - 0.5;
    float range = 0.5 - 0.5 / p.z;
    float2 at = (floor(texel) + (d - clamp(d, -range, range)) * p.z + 0.5) / size;
    float4 n = now.sample(linear, at);
    return float4(saturate(n.rgb + n.a * (under.rgb - before.sample(linear, at).rgb)), 1.0);
}
fragment float4 fragment_whole(Plain in [[stage_in]]) { return float4(1.0); }

// The same without the depths: a Lock that only needs the colours (the Z-buffer's depths are
// read back, or painted afresh, at the Z-buffer's own Lock).
fragment float4 fragment_shrink_color(Plain in [[stage_in]], texture2d<float> color [[texture(0)]],
                                      constant Fit &f [[buffer(0)]]) {
    float2 game = floor(in.position.xy);
    float2 per = f.size / float2(GAME_W, 480.0);
    uint2 from = uint2(max(ceil(game * per - 0.5), 0.0));
    uint2 to = max(uint2(ceil((game + 1.0) * per - 0.5)), from + 1);
    to = min(to, uint2(f.size));
    float4 sum = 0.0;
    for (uint y = from.y; y < to.y; y++)
        for (uint x = from.x; x < to.x; x++)
            sum += color.read(uint2(x, y));
    return sum / float((to.x - from.x) * (to.y - from.y));
}

