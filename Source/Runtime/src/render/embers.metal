
// --- The embers of explosions (render/embers.rs, renderer/embers.rs; Runtime/Fire.md, "Embers") ---
// A corner of a square (render/embers.rs, `Corner`).
struct Ember { packed_float2 at; float depth; float along; packed_float2 off; float hot; packed_float3 colour; };

struct EmberPoint {
    float4 position [[position]];
    float2 off;
    float along [[flat]];
    float hot [[flat]];
    float3 colour [[flat]];
};

vertex EmberPoint vertex_ember(uint id [[vertex_id]], const device Ember *corners [[buffer(0)]], constant Fit &f [[buffer(1)]]) {
    Ember e = corners[id];
    EmberPoint o;
    float2 twin = (float2(e.at) + f.shift) / float2(GAME_W, 480.0);
    o.position = float4(twin * float2(2.0, -2.0) + float2(-1.0, 1.0), clamp(e.depth, 0.0, 1.0), 1.0);
    o.off = float2(e.off);
    o.along = e.along;
    o.hot = e.hot;
    o.colour = float3(e.colour);
    return o;
}

fragment float4 fragment_ember(EmberPoint in [[stage_in]]) {
    // A round foot, and a tip that narrows.
    float2 p = in.off;
    if (p.y > 0.0) {
        p.y /= in.along;
        p.x /= 1.0 - 0.6 * smoothstep(0.0, 2.0, p.y) * saturate(in.along - 1.0);
    }
    float r = dot(p, p);
    // To nothing at the square's sides (`OUT`).
    float light = exp(-1.6 * r) * saturate(4.0 - r);
    float core = exp(-5.0 * r) * in.hot;
    return float4(in.colour * light + float3(0.5, 0.45, 0.25) * core * in.colour.r, 0.0);
}
