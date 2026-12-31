//! The animated scenery's depths put into the map's (`BackgroundMap`): each sprite's frame laid over the map's game depths and its
//! picture over the map's, and the part around it cut again along them (scenery_depths.rs), so that it has edges as fine as the map's
//! for everything that takes its depths from there. What it covers is kept, and put back before the sprite's next frame.

use super::*;
use crate::render::scenery_depths::REACH;
use std::sync::Arc;

/// A background sprite with depths of its own, as it shows now.
pub struct PlacedSprite {
    /// Its picture, that look's key, the map point of its corner, and its colours as drawn when not its 565 values.
    pub frame: Arc<Frame>,
    pub key: u64,
    pub at: [i32; 2],
    pub wide: Option<Arc<Vec<u32>>>,
    /// The model's picture of it, once that shows.
    pub finer: Option<Texture>,
    pub depths: Arc<Frame>,
}

/// What lies in the map's depths now.
#[derive(Default)]
pub(super) struct Placed {
    sprites: Vec<Look>,
    under: Vec<Under>,
    /// The map's game depths are a copy (`copy_game_depths`).
    copied: bool,
}

/// What a sprite's cut depends on. Not its picture: an animation whose depths stay is cut along the one it had first.
struct Look {
    at: [i32; 2],
    depths: Arc<Frame>,
    finer: bool,
    map_is_finer: bool,
}

/// A rectangle of the map: its corner and its size.
type Part = ([i32; 2], [usize; 2]);

impl Look {
    /// Whether `next` differs from it in nothing but the depths of some pixels.
    fn moves_to(&self, next: &Look) -> bool {
        let look = |l: &Look| (l.at, l.finer, l.map_is_finer, l.depths.width, l.depths.height);
        look(self) == look(next)
    }

    /// The part of the frame (its corner on the map and its size) whose depths `next` has changed; None: none.
    fn changed(&self, next: &Look) -> Option<Part> {
        if Arc::ptr_eq(&self.depths, &next.depths) {
            return None;
        }
        let w = self.depths.width;
        let (mut from, mut to) = ([usize::MAX; 2], [0; 2]);
        for (i, _) in self.depths.pixels.iter().zip(&next.depths.pixels).enumerate().filter(|(_, (a, b))| a != b) {
            for (k, p) in [i % w, i / w].into_iter().enumerate() {
                (from[k], to[k]) = (from[k].min(p), to[k].max(p + 1));
            }
        }
        (from[0] < to[0]).then(|| ([0, 1].map(|k| self.at[k] + from[k] as i32), [0, 1].map(|k| to[k] - from[k])))
    }
}

/// The map's depths a sprite covers: its fine ones, their edges, and the game's, each with the rectangle (left, top, width, height).
struct Under([(Texture, [usize; 4]); 3]);

/// What --dump-scenery-depths shows of a sprite's cut: the game's depths around it, the colours, and those depths and their size again.
struct Study {
    game: GameDepths,
    colours: Texture,
    low: Vec<u16>,
    size: (usize, usize),
}

/// The shader's `PlaceSprite`.
#[repr(C)]
struct Params {
    from: [f32; 2],
    under_at: [f32; 2],
    under_size: [f32; 2],
    at: [f32; 2],
    size: [f32; 2],
    scale: f32,
    unused: f32,
}

/// The rectangle (left, top, width, height) of a map `margin` around a part of it.
fn around((at, size): Part, margin: usize, map: (usize, usize)) -> Option<[usize; 4]> {
    let side = |k: usize, map: usize| {
        let from = (at[k] - margin as i32).clamp(0, map as i32) as usize;
        let to = (at[k] + (size[k] + margin) as i32).clamp(0, map as i32) as usize;
        (from < to).then_some((from, to - from))
    };
    let ((x, w), (y, h)) = (side(0, map.0)?, side(1, map.1)?);
    Some([x, y, w, h])
}

type Blit = ProtocolObject<dyn MTLBlitCommandEncoder>;

