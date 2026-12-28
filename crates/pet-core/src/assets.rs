use crate::model::{Pose, RoleId};
use image::imageops::FilterType;
use image::RgbaImage;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Premultiplied BGRA bitmap ready for zero-copy Win32 `UpdateLayeredWindow` blitting.
#[derive(Debug, Clone)]
pub struct RgbaImageData {
    pub width: u32,
    pub height: u32,
    pub bgra_premultiplied: Vec<u8>,
}

impl RgbaImageData {
    pub fn from_rgba_image(img: &RgbaImage, canvas_size: u32) -> Self {
        Self::from_rgba_image_aligned(img, canvas_size, false)
    }

    pub fn from_rgba_image_centered(img: &RgbaImage, canvas_size: u32) -> Self {
        Self::from_rgba_image_aligned(img, canvas_size, true)
    }

    pub fn load_centered_icon(path: &Path, canvas_size: u32) -> Result<Self, String> {
        let img = image::open(path)
            .map_err(|e| format!("failed to load icon {}: {e}", path.display()))?
            .to_rgba8();
        Ok(Self::from_rgba_image_centered(&img, canvas_size))
    }

    fn from_rgba_image_aligned(img: &RgbaImage, canvas_size: u32, center_y: bool) -> Self {
        let (src_w, src_h) = img.dimensions();
        if src_w == 0 || src_h == 0 || canvas_size == 0 {
            return Self {
                width: canvas_size,
                height: canvas_size,
                bgra_premultiplied: vec![0; (canvas_size * canvas_size * 4) as usize],
            };
        }

        let scale = (canvas_size as f32 / src_w as f32).min(canvas_size as f32 / src_h as f32);
        let dst_w = ((src_w as f32 * scale).round() as u32)
            .max(1)
            .min(canvas_size);
        let dst_h = ((src_h as f32 * scale).round() as u32)
            .max(1)
            .min(canvas_size);
        let resized = image::imageops::resize(img, dst_w, dst_h, FilterType::Lanczos3);

        let offset_x = (canvas_size - dst_w) / 2;
        // Center icons vertically; align bottom edge for standing character sprites.
        let offset_y = if center_y {
            (canvas_size - dst_h) / 2
        } else {
            canvas_size - dst_h
        };

        let mut buf = vec![0u8; (canvas_size * canvas_size * 4) as usize];
        for y in 0..dst_h {
            for x in 0..dst_w {
                let p = resized.get_pixel(x, y);
                let r = p[0] as u32;
                let g = p[1] as u32;
                let b = p[2] as u32;
                let a = p[3] as u32;
                let pr = ((r * a + 127) / 255) as u8;
                let pg = ((g * a + 127) / 255) as u8;
                let pb = ((b * a + 127) / 255) as u8;
                let pa = a as u8;
                let idx = (((offset_y + y) * canvas_size + (offset_x + x)) * 4) as usize;
                buf[idx] = pb;
                buf[idx + 1] = pg;
                buf[idx + 2] = pr;
                buf[idx + 3] = pa;
            }
        }
        Self {
            width: canvas_size,
            height: canvas_size,
            bgra_premultiplied: buf,
        }
    }

    /// Creates straight-RGBA bytes (used for Windows tray HICON).
    pub fn to_rgba_unpremultiplied(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.bgra_premultiplied.len()];
        for (i, px) in self.bgra_premultiplied.chunks_exact(4).enumerate() {
            let b = px[0] as u32;
            let g = px[1] as u32;
            let r = px[2] as u32;
            let a = px[3] as u32;
            let off = i * 4;
            if a == 0 {
                continue;
            }
            out[off] = ((r * 255 + a / 2) / a).min(255) as u8;
            out[off + 1] = ((g * 255 + a / 2) / a).min(255) as u8;
            out[off + 2] = ((b * 255 + a / 2) / a).min(255) as u8;
            out[off + 3] = a as u8;
        }
        out
    }
}

/// Built-in 12-pose character sprite pack supporting lazy on-demand loading
/// (each pose is decoded at most once while visible, and freed when hidden).
#[derive(Debug, Clone)]
pub struct SpritePack {
    pub name: String,
    assets_dir: PathBuf,
    role: RoleId,
    size: u32,
    pub poses: HashMap<Pose, RgbaImageData>,
}

