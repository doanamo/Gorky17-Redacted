#include <metal_stdlib>
using namespace metal;

struct Corner { float4 position [[position]]; float2 uv; };

// One triangle that covers the whole viewport (the picture's rectangle): corners (0,0), (2,0), (0,2) in texture terms.
vertex Corner vertex_main(uint id [[vertex_id]]) {
    float2 uv = float2((id << 1) & 2, id & 2);
    Corner c;
    c.position = float4(uv * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    c.uv = uv;
    return c;
}

// What the fragment shaders are told: the whole number each game pixel is blown up by, and the
// share of the texture's width this frame uses (widescreen: its first columns).
struct Params { float prescale; float used; };

// Sharp bilinear: inside each game pixel the colour is flat; only a band at its edges, as wide
// as one screen pixel of the whole-number scale `prescale`, blends with the neighbour.
fragment float4 fragment_main(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]],
                              constant Params &p [[buffer(0)]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float2 full = float2(picture.get_width(), picture.get_height());
    float2 size = float2(full.x * p.used, full.y);
    float2 texel = c.uv * size;
    float2 d = fract(texel) - 0.5;
    float range = 0.5 - 0.5 / p.prescale;
    float2 f = (d - clamp(d, -range, range)) * p.prescale + 0.5;
    // Never past the frame's last column (the texture goes on to the right).
    float2 at = min(floor(texel) + f, size - 0.5);
    return picture.sample(smooth, at / full);
}

// The panel layer (display.rs, `Layer`): the panel's own picture (p.width x 480) scaled by the
// frame's width / p.width (p.used: p.width / the frame's width), bottom edges together, over
// the frame's rectangle. Sharp bilinear as above (p.prescale: the whole number each panel pixel
// is blown up by), from the drawn pixels only; where the nearest panel pixel is undrawn, the
// frame shows through.
struct LayerParams { float prescale; float used; float width; };

// The fps overlay (fps_overlay.rs): its picture, p.size pixels of the texture, each a block
// of screen pixels (the viewport is a whole multiple of it), blended over the frame.
struct OverlayParams { float2 size; };
fragment float4 fragment_overlay(Corner c [[stage_in]], texture2d<float> text [[texture(0)]],
                                 constant OverlayParams &p [[buffer(0)]]) {
    return text.read(uint2(min(c.uv * p.size, p.size - 1.0)));
}
// The switch between the port's look and the original's (render/original_look.rs): the
// original's picture (the texture's first p.used, a multiple of 640 x 480) over the frame's rectangle at p.alpha, in its middle p.share of
// the width (640 / the frame's width), black beside it; sharp bilinear as fragment_main.
struct FadeParams { float alpha; float share; float prescale; float used; };
fragment float4 fragment_fade(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]],
                              constant FadeParams &p [[buffer(0)]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float u = (c.uv.x - (1.0 - p.share) * 0.5) / p.share;
    if (u < 0.0 || u >= 1.0) return float4(0.0, 0.0, 0.0, p.alpha);
    float2 full = float2(picture.get_width(), picture.get_height());
    float2 size = float2(full.x * p.used, full.y);
    float2 texel = float2(u, c.uv.y) * size;
    float2 d = fract(texel) - 0.5;
    float range = 0.5 - 0.5 / p.prescale;
    float2 f = (d - clamp(d, -range, range)) * p.prescale + 0.5;
    float2 at = min(floor(texel) + f, size - 0.5);
    return float4(picture.sample(smooth, at / full).rgb, p.alpha);
}
// The whole frame darkened (display.rs, `set_dark`).
fragment float4 fragment_dark(Corner c [[stage_in]], constant float &dark [[buffer(0)]]) {
    return float4(0.0, 0.0, 0.0, dark);
}
fragment float4 fragment_layer(Corner c [[stage_in]], texture2d<float> panel [[texture(0)]],
                               constant LayerParams &p [[buffer(0)]]) {
    float last = p.width - 1.0;
    float2 texel = float2(c.uv.x * p.width, 480.0 - (1.0 - c.uv.y) * 480.0 * p.used);
    if (texel.y < 0.0) discard_fragment();
    uint2 n = uint2(min(texel, float2(last, 479.0)));
    if (panel.read(n).a == 0.0) discard_fragment();
    float2 d = fract(texel) - 0.5;
    float range = 0.5 - 0.5 / p.prescale;
    float2 t = floor(texel) + (d - clamp(d, -range, range)) * p.prescale;
    int2 i = int2(floor(t));
    float2 w = t - floor(t);
    float4 sum = 0.0;
    for (int y = 0; y < 2; y++) {
        for (int x = 0; x < 2; x++) {
            uint2 at = uint2(clamp(i + int2(x, y), int2(0), int2(int(last), 479)));
            float4 v = panel.read(at);
            float k = (x == 0 ? 1.0 - w.x : w.x) * (y == 0 ? 1.0 - w.y : w.y) * v.a;
            sum += float4(v.rgb * k, k);
        }
    }
    return float4(sum.rgb / max(sum.a, 1e-4), 1.0);
}

