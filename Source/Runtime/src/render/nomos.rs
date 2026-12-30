//! nomos.rs: a location's scenery upscaled by a model when it loads (`--scenery-model FILE`, a study):
//! 4xNomosWebPhoto_RealPLKSR (Philip Hofmann, CC-BY-4.0) from the author's safetensors file, which holds
//! only names and numbers. The network's layers are here, run by Burn on the GPU: Metal on the Mac, Vulkan
//! or Direct3D elsewhere through the same code.
//!
//! The map is upscaled in tiles, as the network's group normalization works on a whole picture: each
//! tile overlaps its neighbours by twice `EDGE`, faded over the middle half. Loading waits for it.

use burn::tensor::module::{avg_pool2d, conv2d};
use burn::tensor::ops::{AvgPoolOptions, ConvOptions};
use burn::tensor::{Device, DeviceKind, FloatDType, Tensor, TensorData, activation};

/// A tile's side and its margin to each side, in map pixels.
const TILE: usize = 512;
const EDGE: usize = 32;

/// How much larger the output is.
const SCALE: usize = 4;
const BLOCKS: usize = 28;
/// The channels the large convolution takes, of the features' 64.
const LARGE: usize = 16;
const GROUPS: usize = 4;

/// A convolution that keeps the picture's size.
struct Conv { weight: Tensor<4>, bias: Tensor<1> }

impl Conv {
    fn run(&self, x: Tensor<4>) -> Tensor<4> {
        let k = self.weight.dims()[2];
        conv2d(x, self.weight.clone(), Some(self.bias.clone()), ConvOptions::new([1, 1], [k / 2, k / 2], [1, 1], 1))
    }
}

/// One of the network's blocks (PLKBlock): its layers in their order.
struct Block { widen: Conv, narrow: Conv, large: Conv, attention: Conv, refine: Conv, norm_weight: Tensor<4>, norm_bias: Tensor<4> }

impl Block {
    fn run(&self, input: Tensor<4>) -> Tensor<4> {
        let x = self.narrow.run(activation::mish(self.widen.run(input.clone())));
        let [n, c, h, w] = x.dims();
        let large = self.large.run(x.clone().slice([0..n, 0..LARGE, 0..h, 0..w]));
        let x = Tensor::cat(vec![large, x.slice([0..n, LARGE..c, 0..h, 0..w])], 1);
        let x = x.clone() * activation::sigmoid(self.attention.run(x));
        let x = self.norm(self.refine.run(x));
        x + input
    }

    /// Group normalization.
    fn norm(&self, x: Tensor<4>) -> Tensor<4> {
        let dtype = x.dtype();
        let x = x.cast(FloatDType::F32);
        let centred = x.clone() - group_means(x);
        let var = group_means(centred.clone() * centred.clone());
        let g = (centred / (var + 1e-5).sqrt()).cast(FloatDType::from(dtype));
        g * self.norm_weight.clone() + self.norm_bias.clone()
    }
}

/// The mean of each of the `GROUPS` groups of channels, for every channel. By average pooling in
/// steps, as Burn tries out every way of a plain mean for seconds the first time.
fn group_means(mut x: Tensor<4>) -> Tensor<4> {
    let [n, c, ..] = x.dims();
    while let [_, _, h, w] = x.dims() && (h > 1 || w > 1) {
        let (kh, kw) = (h.min(8), w.min(8));
        x = avg_pool2d(x, AvgPoolOptions::new([kh, kw]));
    }
    // Four groups of 16 channels: each a 4×4 picture.
    let g = avg_pool2d(x.reshape([n, GROUPS, 4, c / GROUPS / 4]), AvgPoolOptions::new([4, 4]));
    g.reshape([n, GROUPS, 1, 1]).repeat_dim(2, c / GROUPS).reshape([n, c, 1, 1])
}

/// The network.
struct Nomos { first: Conv, blocks: Vec<Block>, last: Conv, device: Device, dtype: FloatDType }