/// `size` texels of `from` at `at` into `to` at `into`, which both have, in the same format.
fn copy(blit: &Blit, from: &Texture, at: [usize; 2], to: &Texture, into: [usize; 2], size: [usize; 2]) {
    let origin = |[x, y]: [usize; 2]| MTLOrigin { x, y, z: 0 };
    // SAFETY: the callers' rectangles lie in both textures, of one format.
    unsafe {
        blit.copyFromTexture_sourceSlice_sourceLevel_sourceOrigin_sourceSize_toTexture_destinationSlice_destinationLevel_destinationOrigin(
            from, 0, 0, origin(at), MTLSize { width: size[0], height: size[1], depth: 1 }, to, 0, 0, origin(into),
        );
    }
}

impl Placed {
    /// Whether a sprite lies in one of the fine rectangles.
    pub(super) fn meets(&self, mut rects: impl Iterator<Item = [usize; 4]>) -> bool {
        rects.any(|[x, y, w, h]| self.under.iter().any(|u| {
            let [ux, uy, uw, uh] = u.0[0].1;
            x < ux + uw && ux < x + w && y < uy + uh && uy < y + h
        }))
    }
}

impl Renderer {
    /// Puts `sprites` into the map's depths in place of those there. False if it can't: the map has no fine depths.
    pub(super) fn place_sprites(&mut self, sprites: &[PlacedSprite]) -> bool {
        let Some(map) = self.background_map.as_ref().filter(|m| m.fine_depths.is_some() && m.fine_edges.is_some() && m.depths.is_some()) else { return false };
        let looks: Vec<Look> = sprites.iter().map(|s| {
            let [right, bottom] = [s.at[0] + s.frame.width as i32, s.at[1] + s.frame.height as i32];
            Look { at: s.at, depths: s.depths.clone(), finer: s.finer.is_some(), map_is_finer: self.map_is_finer([s.at[0], s.at[1], right, bottom]) }
        }).collect();
        // A moving sprite's next picture: only what it changes is cut again.
        let moved = !looks.is_empty() && map.placed.sprites.len() == looks.len() && map.placed.sprites.iter().zip(&looks).all(|(a, b)| a.moves_to(b));
        let parts: Vec<(usize, Part)> = if moved {
            map.placed.sprites.iter().zip(&looks).enumerate().filter_map(|(i, (a, b))| Some((i, a.changed(b)?))).collect()
        } else {
            looks.iter().enumerate().map(|(i, l)| (i, (l.at, [l.depths.width, l.depths.height]))).collect()
        };
        if !moved {
            self.take_out_sprites();
        }
        if parts.is_empty() {
            return true;
        }
        let started = std::time::Instant::now();
        let Some(commands) = self.queue.commandBuffer() else { return false };
        if self.copy_game_depths().is_none() {
            return false;
        }
        let placed: Option<Vec<(Under, Study)>> = parts.iter().map(|&(i, part)| self.place_sprite(&commands, sprites, looks[i].map_is_finer, part)).collect();
        // What was encoded before one failed is not committed.
        let (Some(placed), Some(map)) = (placed, self.background_map.as_mut()) else { return false };
        commands.commit();
        let (under, studies): (Vec<Under>, Vec<Study>) = placed.into_iter().unzip();
        map.placed.sprites = looks;
        if moved {
            // What lies under them is kept from the first time.
            self.plane_depth_state = None;
        } else {
            map.placed.under = under;
        }
        if self.log {
            eprintln!("bridge: background sprites' depths put into the map's: {:?} ({:.1?} on the CPU)", parts.iter().map(|(_, p)| p.1).collect::<Vec<_>>(), started.elapsed());
        }
        self.committed("sprite depths", &commands);
        if let Some(folder) = &crate::state().dump_scenery_depths {
            for (i, Study { game, colours, low, size }) in studies.iter().enumerate() {
                let Some(commands) = self.queue.commandBuffer() else { break };
                let Some(cut) = game.whole(&self.device, &commands, colours, colours.width() / size.0) else { break };
                commands.commit();
                let name = format!("{}-sprite{i}-{}", scenery_pictures::map_name(), self.plane_versions);
                crate::testing::depth_study::dump(folder, &name, "placed", &self.queue, colours, &cut.depths, low, *size);
            }
        }
        true
    }

