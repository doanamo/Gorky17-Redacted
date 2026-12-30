
// --- The smooth models (render/models/loop_subdivision/gpu.rs; Runtime/Models.md, "Smoothed on the GPU") ---
// Every face is drawn as one instance of the same few points: a point is a weighted sum of the
// part's control points, its colour one of its face's three smooth groups' by its shares.
// `xy`: slope and offset of x, then of y, `zw` of the depth and of 1/w, as the game projected the part;
// `shift`: the camera's, w 1 with a perspective one; `move`: added on the screen (game pixels);
// `points`: how many a face has; `normals` 1 where the control points have normals.
struct SmoothPlace { float4 xy; float4 zw; float4 shift; float2 move; uint points; uint normals; };
struct SmoothTerm { float weight; uint from; };
struct SmoothPoint { packed_float3 texture; uint point; };

// A final point as `Vertex` has it: on the screen in game pixels, its depth and 1/w.
static float4 smooth_place(uint point, constant SmoothPlace &s, const device float4 *control, const device uint *start, const device SmoothTerm *terms) {
    float3 c = 0.0;
    for (uint i = start[point]; i < start[point + 1]; i++) c += terms[i].weight * control[terms[i].from].xyz;
    c += s.shift.xyz;
    float near = s.shift.w != 0.0 ? 1.0 / c.z : 1.0;
    float depth = s.zw.x * c.z + s.zw.y;
    return float4(s.xy.x * (c.x * near) + s.xy.y + s.move.x, s.xy.z * (c.y * near) + s.xy.w + s.move.y, depth, s.zw.z / depth + s.zw.w);
}

// A final point's normal: its control points' by its own sums, as smooth as the surface; toward a sharp edge its
// face's own (`own`, by how much those count).
static float3 smooth_normal(uint point, float4 own, const device float4 *control, const device uint *start, const device SmoothTerm *terms) {
    float3 n = 0.0;
    for (uint i = start[point]; i < start[point + 1]; i++) {
        uint bits = as_type<uint>(control[terms[i].from].w);
        if (bits == 0) return 0.0;
        n += terms[i].weight * (float3(bits & 1023, bits >> 10 & 1023, bits >> 20 & 1023) - 512.0) / 511.0;
    }
    return mix(normalize(n), own.xyz, own.w);
}

vertex Out vertex_3d_smooth(uint id [[vertex_id]], uint instance [[instance_id]], constant SmoothPlace &s [[buffer(0)]], constant float &point_size [[buffer(1)]],
                            const device float4 *control [[buffer(2)]], const device uint *start [[buffer(3)]], const device SmoothTerm *terms [[buffer(4)]],
                            const device SmoothPoint *points [[buffer(5)]], const device ushort *faces [[buffer(6)]], const device ushort4 *groups [[buffer(7)]],
                            const device uint4 *shares [[buffer(8)]], const device uint4 *colours [[buffer(9)]], const device packed_float2 *uv [[buffer(10)]],
                            const device float4 *normals [[buffer(13)]]) {
    uint face = faces[instance];
    SmoothPoint p = points[face * s.points + id];
    // Two colours of four channels, two in each number (`wide`, `narrow`).
    ushort4 group = groups[face];
    uint4 share = shares[id];
    uint4 c = colours[group.x] * share.x + colours[group.y] * share.y + colours[group.z] * share.z + 0x00800080u;
    InVertex v;
    v.p = smooth_place(p.point, s, control, start, terms);
    v.diffuse = (c.x >> 8 & 0x00ff00ffu) | (c.z & 0xff00ff00u);
    v.specular = (c.y >> 8 & 0x00ff00ffu) | (c.w & 0xff00ff00u);
    v.uv = float2(uv[3 * face]) * p.texture[0] + float2(uv[3 * face + 1]) * p.texture[1] + float2(uv[3 * face + 2]) * p.texture[2];
    Out o = placed(v, point_size);
    if (s.normals != 0) {
        float4 part = float4(share) / float(share.w);
        o.normal = smooth_normal(p.point, normals[group.x] * part.x + normals[group.y] * part.y + normals[group.z] * part.z, control, start, terms);
    }
    return o;
}

// The same point with its motion: its face's corners' by its shares of them.
vertex MotionOut vertex_motion_smooth(uint id [[vertex_id]], uint instance [[instance_id]], constant SmoothPlace &s [[buffer(0)]],
                                      const device float4 *control [[buffer(2)]], const device uint *start [[buffer(3)]], const device SmoothTerm *terms [[buffer(4)]],
                                      const device SmoothPoint *points [[buffer(5)]], const device ushort *faces [[buffer(6)]], const device uint4 *shares [[buffer(8)]],
                                      const device ushort4 *positions [[buffer(11)]], const device float2 *motions [[buffer(12)]]) {
    uint face = faces[instance];
    ushort4 at = positions[face];
    float4 share = float4(shares[id]);
    float2 motion = (motions[at.x] * share.x + motions[at.y] * share.y + motions[at.z] * share.z) / share.w;
    return motion_placed(smooth_place(points[face * s.points + id].point, s, control, start, terms), motion);
}