impl Nomos {
    /// From the bytes of the author's safetensors file: names to their type, shape and place in JSON, then
    /// the numbers.
    fn new(file: &[u8], device: &Device, dtype: FloatDType) -> Option<Nomos> {
        let length = u64::from_le_bytes(file.get(..8)?.try_into().ok()?) as usize;
        let header = std::str::from_utf8(file.get(8..length.checked_add(8)?)?).ok()?;
        let data = &file[8 + length..];
        let values = |name: &str, shape: &[usize]| -> Option<Vec<f32>> {
            let entry = header.split_once(&format!("\"{name}\":{{"))?.1.split_once('}')?.0;
            let numbers = |key: &str| -> Option<Vec<usize>> {
                entry.split_once(&format!("\"{key}\":["))?.1.split_once(']')?.0.split(',').map(|v| v.trim().parse().ok()).collect()
            };
            let place = numbers("data_offsets")?;
            if !entry.contains("\"dtype\":\"F32\"") || numbers("shape")? != shape || place.len() != 2 {
                return None;
            }
            let bytes = data.get(place[0]..place[1])?;
            (bytes.len() == shape.iter().product::<usize>() * 4).then(|| bytes.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect())
        };
        let conv = |name: &str, from: usize, to: usize, k: usize| -> Option<Conv> {
            let weight = values(&format!("{name}.weight"), &[to, from, k, k])?;
            let bias = values(&format!("{name}.bias"), &[to])?;
            Some(Conv {
                weight: Tensor::<4>::from_data(TensorData::new(weight, [to, from, k, k]), device).cast(dtype),
                bias: Tensor::<1>::from_data(TensorData::new(bias, [to]), device).cast(dtype),
            })
        };
        let channels = |name: String| Some(Tensor::<4>::from_data(TensorData::new(values(&name, &[64])?, [1, 64, 1, 1]), device).cast(dtype));
        let blocks = (1..=BLOCKS).map(|i| Some(Block {
            widen: conv(&format!("feats.{i}.channel_mixer.0"), 64, 128, 3)?,
            narrow: conv(&format!("feats.{i}.channel_mixer.2"), 128, 64, 3)?,
            large: conv(&format!("feats.{i}.lk.conv"), LARGE, LARGE, 17)?,
            attention: conv(&format!("feats.{i}.attn.f.0"), 64, 64, 3)?,
            refine: conv(&format!("feats.{i}.refine"), 64, 64, 1)?,
            norm_weight: channels(format!("feats.{i}.norm.weight"))?,
            norm_bias: channels(format!("feats.{i}.norm.bias"))?,
        })).collect::<Option<Vec<_>>>()?;
        Some(Nomos { first: conv("feats.0", 3, 64, 3)?, blocks, last: conv("feats.30", 64, 3 * SCALE * SCALE, 3)?, device: device.clone(), dtype })
    }

    /// `rgb` (0-1, a plane a channel, `w` × `h`) upscaled: `SCALE`² values a source pixel, by channel, then row
    /// and column within the pixel, then the source's rows.
    fn run(&self, rgb: Vec<f32>, w: usize, h: usize) -> Tensor<4> {
        let x: Tensor<4> = Tensor::<4>::from_data(TensorData::new(rgb, [1, 3, h, w]), &self.device).cast(self.dtype);
        let mut f = self.first.run(x.clone());
        for b in &self.blocks {
            f = b.run(f);
        }
        let n = SCALE * SCALE;
        let near = x.reshape([3, 1, h, w]).repeat_dim(1, n).reshape([1, 3 * n, h, w]);
        self.last.run(f) + near
    }
}

