use crate::model::{Pose, RoleId};
use image::imageops::FilterType;
use image::RgbaImage;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Hard cap on decoded bitmaps cached in RAM per visible pet.
/// With `Pose::Idle` pinned, worst-case RAM stays ~1.5-2 MB per pet even with 229 WebP files.
pub const MAX_CACHED_POSES: usize = 8;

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
        let resized = image::imageops::resize(img, dst_w, dst_h, FilterType::CatmullRom);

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

/// Multi-pose character sprite pack supporting lazy on-demand loading,
/// bounded LRU eviction (`MAX_CACHED_POSES`), and negative-cache fallbacks
/// for optional role-specific poses.
#[derive(Debug, Clone)]
pub struct SpritePack {
    pub name: String,
    assets_dir: PathBuf,
    role: RoleId,
    size: u32,
    poses: HashMap<Pose, (RgbaImageData, u64)>,
    access_clock: u64,
    missing: HashSet<Pose>,
}

fn sprite_path(assets_dir: &Path, role: RoleId, pose: Pose) -> PathBuf {
    assets_dir
        .join("characters")
        .join(role.key())
        .join(format!("{}.webp", pose.filename()))
}

fn is_valid_webp_header(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else {
        return false;
    };
    let mut header = [0u8; 12];
    if f.read_exact(&mut header).is_err() {
        return false;
    }
    &header[0..4] == b"RIFF" && &header[8..12] == b"WEBP"
}

