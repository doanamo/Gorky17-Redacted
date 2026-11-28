#include <metal_stdlib>
using namespace metal;
constant int PATCH = 2;
constant int REACH = 6;
constant int PAD = PATCH + REACH;
constant int TILE = 16;
constant int SPAN = TILE + 2 * PAD;
struct NlmeansParams { uint width; uint height; float h2; float s2; };
static float3 channels(uint v) { return float3(float((v >> 16) & 0xff), float((v >> 8) & 0xff), float(v & 0xff)); }
kernel void nlmeans(device const uint *in [[buffer(0)]], device uint *out [[buffer(1)]],
                    constant NlmeansParams &p [[buffer(2)]],
                    uint2 group [[threadgroup_position_in_grid]], uint2 local [[thread_position_in_threadgroup]]) {
    threadgroup float3 tile[SPAN][SPAN];
    int w = int(p.width), h = int(p.height);
    int2 origin = int2(group) * TILE - PAD;
    for (int i = int(local.y) * TILE + int(local.x); i < SPAN * SPAN; i += TILE * TILE) {
        int x = clamp(origin.x + i % SPAN, 0, w - 1), y = clamp(origin.y + i / SPAN, 0, h - 1);
        tile[i / SPAN][i % SPAN] = channels(in[y * w + x]);
    }
    threadgroup_barrier(mem_flags::mem_threadgroup);
    int2 g = int2(group) * TILE + int2(local);
    if (g.x >= w || g.y >= h) return;
    int cx = int(local.x) + PAD, cy = int(local.y) + PAD;
    int cols[2 * PATCH + 1];
    for (int k = 0; k <= 2 * PATCH; k++) cols[k] = clamp(g.x + k - PATCH, 0, w - 1) - origin.x;
    float3 sum = 0.0;
    float total = 0.0, best = 0.0;
    const float norm = 1.0 / (3.0 * float((2 * PATCH + 1) * (2 * PATCH + 1)));
    for (int dy = -REACH; dy <= REACH; dy++) {
        for (int dx = -REACH; dx <= REACH; dx++) {
            if (dx == 0 && dy == 0) continue;
            float d = 0.0;
            for (int py = -PATCH; py <= PATCH; py++) {
                for (int k = 0; k <= 2 * PATCH; k++) {
                    float3 e = tile[cy + py][cols[k]] - tile[cy + py + dy][cols[k] + dx];
                    d += dot(e, e);
                }
            }
            float wt = exp(-max(d * norm - p.s2, 0.0) / p.h2);
            if (wt > 1e-4) {
                sum += wt * tile[cy + dy][cx + dx];
                total += wt;
                best = max(best, wt);
            }
        }
    }
    float own = max(best, 1e-3);
    float3 v = clamp(round((sum + own * tile[cy][cx]) / (total + own)), 0.0, 255.0);
    out[g.y * w + g.x] = 0xff000000u | uint(v.x) << 16 | uint(v.y) << 8 | uint(v.z);
}