// A video picture (display.rs, `VideoPicture`): MetalFX's upscale, already the rectangle's size
// (shown 1:1), or without MetalFX the 640 x 180 picture itself, bilinear.
// Film grain over the upscaled video (`--video-grain`, p.grain levels, 0 = none): the denoise
// leaves dark areas flat ("painted"); fine grain at screen resolution, added after MetalFX so
// nothing sharpens it into zigzags, gives the eye texture back. Blue noise (as even as a
// Poisson-disc pattern, no clumps): white noise per cell of p.cell screen pixels minus the mean
// of its four neighbours'. A new pattern for each new video picture (p.seed); full strength in
// the dark, none in the bright.
struct VideoParams { float grain; float seed; float cell; float pad; };
static float grain_hash(uint2 q, uint seed) {
    uint v = q.x * 1973u + q.y * 9277u + seed * 26699u;
    v = v * 747796405u + 2891336453u;
    v = ((v >> ((v >> 28u) + 4u)) ^ v) * 277803737u;
    return float((v >> 22u) ^ v) / 4294967295.0;
}
fragment float4 fragment_video(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]],
                               constant VideoParams &p [[buffer(0)]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float3 rgb = picture.sample(smooth, c.uv).rgb;
    if (p.grain > 0.0) {
        uint2 q = uint2(c.position.xy / p.cell);
        uint seed = uint(p.seed);
        float n = grain_hash(q, seed) - 0.25 * (grain_hash(q + uint2(1, 0), seed) + grain_hash(q - uint2(1, 0), seed)
                                               + grain_hash(q + uint2(0, 1), seed) + grain_hash(q - uint2(0, 1), seed));
        float l = dot(rgb, float3(0.299, 0.587, 0.114));
        rgb += n * 2.0 * p.grain / 255.0 * (1.0 - smoothstep(0.2, 0.7, l));
    }
    return float4(rgb, 1.0);
}

// The frame around a video picture, over the whole target: the frame at the video's scale
// (p.scale screen pixels per game pixel), placed so the video's first column and row (p.left,
// p.top) fall on the video's rectangle's corner (p.origin). The video's own rows (p.rows x p.cols
// from there) are left to the video; so are black pixels (the screen's own black shows). Rows
// below the video that don't fit on the screen are lifted by p.lift screen pixels, over the
// video's bottom (the opening's caption on a 16:9 screen). Sharp bilinear as in fragment_main.
struct VideoFrameParams { float2 origin; float scale; float left; float top; float cols; float rows;
                          float used; float lift; float bottom; float prescale; float pad; };
fragment float4 fragment_video_frame(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]],
                                     constant VideoFrameParams &p [[buffer(0)]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float2 s = c.position.xy;
    bool lifted = p.lift > 0.0 && s.y >= p.bottom - p.lift;
    if (lifted) s.y += p.lift;
    float2 texel = (s - p.origin) / p.scale + float2(p.left, p.top);
    bool video = texel.x >= p.left && texel.x < p.left + p.cols && texel.y >= p.top && texel.y < p.top + p.rows;
    if (video) discard_fragment();
    float2 full = float2(picture.get_width(), picture.get_height());
    float2 size = float2(full.x * p.used, full.y);
    if (texel.x < 0.0 || texel.y < 0.0 || texel.x >= size.x || texel.y >= size.y) discard_fragment();
    float2 d = fract(texel) - 0.5;
    float range = 0.5 - 0.5 / p.prescale;
    float2 f = (d - clamp(d, -range, range)) * p.prescale + 0.5;
    float2 at = min(floor(texel) + f, size - 0.5);
    float4 v = picture.sample(smooth, at / full);
    if (max(v.r, max(v.g, v.b)) < 0.02) discard_fragment();
    return float4(v.rgb, 1.0);
}

// The Direct3D path's finished picture: already the rectangle's size (shown 1:1), bilinear only
// for a frame or two after the window changes size.
fragment float4 fragment_smooth(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]],
                                constant Params &p [[buffer(0)]]) {
    constexpr sampler smooth(filter::linear, address::clamp_to_edge);
    float last = p.used - 0.5 / picture.get_width();
    return float4(picture.sample(smooth, float2(min(c.uv.x * p.used, last), c.uv.y)).rgb, 1.0);
}