fn load_single_pose(
    assets_dir: &Path,
    role: RoleId,
    pose: Pose,
    size: u32,
) -> Result<RgbaImageData, String> {
    let path = assets_dir
        .join("characters")
        .join(role.key())
        .join(format!("{}.webp", pose.filename()));
    let img = image::open(&path)
        .map_err(|e| format!("failed to load sprite {}: {e}", path.display()))?
        .to_rgba8();
    Ok(RgbaImageData::from_rgba_image(&img, size))
}

impl SpritePack {
    /// Creates an empty pack that decodes each pose lazily on first use.
    pub fn new_lazy(assets_dir: PathBuf, role: RoleId, size: u32) -> Self {
        Self {
            name: role.display_name().to_string(),
            assets_dir,
            role,
            size,
            poses: HashMap::new(),
        }
    }

    pub fn frame(&self, pose: Pose) -> Option<&RgbaImageData> {
        self.poses.get(&pose).or_else(|| self.poses.get(&Pose::Idle))
    }

    /// Returns the cached bitmap for `pose`, decoding it once from disk if needed.
    pub fn frame_or_load(&mut self, pose: Pose) -> Option<&RgbaImageData> {
        if !self.poses.contains_key(&pose) {
            if let Ok(frame) = load_single_pose(&self.assets_dir, self.role, pose, self.size) {
                self.poses.insert(pose, frame);
            } else if pose != Pose::Idle && !self.poses.contains_key(&Pose::Idle) {
                if let Ok(idle) =
                    load_single_pose(&self.assets_dir, self.role, Pose::Idle, self.size)
                {
                    self.poses.insert(Pose::Idle, idle);
                }
            }
        }
        self.poses.get(&pose).or_else(|| self.poses.get(&Pose::Idle))
    }

    pub fn clear(&mut self) {
        self.poses.clear();
        self.poses.shrink_to_fit();
    }

    pub fn loaded_poses(&self) -> Vec<Pose> {
        self.poses.keys().copied().collect()
    }

    pub fn total_frames(&self) -> usize {
        self.poses.len()
    }

    /// Loads only the specified poses (used by debounced background resize reload).
    pub fn load_selected(assets_dir: &Path, role: RoleId, size: u32, poses: &[Pose]) -> Self {
        let mut pack = Self::new_lazy(assets_dir.to_path_buf(), role, size);
        for &pose in poses {
            if let Ok(frame) = load_single_pose(assets_dir, role, pose, size) {
                pack.poses.insert(pose, frame);
            }
        }
        pack
    }

    /// Eagerly loads all 12 poses (used by `--smoke-test` and unit tests).
    pub fn load_builtin(assets_dir: &Path, role: RoleId, size: u32) -> Result<Self, String> {
        let mut pack = Self::new_lazy(assets_dir.to_path_buf(), role, size);
        for pose in Pose::ALL {
            let frame = load_single_pose(assets_dir, role, pose, size)?;
            pack.poses.insert(pose, frame);
        }
        Ok(pack)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_all_48_builtin_sprites() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let assets_dir = manifest_dir.join("..").join("..").join("assets");
        let mut total = 0;
        for role in RoleId::ALL {
            let pack = SpritePack::load_builtin(&assets_dir, role, 64).expect("load builtin");
            assert_eq!(pack.poses.len(), 12);
            total += pack.total_frames();
        }
        assert_eq!(total, 48);
    }

    #[test]
    fn lazy_pack_loads_on_demand_and_clears() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let assets_dir = manifest_dir.join("..").join("..").join("assets");
        let mut pack = SpritePack::new_lazy(assets_dir, RoleId::Gemini, 64);
        assert_eq!(pack.total_frames(), 0);
        assert!(pack.frame_or_load(Pose::Idle).is_some());
        assert_eq!(pack.total_frames(), 1);
        assert!(pack.frame_or_load(Pose::Happy).is_some());
        assert_eq!(pack.total_frames(), 2);
        // Repeated fetch stays cached without growing.
        assert!(pack.frame_or_load(Pose::Idle).is_some());
        assert_eq!(pack.total_frames(), 2);
        pack.clear();
        assert_eq!(pack.total_frames(), 0);
    }

    #[test]
    fn load_tray_icon_webp() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let icon_path = manifest_dir
            .join("..")
            .join("..")
            .join("assets")
            .join("tray-icon.webp");
        let icon = RgbaImageData::load_centered_icon(&icon_path, 32).expect("load tray icon");
        assert_eq!(icon.width, 32);
        assert_eq!(icon.height, 32);
        let rgba = icon.to_rgba_unpremultiplied();
        assert_eq!(rgba[3], 0, "top-left corner should be transparent");
        let center_idx = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(rgba[center_idx + 3], 255, "center face should be opaque");
    }
}