    /// Makes the map's game depths a copy, once: the queue goes on cutting along those without sprites (partly.rs).
    fn copy_game_depths(&mut self) -> Option<()> {
        let map = self.background_map.as_mut()?;
        if map.placed.copied {
            return Some(());
        }
        let (w, h) = map.size;
        let (depths, _) = map.depths.as_mut()?;
        let own = texture(&self.device, MTLPixelFormat::R16Unorm, w, h, MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok()?;
        let commands = self.queue.commandBuffer()?;
        let blit = commands.blitCommandEncoder()?;
        copy(&blit, depths, [0, 0], &own, [0, 0], [w, h]);
        blit.endEncoding();
        commands.commit();
        *depths = own;
        map.placed.copied = true;
        Some(())
    }

    /// The map's depths as they are without the sprites.
    pub(super) fn take_out_sprites(&mut self) {
        let Some(map) = self.background_map.as_mut().filter(|m| !m.placed.sprites.is_empty()) else { return };
        let (Some(fine), Some(edges), Some((low, _))) = (&map.fine_depths, &map.fine_edges, &map.depths) else { return };
        let Some(commands) = self.queue.commandBuffer() else { return };
        let Some(blit) = commands.blitCommandEncoder() else { return };
        // The last one first: it may lie over another.
        for under in map.placed.under.drain(..).rev() {
            for ((kept, [x, y, w, h]), to) in under.0.iter().zip([fine, edges, low]) {
                copy(&blit, kept, [0, 0], to, [*x, *y], [*w, *h]);
            }
        }
        blit.endEncoding();
        commands.commit();
        map.placed.sprites.clear();
        // What is kept of the depths drawn last (`plane_depths`) is out of date.
        self.plane_depth_state = None;
    }

    /// Encodes the map cut again around a `part` of it with the sprites in it (`finer`: the model's picture shows there). Returns what it covers.
    fn place_sprite(&mut self, commands: &CommandBuffer, sprites: &[PlacedSprite], finer: bool, part: Part) -> Option<(Under, Study)> {
        let (scale, size) = self.background_map.as_ref().map(|m| (m.scale, m.size))?;
        // Its depths change the cut `REACH` around it, and that part needs as much around itself.
        let [x, y, w, h] = around(part, 2 * REACH, size)?;
        let [ix, iy, iw, ih] = around(part, REACH, size)?;

        // The game's depths there with the sprites' over them.
        let map = self.background_map.as_ref()?;
        let whole = &map.depths.as_ref()?.1;
        let mut low: Vec<u16> = (y..y + h).flat_map(|row| &whole[row * size.0 + x..][..w]).copied().collect();
        for s in sprites {
            for (row, pixels) in s.depths.pixels.chunks_exact(s.depths.width.max(1)).enumerate() {
                let to = s.at[1] + row as i32 - y as i32;
                if !(0..h as i32).contains(&to) {
                    continue;
                }
                for (column, z) in pixels.iter().enumerate() {
                    let across = s.at[0] + column as i32 - x as i32;
                    if let Some(z) = z && (0..w as i32).contains(&across) {
                        low[to as usize * w + across as usize] = *z;
                    }
                }
            }
        }

        // The picture there, the sprites' over the map's.
        let mut colours = match map.finer.as_ref().and_then(Finer::partly) {
            Some(partly) if finer && !map.is_finer => partly.texture.clone(),
            _ => map.texture.clone(),
        };
        let mut under = ([0.0; 2], [size.0 as f32, size.1 as f32]);
        for s in sprites {
            let (colour, shape) = self.plane_sprite_textures(&s.frame, s.key, s.at, s.wide.as_deref().map(|v| v.as_slice()), scale)?;
            let out = texture(&self.device, MTLPixelFormat::BGRA8Unorm, w * scale, h * scale, MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite, MTLStorageMode::Private).ok()?;
            let corner = [x as f32, y as f32];
            let params = Params {
                from: corner,
                under_at: under.0,
                under_size: under.1,
                at: s.at.map(|v| v as f32),
                size: [s.frame.width as f32, s.frame.height as f32],
                scale: scale as f32,
                unused: 0.0,
            };
            let encoder = commands.computeCommandEncoder()?;
            encoder.setComputePipelineState(&self.place_sprite);
            // SAFETY: the kernel's textures and its buffer 0, as its signature has them.
            unsafe {
                for (i, t) in [&colours, s.finer.as_ref().unwrap_or(&colour), &shape, &out].into_iter().enumerate() {
                    encoder.setTexture_atIndex(Some(t), i);
                }
                encoder.setBytes_length_atIndex(NonNull::from(&params).cast(), std::mem::size_of::<Params>(), 0);
            }
            encoder.dispatchThreads_threadsPerThreadgroup(MTLSize { width: w * scale, height: h * scale, depth: 1 }, MTLSize { width: 16, height: 16, depth: 1 });
            encoder.endEncoding();
            (colours, under) = (out, (corner, [w as f32, h as f32]));
        }

        let game = GameDepths::new(&self.device, &self.depth_upscale, (w, h), &low)?;
        let cut = game.part(&self.device, commands, &colours, scale, [(ix - x) * scale, (iy - y) * scale, iw * scale, ih * scale])?;

        let map = self.background_map.as_ref()?;
        let (fine_depths, fine_edges, low_depths) = (map.fine_depths.as_ref()?, map.fine_edges.as_ref()?, &map.depths.as_ref()?.0);
        let blit = commands.blitCommandEncoder()?;
        let exchange = |of: &Texture, format, with: &Texture, from: [usize; 2], unit: usize| {
            let (at, size) = ([ix * unit, iy * unit], [iw * unit, ih * unit]);
            let kept = texture(&self.device, format, size[0], size[1], MTLTextureUsage::ShaderRead, MTLStorageMode::Private).ok()?;
            copy(&blit, of, at, &kept, [0, 0], size);
            copy(&blit, with, from, of, at, size);
            Some((kept, [at[0], at[1], size[0], size[1]]))
        };
        let under = [
            exchange(fine_depths, MTLPixelFormat::R16Unorm, &cut.depths, [0, 0], scale),
            exchange(fine_edges, MTLPixelFormat::RG16Unorm, &cut.edges, [0, 0], scale),
            exchange(low_depths, MTLPixelFormat::R16Unorm, &game.depths, [ix - x, iy - y], 1),
        ];
        blit.endEncoding();
        let [Some(depths), Some(edges), Some(low_depths)] = under else { return None };
        Some((Under([depths, edges, low_depths]), Study { game, colours, low, size: (w, h) }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moving_sprite_changes_only_where_its_depths_differ() {
        let look = |f: &dyn Fn(usize, usize) -> Option<u16>| {
            let pixels = (0..20 * 10).map(|i| f(i % 20, i / 20)).collect();
            Look { at: [100, 50], depths: Arc::new(Frame { width: 20, height: 10, pixels }), finer: false, map_is_finer: true }
        };
        // Its end moves on from column 8 to 11, in rows 3 to 6.
        let part = |end: usize| look(&move |x, y| ((3..7).contains(&y) && x < end).then_some(1000));
        assert!(part(8).moves_to(&part(11)));
        assert_eq!(part(8).changed(&part(11)), Some(([108, 53], [3, 4])));
        assert_eq!(part(8).changed(&part(8)), None);
    }

    #[test]
    fn what_is_cut_again_ends_at_the_maps_sides() {
        assert_eq!(around(([10, 300], [50, 40]), 16, (640, 350)), Some([0, 284, 76, 66]));
        assert_eq!(around(([700, 0], [5, 5]), 16, (640, 350)), None);
    }
}