fn load_single_pose(
    assets_dir: &Path,
    role: RoleId,
    pose: Pose,
    size: u32,
) -> Result<RgbaImageData, String> {
    let path = sprite_path(assets_dir, role, pose);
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
            access_clock: 0,
            missing: HashSet::new(),
        }
    }

    pub fn frame(&self, pose: Pose) -> Option<&RgbaImageData> {
        self.poses
            .get(&pose)
            .or_else(|| self.poses.get(&Pose::Idle))
            .map(|(img, _)| img)
    }

    fn resolve_available(&self, mut pose: Pose) -> Pose {
        for _ in 0..4 {
            if !self.missing.contains(&pose) {
                return pose;
            }
            let next = pose.fallback();
            if next == pose {
                break;
            }
            pose = next;
        }
        Pose::Idle
    }

    fn evict_if_full(&mut self) {
        while self.poses.len() >= MAX_CACHED_POSES {
            let victim = self
                .poses
                .iter()
                .filter(|(p, _)| **p != Pose::Idle)
                .min_by_key(|(_, (_, tick))| *tick)
                .map(|(p, _)| *p)
                .or_else(|| {
                    self.poses
                        .iter()
                        .min_by_key(|(_, (_, tick))| *tick)
                        .map(|(p, _)| *p)
                });
            if let Some(v) = victim {
                self.poses.remove(&v);
            } else {
                break;
            }
        }
    }

    /// Returns the cached bitmap for `pose`, decoding it lazily with bounded LRU eviction.
    /// Missing optional poses are cached in `self.missing` and seamlessly fall back.
    pub fn frame_or_load(&mut self, pose: Pose) -> Option<&RgbaImageData> {
        let mut target = self.resolve_available(pose);
        let mut resolved: Option<Pose> = None;
        for _ in 0..4 {
            if let Some((_, last_tick)) = self.poses.get_mut(&target) {
                self.access_clock = self.access_clock.wrapping_add(1);
                *last_tick = self.access_clock;
                resolved = Some(target);
                break;
            }
            match load_single_pose(&self.assets_dir, self.role, target, self.size) {
                Ok(frame) => {
                    self.evict_if_full();
                    self.access_clock = self.access_clock.wrapping_add(1);
                    let tick = self.access_clock;
                    self.poses.insert(target, (frame, tick));
                    resolved = Some(target);
                    break;
                }
                Err(_) => {
                    self.missing.insert(target);
                    let next = target.fallback();
                    if next == target {
                        break;
                    }
                    target = self.resolve_available(next);
                }
            }
        }
        resolved
            .and_then(|p| self.poses.get(&p))
            .or_else(|| self.poses.get(&Pose::Idle))
            .map(|(img, _)| img)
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

    /// Loads only the specified poses (capped to `MAX_CACHED_POSES`, keeping `Pose::Idle`).
    pub fn load_selected(assets_dir: &Path, role: RoleId, size: u32, poses: &[Pose]) -> Self {
        let mut pack = Self::new_lazy(assets_dir.to_path_buf(), role, size);
        let mut ordered: Vec<Pose> = Vec::with_capacity(MAX_CACHED_POSES);
        if poses.contains(&Pose::Idle) {
            ordered.push(Pose::Idle);
        }
        for &p in poses {
            if p != Pose::Idle && !ordered.contains(&p) {
                ordered.push(p);
            }
            if ordered.len() >= MAX_CACHED_POSES {
                break;
            }
        }
        for pose in ordered {
            if let Ok(frame) = load_single_pose(assets_dir, role, pose, size) {
                pack.access_clock = pack.access_clock.wrapping_add(1);
                pack.poses.insert(pose, (frame, pack.access_clock));
            } else {
                pack.missing.insert(pose);
            }
        }
        pack
    }

    /// Verifies that all 55 common poses exist with valid WebP headers and counts
    /// any present optional poses, without decoding bitmaps into RAM.
    pub fn verify_assets_on_disk(assets_dir: &Path, role: RoleId) -> Result<usize, String> {
        let mut count = 0usize;
        for &pose in &Pose::ALL_COMMON {
            let p = sprite_path(assets_dir, role, pose);
            if !is_valid_webp_header(&p) {
                return Err(format!("missing or invalid sprite: {}", p.display()));
            }
            count += 1;
        }
        for &pose in &Pose::OPTIONAL {
            let p = sprite_path(assets_dir, role, pose);
            if p.exists() {
                if !is_valid_webp_header(&p) {
                    return Err(format!("corrupt optional sprite: {}", p.display()));
                }
                count += 1;
            }
        }
        Ok(count)
    }

    /// Eagerly loads the core 12 poses (used by unit tests).
    pub fn load_builtin(assets_dir: &Path, role: RoleId, size: u32) -> Result<Self, String> {
        let mut pack = Self::new_lazy(assets_dir.to_path_buf(), role, size);
        for pose in Pose::CORE {
            let frame = load_single_pose(assets_dir, role, pose, size)?;
            pack.access_clock = pack.access_clock.wrapping_add(1);
            pack.poses.insert(pose, (frame, pack.access_clock));
        }
        Ok(pack)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_all_229_assets_on_disk() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let assets_dir = manifest_dir.join("..").join("..").join("assets");
        let mut total = 0;
        for role in RoleId::ALL {
            let count = SpritePack::verify_assets_on_disk(&assets_dir, role)
                .expect("verify role assets on disk");
            assert!(count >= Pose::ALL_COMMON.len());
            total += count;
        }
        assert_eq!(total, 229);
    }

    #[test]
    fn load_core_48_builtin_sprites() {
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
    fn lazy_pack_enforces_lru_cap_and_pins_idle() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let assets_dir = manifest_dir.join("..").join("..").join("assets");
        let mut pack = SpritePack::new_lazy(assets_dir, RoleId::Gemini, 64);
        assert_eq!(pack.total_frames(), 0);
        for pose in [
            Pose::Idle,
            Pose::Happy,
            Pose::Pat,
            Pose::Dizzy,
            Pose::Annoyed,
            Pose::Puffed,
            Pose::Redhot,
            Pose::Sulk,
            Pose::Stretch,
            Pose::Yawn,
        ] {
            assert!(pack.frame_or_load(pose).is_some());
            assert!(pack.total_frames() <= MAX_CACHED_POSES);
        }
        assert_eq!(pack.total_frames(), MAX_CACHED_POSES);
        assert!(
            pack.poses.contains_key(&Pose::Idle),
            "Pose::Idle must stay pinned in LRU cache"
        );
        pack.clear();
        assert_eq!(pack.total_frames(), 0);
    }

    #[test]
    fn missing_optional_pose_falls_back_and_caches_missing() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let assets_dir = manifest_dir.join("..").join("..").join("assets");
        // Claude intentionally has no drawing.webp; falls back to writing.webp.
        let mut pack = SpritePack::new_lazy(assets_dir, RoleId::Claude, 64);
        assert!(pack.frame_or_load(Pose::Drawing).is_some());
        assert!(pack.missing.contains(&Pose::Drawing));
        assert!(pack.poses.contains_key(&Pose::Writing));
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
