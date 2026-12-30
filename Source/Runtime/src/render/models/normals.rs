//! The posed models' normals, for the light worked out at each pixel (render/model_light.rs): in the viewer's axes
//! (`View`), as the shader wants them (`vertex_3d_smooth`). The game's own are in the model's space and not kept.

use super::*;
use crate::render::model_light::View;

/// A part's normals in one pose.
pub struct Normals {
    /// Per control point the one around its whole position, ten bits an axis (`packed`): the final points' are sums of them, as smooth
    /// as the surface.
    pub points: Vec<f32>,
    /// Per smooth group its own, which a sharp edge parts, and how much that one counts: none where the
    /// position has no sharp edge.
    pub groups: Vec<[f32; 4]>,
}

/// Three numbers of -1 to 1 in one of 32 bits, never 0.
fn packed(n: [f32; 3]) -> f32 {
    f32::from_bits(n.iter().enumerate().fold(0, |bits, (i, v)| bits | (((v * 511.0 + 512.0) as u32).min(1023) << (10 * i))))
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    normalize(v).unwrap_or([0.0, 0.0, 1.0])
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

/// `posed`: the part's points in the model's space, by position. `slots`: per control point a face and corner at it.
pub fn normals(faces: &[Face], shade: &ShadeLayout, slots: &[(u32, u8)], posed: &[[f32; 3]], transform: &Transform, view: &View) -> Option<Normals> {
    // The model's axes in the viewer's.
    let turn: [[f32; 3]; 3] = view.axes.map(|axis| std::array::from_fn(|c| (0..3).map(|r| axis[r] * transform.b[3 * r + c]).sum()));
    let mut around = vec![[0.0f32; 3]; posed.len()];
    let mut own = vec![[0.0f32; 3]; shade.groups];
    let mut toward = 0.0;
    for (face, group) in faces.iter().zip(&shade.group) {
        let [a, b, c] = face.position.map(|p| posed.get(p as usize));
        let (a, b, c) = (a?, b?, c?);
        // (Turned before they are crossed: a part's transform may stretch it.)
        let [along, beside] = [sub(*b, *a), sub(*c, *a)].map(|side| turn.map(|row| dot(row, side)));
        let n = cross(along, beside);
        if face.visible {
            toward += n[2];
        }
        for k in 0..3 {
            for i in 0..3 {
                around[face.position[k] as usize][i] += n[i];
                own[group[k] as usize][i] += n[i];
            }
        }
    }
    // The faces wind one way in a part; those drawn are turned to the viewer.
    let out = if toward < 0.0 { -1.0 } else { 1.0 };
    let outward = |n: [f32; 3]| unit(n.map(|v| v * out));
    let points = slots.iter().map(|&(f, k)| packed(outward(around[faces[f as usize].position[k as usize] as usize]))).collect();
    let mut groups = vec![[0.0; 4]; shade.groups];
    for (face, group) in faces.iter().zip(&shade.group) {
        for k in 0..3 {
            let g = group[k] as usize;
            if groups[g] == [0.0; 4] {
                let [x, y, z] = outward(own[g]);
                let apart = 1.0 - dot([x, y, z], outward(around[face.position[k] as usize]));
                groups[g] = [x, y, z, ((apart - 0.01) / 0.07).clamp(0.0, 1.0)];
            }
        }
    }
    Some(Normals { points, groups })
}
