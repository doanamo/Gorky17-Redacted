//! The skins' materials on the GPU (render/materials.rs): worked out beside the game when a skin is first drawn, and
//! drawn with once they are there.

use super::*;
use crate::render::materials::{self, Kind, Maps};
use std::sync::mpsc::{Receiver, channel};

/// A skin's maps as textures.
#[derive(Clone)]
pub(super) struct Material {
    pub(super) slopes: Texture,
    pub(super) surface: Texture,
    /// A monster's.
    pub(super) is_flesh: bool,
}

/// A texture's material on its way.
#[derive(Default)]
pub(super) enum Made {
    #[default]
    NotAsked,
    Awaited(Receiver<Maps>, Kind),
    There(Material),
    /// No model's skin.
    None,
}

impl Renderer {
    /// The material of the skin in `surface`, once it is worked out. A deterministic run waits for it.
    pub(super) fn material(&mut self, surface: u32) -> Option<Material> {
        let s = crate::state();
        if !s.model_materials {
            return None;
        }
        let device = self.device.clone();
        let e = self.textures.get_mut(&surface)?;
        if let Made::NotAsked = e.material {
            let name = crate::render::text_edges::surface_name(surface);
            if self.log {
                eprintln!("bridge: material of {surface:#x}: {name:?}, {:?}, alpha {}", name.as_deref().map(materials::kind), e.alpha);
            }
            e.material = match name {
                Some(name) if !e.alpha => {
                    let (texels, size, kind) = (e.texels(), (e.width, e.height), materials::kind(&name));
                    let (send, there) = channel();
                    std::thread::spawn(move || {
                        crate::render::text_edges::utility_priority();
                        // (Nobody waits any more when the texture changed.)
                        let _ = send.send(materials::make(&name, &texels, size));
                    });
                    Made::Awaited(there, kind)
                }
                _ => Made::None,
            };
        }
        if let Made::Awaited(there, kind) = &e.material {
            let maps = if s.clock.is_deterministic() { there.recv().ok() } else { there.try_recv().ok() };
            if let Some(maps) = maps {
                let size = (e.width, e.height);
                let slopes = mapped(&device, MTLPixelFormat::RG8Snorm, maps.slopes, size, |t| (t.iter().map(|&v| v as i32).sum::<i32>() / 4) as i8);
                let surface = mapped(&device, MTLPixelFormat::RGBA8Unorm, maps.surface, size, |t| (t.iter().map(|&v| v as u32).sum::<u32>() / 4) as u8);
                e.material = slopes.zip(surface).map_or(Made::None, |(slopes, surface)| Made::There(Material { slopes, surface, is_flesh: *kind == Kind::Flesh }));
            }
        }
        match &e.material {
            Made::There(m) => Some(m.clone()),
            _ => None,
        }
    }
}

/// A map as a texture with all its smaller pictures.
fn mapped<T: Copy, const N: usize>(device: &ProtocolObject<dyn MTLDevice>, format: MTLPixelFormat, mut texels: Vec<[T; N]>, mut size: (usize, usize), mean: impl Fn([T; 4]) -> T) -> Option<Texture> {
    // SAFETY: plain descriptor setters.
    let texture = unsafe {
        let d = MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(format, size.0, size.1, true);
        d.setUsage(MTLTextureUsage::ShaderRead);
        d.setStorageMode(MTLStorageMode::Shared);
        device.newTextureWithDescriptor(&d)?
    };
    for level in 0..texture.mipmapLevelCount() {
        let region = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: size.0, height: size.1, depth: 1 } };
        // SAFETY: `texels` holds the level's w × h texels of the format's size (N numbers of a byte).
        unsafe { texture.replaceRegion_mipmapLevel_withBytes_bytesPerRow(region, level, NonNull::new(texels.as_ptr() as *mut _)?, size.0 * std::mem::size_of::<[T; N]>()) };
        texels = materials::halved(&texels, size, &mean);
        size = ((size.0 / 2).max(1), (size.1 / 2).max(1));
    }
    Some(texture)
}
