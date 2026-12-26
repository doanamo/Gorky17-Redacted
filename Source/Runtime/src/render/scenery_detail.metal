#include <metal_stdlib>
using namespace metal;

// Fine detail over the upscaled scenery (scenery_detail.rs).

static float luma(float3 c) { return dot(c, float3(0.299, 0.587, 0.114)); }

// How much texture the painting has round each of its pixels: the mean of the square roots of its
// luma's distances from their 3 x 3 means, squared, so many small differences (gravel, brick)
// count and a lone edge hardly does; less `floor`, what compression and 16 bits leave in flat areas.
kernel void scenery_texture(texture2d<float> low [[texture(0)]], texture2d<float, access::write> out [[texture(1)]],
                            uint2 q [[thread_position_in_grid]]) {
    constexpr int R = 2;
    constexpr float FLOOR = 1.2 / 255.0;
    int2 last = int2(low.get_width() - 1, low.get_height() - 1);
    float y[2 * R + 3][2 * R + 3];
    for (int j = 0; j < 2 * R + 3; j++)
        for (int i = 0; i < 2 * R + 3; i++)
            y[j][i] = luma(low.read(uint2(clamp(int2(q) + int2(i, j) - (R + 1), int2(0), last))).rgb);
    float sum = 0.0, total = 0.0;
    for (int j = 1; j < 2 * R + 2; j++) {
        for (int i = 1; i < 2 * R + 2; i++) {
            float mean = 0.0;
            for (int b = -1; b <= 1; b++)
                for (int a = -1; a <= 1; a++) mean += y[j + b][i + a] / 9.0;
            float2 away = float2(i, j) - (R + 1);
            float w = exp(-dot(away, away) / 5.0);
            sum += w * sqrt(abs(y[j][i] - mean));
            total += w;
        }
    }
    float root = sum / total;
    out.write(float4(max(root * root - FLOOR, 0.0)), q);
}

// A random gradient for the lattice point `p` of layer `layer`.
static float2 gradient(int2 p, uint layer) {
    uint h = uint(p.x) * 0x8da6b343u ^ uint(p.y) * 0xd8163841u ^ layer * 0xcb1ab31fu;
    h ^= h >> 15; h *= 0x2c1b3c6du; h ^= h >> 12; h *= 0x297a2d39u; h ^= h >> 15;
    float a = float(h & 0xffffu) * (2.0 * M_PI_F / 65536.0);
    return float2(cos(a), sin(a));
}

// Gradient noise about 0, its values mostly within -1 to 1.
static float noise(float2 p, uint layer) {
    int2 i = int2(floor(p));
    float2 f = p - floor(p);
    float2 u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    float4 d = float4(dot(gradient(i, layer), f), dot(gradient(i + int2(1, 0), layer), f - float2(1, 0)),
                      dot(gradient(i + int2(0, 1), layer), f - float2(0, 1)), dot(gradient(i + int2(1, 1), layer), f - float2(1, 1)));
    return 1.8 * mix(mix(d.x, d.y, u.x), mix(d.z, d.w, u.x), u.y);
}

// How much of the detail the map pixel at `p` takes: the texture there, but no more than on the
// quietest sides of it, so an edge between two smooth areas, which is rough only along itself,
// takes none, nor does a thin smooth shape (a window's frame), whose surroundings are quiet farther out.
static float amount_at(texture2d<float> rough, float2 p) {
    constexpr sampler linear(filter::linear, address::clamp_to_edge);
    float2 size = float2(rough.get_width(), rough.get_height());
    float3 least = float3(1.0);
    for (int k = 0; k < 16; k++) {
        float a = float(k) * M_PI_F / 4.0;
        float v = rough.sample(linear, (p + (k < 8 ? 4.0 : 8.0) * float2(cos(a), sin(a))) / size).r;
        if (v < least.x) least = float3(v, least.xy);
        else if (v < least.y) least = float3(least.x, v, least.y);
        else least.z = min(least.z, v);
    }
    return min(rough.sample(linear, p / size).r, (least.x + least.y + least.z) / 3.0);
}

struct Detail { float2 at; float scale; float strength; };
kernel void scenery_detail(texture2d<float> fine [[texture(0)]], texture2d<float> rough [[texture(1)]],
                           texture2d<float, access::write> out [[texture(2)]], constant Detail &d [[buffer(0)]],
                           uint2 q [[thread_position_in_grid]]) {
    float4 c = fine.read(q);
    float2 local = (float2(q) + 0.5) / d.scale;
    float2 at = d.at + local;
    // Levelling off where the painting is busy: more would bury its own pattern (ribbed plates).
    float amount = amount_at(rough, local);
    amount /= 1.0 + amount / 0.03;
    float y = luma(c.rgb);
    // Two layers, their lattices turned so no rows show: just under a game pixel, and the finest
    // the upscale can hold and still be sampled between its pixels without shimmer.
    float fine_step = max(3.0 / d.scale, 0.7);
    float2 a = float2x2(float2(0.8, 0.6), float2(-0.6, 0.8)) * at / 1.5;
    float2 b = float2x2(float2(0.9285, -0.3714), float2(0.3714, 0.9285)) * at / fine_step;
    float n = 0.6 * noise(a, 1u) + 0.8 * noise(b, 2u);
    float change = clamp(n * amount * d.strength * 6.0, -0.16, 0.16) * smoothstep(0.03, 0.2, y);
    out.write(float4(saturate(c.rgb * (1.0 + clamp(change / max(y, 0.05), -0.4, 0.4))), c.a), q);
}