/// The map (`w` × `h`, 0xAARRGGBB) `SCALE` times as large each way by the model in `file`. None, with a
/// warning, if the file can't be read or isn't the model's.
pub fn upscale(file: &std::path::Path, (w, h): (usize, usize), values: &[u32]) -> Option<Vec<u32>> {
    let started = std::time::Instant::now();
    let bytes = std::fs::read(file).map_err(|e| eprintln!("gorky17: warning: {}: {e}", file.display())).ok()?;
    let device = if cfg!(target_os = "macos") { Device::metal(DeviceKind::DefaultDevice) } else { Device::wgpu(DeviceKind::DefaultDevice) };
    // Half precision, a third faster and as good, where the GPU has it.
    let dtype = if device.supports_dtype(FloatDType::F16) { FloatDType::F16 } else { FloatDType::F32 };
    let Some(model) = Nomos::new(&bytes, &device, dtype) else {
        eprintln!("gorky17: warning: {}: not 4xNomosWebPhoto_RealPLKSR", file.display());
        return None;
    };
    let (tiles_x, tiles_y) = (tiles(w), tiles(h));
    let count = tiles_x.len() * tiles_y.len();
    eprintln!("gorky17: scenery model: {w}x{h} in {count} tiles");
    let (fine_w, fine_h) = (w * SCALE, h * SCALE);
    // The tiles' weighted sum, in 256ths, by channel.
    let mut sum = vec![[0u16; 3]; fine_w * fine_h];
    for (iy, &y0) in tiles_y.iter().enumerate() {
        for (ix, &x0) in tiles_x.iter().enumerate() {
            let at = |x: usize, y: usize| values[mirror(y0 + y as isize, h) * w + mirror(x0 + x as isize, w)];
            let mut rgb = Vec::with_capacity(3 * TILE * TILE);
            for shift in [16, 8, 0] {
                for y in 0..TILE {
                    rgb.extend((0..TILE).map(|x| (at(x, y) >> shift & 0xff) as f32 / 255.0));
                }
            }
            let out = model.run(rgb, TILE, TILE).cast(FloatDType::F32).into_data();
            let out = out.as_slice::<f32>().expect("cast to f32");
            let (across, down) = (weights(ix, tiles_x.len()), weights(iy, tiles_y.len()));
            for (fy, wy) in down.iter().enumerate() {
                let y = y0 * SCALE as isize + fy as isize;
                if *wy == 0.0 || y < 0 || y >= fine_h as isize {
                    continue;
                }
                let row = &mut sum[y as usize * fine_w..][..fine_w];
                for (fx, wx) in across.iter().enumerate() {
                    let x = x0 * SCALE as isize + fx as isize;
                    if *wx == 0.0 || x < 0 || x >= fine_w as isize {
                        continue;
                    }
                    let place = (fy / SCALE) * TILE + fx / SCALE;
                    let within = (fy % SCALE) * SCALE + fx % SCALE;
                    for (c, s) in row[x as usize].iter_mut().enumerate() {
                        let v = out[(c * SCALE * SCALE + within) * TILE * TILE + place].clamp(0.0, 1.0);
                        *s = s.saturating_add((v * wx * wy * 255.0 * 256.0).round() as u16);
                    }
                }
            }
            eprintln!("gorky17: scenery model: tile {} of {count}, {:.1} s", iy * tiles_x.len() + ix + 1, started.elapsed().as_secs_f64());
        }
    }
    let eight = |v: u16| (v as u32 + 128 >> 8).min(255);
    Some(sum.into_iter().map(|[r, g, b]| 0xff00_0000 | eight(r) << 16 | eight(g) << 8 | eight(b)).collect())
}

/// Where the tiles over `length` map pixels start.
fn tiles(length: usize) -> Vec<isize> {
    (-(EDGE as isize)..length as isize - EDGE as isize).step_by(TILE - 2 * EDGE).collect()
}

/// The map pixel `i`, mirrored at the map's sides.
fn mirror(mut i: isize, length: usize) -> usize {
    let n = length as isize;
    while i < 0 || i >= n {
        i = if i < 0 { -i - 1 } else { 2 * n - 1 - i };
    }
    i as usize
}

/// How much tile `i` of `count` along a side counts at each of its fine pixels: faded to nothing toward
/// a neighbour, whose weight there makes it up to 1.
fn weights(i: usize, count: usize) -> Vec<f32> {
    let side = TILE * SCALE;
    let fade = (EDGE * SCALE) as f32;
    let ramp = |d: usize| ((d as f32 + 0.5 - fade / 2.0) / fade).clamp(0.0, 1.0);
    (0..side).map(|f| (if i > 0 { ramp(f) } else { 1.0 }) * (if i + 1 < count { ramp(side - 1 - f) } else { 1.0 })).collect()
}