// The Direct3D path's picture when it is smaller than the rectangle (render/scale.rs): bicubic
// (Mitchell-Netravali with B = 0 and C = p.c: 0.5 is Catmull-Rom, more is sharper) in nine
// bilinear fetches, every tap kept inside the frame's first columns (p.used).
struct UpscaleParams { float used; float c; };
float2 cubic_near(float2 d, float c) { return ((2.0 - c) * d - (3.0 - c)) * d * d + 1.0; }
float2 cubic_far(float2 d, float c) { return c * (((5.0 - d) * d - 8.0) * d + 4.0); }
fragment float4 fragment_upscale(Corner c [[stage_in]], texture2d<float> picture [[texture(0)]],
                                 constant UpscaleParams &p [[buffer(0)]]) {
    constexpr sampler linear_edge(filter::linear, address::clamp_to_edge);
    float2 full = float2(picture.get_width(), picture.get_height());
    float2 size = float2(full.x * p.used, full.y);
    float2 pos = c.uv * size;
    float2 base = floor(pos - 0.5) + 0.5;
    float2 f = pos - base;
    float2 w0 = cubic_far(1.0 + f, p.c);
    float2 w1 = cubic_near(f, p.c);
    float2 w2 = cubic_near(1.0 - f, p.c);
    float2 w3 = cubic_far(2.0 - f, p.c);
    float2 w12 = w1 + w2;
    float2 lo = float2(0.5);
    float2 hi = size - 0.5;
    float2 a = clamp(base - 1.0, lo, hi);
    float2 b = clamp(base + w2 / w12, lo, hi);
    float2 d = clamp(base + 2.0, lo, hi);
    float2 inv = 1.0 / full;
    float3 rgb = picture.sample(linear_edge, float2(a.x, a.y) * inv).rgb * (w0.x * w0.y)
               + picture.sample(linear_edge, float2(b.x, a.y) * inv).rgb * (w12.x * w0.y)
               + picture.sample(linear_edge, float2(d.x, a.y) * inv).rgb * (w3.x * w0.y)
               + picture.sample(linear_edge, float2(a.x, b.y) * inv).rgb * (w0.x * w12.y)
               + picture.sample(linear_edge, float2(b.x, b.y) * inv).rgb * (w12.x * w12.y)
               + picture.sample(linear_edge, float2(d.x, b.y) * inv).rgb * (w3.x * w12.y)
               + picture.sample(linear_edge, float2(a.x, d.y) * inv).rgb * (w0.x * w3.y)
               + picture.sample(linear_edge, float2(b.x, d.y) * inv).rgb * (w12.x * w3.y)
               + picture.sample(linear_edge, float2(d.x, d.y) * inv).rgb * (w3.x * w3.y);
    return float4(clamp(rgb, 0.0, 1.0), 1.0);
}

// The pixel fonts' letters drawn again (render/fonts.rs): quads in window pixels over the frame,
// their colour and coverage from the atlas (read at whole texels: the quads lie on whole pixels;
// a replacement's letters white there) times the letter's colour, blended over the picture.
struct TextVertex { float2 position; float2 texel; float4 colour; };
struct TextCorner { float4 position [[position]]; float2 texel; float4 colour; };
vertex TextCorner vertex_text(uint id [[vertex_id]], const device TextVertex *v [[buffer(0)]],
                              constant float2 &size [[buffer(1)]]) {
    TextCorner c;
    c.position = float4(v[id].position / size * float2(2.0, -2.0) + float2(-1.0, 1.0), 0.0, 1.0);
    c.texel = v[id].texel;
    c.colour = v[id].colour;
    return c;
}
fragment float4 fragment_text(TextCorner c [[stage_in]], texture2d<float> atlas [[texture(0)]]) {
    float4 t = atlas.read(uint2(c.texel));
    return float4(t.rgb * c.colour.rgb, t.a * c.colour.a);
}

// The sprites drawn again (render/pictures.rs): the same quads on whole pixels, their texels
// the share of the picture's textures, its colours and its shape (into alpha) upscaled to the
// pixels drawn (bilinear only where MetalFX made none: at pixel centres it reads texels as they are),
// times the picture's tint (the vertices' colour). The model's colours are mixed in by their weight.
// p.cut: the part of the textures the picture is (corner, size; pictures.rs, `Cut`); beyond their sides there is nothing. p.fade: over which share of its width and of its
// height it fades out to its sides (0: not). p.grey: drawn as its luminance times the first plus the second (0, 0: in its colours).
struct PictureParams { float4 cut; float2 fade; float2 grey; float finer_weight; float pad; };
fragment float4 fragment_picture(TextCorner c [[stage_in]], texture2d<float> colour [[texture(0)]],
                                 texture2d<float> shape [[texture(1)]], texture2d<float> finer [[texture(2)]],
                                 constant PictureParams &p [[buffer(0)]]) {
    constexpr sampler s(filter::linear, address::clamp_to_edge);
    // Larger than drawn: from its smaller levels.
    constexpr sampler levels(filter::linear, mip_filter::linear, address::clamp_to_edge);
    float3 rgb = colour.sample(s, c.texel).rgb, fine = finer.sample(levels, c.texel).rgb;
    rgb = mix(rgb, fine, p.finer_weight);
    if (any(p.grey != 0.0)) rgb = saturate(dot(rgb, float3(0.299, 0.587, 0.114)) * p.grey.x + p.grey.y);
    float alpha = all(c.texel >= 0.0 && c.texel <= 1.0) ? saturate(shape.sample(s, c.texel).r) : 0.0;
    if (p.fade.x > 0.0) {
        float2 at = (c.texel - p.cut.xy) / p.cut.zw;
        float2 sides = min(at, 1.0 - at) / p.fade;
        alpha *= smoothstep(0.0, 1.0, min(sides.x, sides.y));
    }
    return float4(rgb * c.colour.rgb, alpha * c.colour.a);
}
