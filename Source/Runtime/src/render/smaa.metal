// The edges of the 3D models smoothed on the finished picture (renderer/smaa.rs), after SMAA
// (enhanced subpixel morphological antialiasing): where the picture's edges run and where they step
// tells the straight line they stand for, and so how much of each pixel lies on its other side.

// Whether a model is seen at `p`: drawn there (`outlines`) and not behind scenery.
static bool model_at(texture2d<uint> outlines, depth2d<float> depth, uint2 p) {
    uint v = outlines.read(p).r;
    if (v == 0) return false;
    return float(v & 0xffffff) / 16777215.0 <= depth.read(p) + 2.0 / 65535.0;
}

static float edge_contrast(float3 a, float3 b) { float3 d = abs(a - b); return max(max(d.r, d.g), d.b); }

// Each pixel's edges, to its left (r) and above it (g), where a model is on either side.
fragment float2 fragment_edges(Plain in [[stage_in]], texture2d<float> color [[texture(0)]], texture2d<uint> outlines [[texture(1)]],
                               depth2d<float> depth [[texture(2)]]) {
    uint2 p = uint2(in.position.xy);
    if (any(p < 2)) discard_fragment();     // (the reads two pixels to the left and above)
    uint2 left = p - uint2(1, 0), up = p - uint2(0, 1);
    if ((outlines.read(p).r | outlines.read(left).r | outlines.read(up).r) == 0) discard_fragment();
    float3 c = color.read(p).rgb;
    float2 d = float2(edge_contrast(c, color.read(left).rgb), edge_contrast(c, color.read(up).rgb));
    bool2 e = d > 0.06;
    if (!any(e)) discard_fragment();
    // Not beside a much stronger one (what the eye sees there).
    float3 cl = color.read(left).rgb, cu = color.read(up).rgb;
    float most = max(d.x, d.y);
    most = max(most, max(edge_contrast(c, color.read(p + uint2(1, 0)).rgb), edge_contrast(c, color.read(p + uint2(0, 1)).rgb)));
    most = max(most, max(edge_contrast(cl, color.read(p - uint2(2, 0)).rgb), edge_contrast(cu, color.read(p - uint2(0, 2)).rgb)));
    e = e && d * 2.0 >= most;
    bool here = model_at(outlines, depth, p);
    e.x = e.x && (here || model_at(outlines, depth, left));
    e.y = e.y && (here || model_at(outlines, depth, up));
    if (!any(e)) discard_fragment();
    return float2(e);
}

// How far along an edge its ends are looked for, twin pixels.
constant int EDGE_SEARCH = 24;

// The edge on `p`'s side toward `p - across` (channel `own` of `edges`): how much of `p` is the
// other side's (x) and of the other side's pixel is `p`'s (y), the edge taken as a straight line
// between the places it steps at.
static float2 edge_shares(texture2d<float> edges, int2 p, int2 along, int2 across, int own) {
    float d[2] = {0.0, 0.0}, h[2] = {0.0, 0.0};
    for (int side = 0; side < 2; side++) {
        int2 q = p, way = side == 0 ? -along : along;
        for (int i = 0; i < EDGE_SEARCH; i++) {
            int2 at = side == 0 ? q : q + along;
            float mine = edges.read(uint2(at))[1 - own], other = edges.read(uint2(at - across))[1 - own];
            d[side] = float(i);
            if (mine + other > 0.0) { h[side] = 0.5 * (other - mine); break; }
            if (edges.read(uint2(q + way))[own] == 0.0) break;
            q += way;
        }
    }
    float l = d[0] + d[1] + 1.0, middle = 0.5 * l;
    float to = min(d[0] + 1.0, middle), from = max(d[0], middle);
    float first = max(to - d[0], 0.0), second = max(d[0] + 1.0 - from, 0.0);
    float a = first * h[0] * (1.0 - (d[0] + to) / l), b = second * h[1] * ((from + d[0] + 1.0) / l - 1.0);
    return float2(max(-a, 0.0) + max(-b, 0.0), max(a, 0.0) + max(b, 0.0));
}

// Those shares for a pixel's upper edge (rg) and its left one (ba).
fragment float4 fragment_edge_shares(Plain in [[stage_in]], texture2d<float> edges [[texture(0)]]) {
    int2 p = int2(in.position.xy);
    float2 e = edges.read(uint2(p)).rg;
    if (all(e == 0.0)) discard_fragment();
    float4 o = 0.0;
    if (e.g > 0.0) o.rg = edge_shares(edges, p, int2(1, 0), int2(0, 1), 1);
    if (e.r > 0.0) o.ba = edge_shares(edges, p, int2(0, 1), int2(1, 0), 0);
    return o;
}

// The picture with each pixel mixed with its neighbours by the shares of the edges between them.
fragment float4 fragment_edges_smoothed(Plain in [[stage_in]], texture2d<float> color [[texture(0)]], texture2d<float> shares [[texture(1)]]) {
    uint2 p = uint2(in.position.xy);
    float4 c = color.read(p);
    float2 own = shares.read(p).rb;
    float down = shares.read(p + uint2(0, 1)).g, right = shares.read(p + uint2(1, 0)).a;
    float2 v = float2(own.x, down), h = float2(own.y, right);
    if (all(v == 0.0) && all(h == 0.0)) return c;
    bool across = max(h.x, h.y) > max(v.x, v.y);
    float2 w = across ? h : v;
    uint2 step = across ? uint2(1, 0) : uint2(0, 1);
    float3 a = color.read(p - step).rgb, b = color.read(p + step).rgb;
    c.rgb = c.rgb * (1.0 - w.x - w.y) + a * w.x + b * w.y;
    return c;
}
