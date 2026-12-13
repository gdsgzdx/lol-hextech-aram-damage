use image::imageops::FilterType;
use std::collections::{HashMap, HashSet, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AvatarKey {
    Summoner(u64),
    Champion(u64),
}

impl AvatarKey {
    pub fn target_dim(self) -> u32 {
        match self {
            Self::Summoner(_) => 96,
            Self::Champion(_) => 48,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedAvatar {
    pub width: u32,
    pub height: u32,
    pub source_width: u32,
    pub source_height: u32,
    pub rgba: Vec<u8>,
}

impl DecodedAvatar {
    pub fn byte_len(&self) -> usize {
        self.rgba.len()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedBackdrop {
    pub width: u32,
    pub height: u32,
    pub source_width: u32,
    pub source_height: u32,
    pub rgba: Vec<u8>,
    pub skin_name: Option<String>,
}

impl DecodedBackdrop {
    pub fn byte_len(&self) -> usize {
        self.rgba.len()
    }
}

/// Decodes a local LCU profile skin splash art image (JPEG/PNG) and scales it
/// proportionally so its width never exceeds `max_width` (e.g. 1280px) using
/// smooth Triangle filtering, returning tightly packed RGBA pixels.
pub fn decode_profile_backdrop(
    bytes: &[u8],
    max_width: u32,
    skin_name: Option<String>,
) -> Option<DecodedBackdrop> {
    if bytes.is_empty() || max_width == 0 || max_width > 2560 {
        return None;
    }
    let dyn_img = image::load_from_memory(bytes).ok()?;
    let source_width = dyn_img.width();
    let source_height = dyn_img.height();
    if source_width == 0 || source_height == 0 {
        return None;
    }

    let resized = if source_width > max_width {
        let target_h = ((u64::from(source_height) * u64::from(max_width)) / u64::from(source_width))
            .max(1) as u32;
        dyn_img.resize_exact(max_width, target_h, FilterType::Triangle)
    } else {
        dyn_img
    };

    let width = resized.width();
    let height = resized.height();
    let rgba = resized.to_rgba8().into_raw();

    Some(DecodedBackdrop {
        width,
        height,
        source_width,
        source_height,
        rgba,
        skin_name,
    })
}

/// Decodes raw JPEG/PNG bytes from local LCU assets, resizes to a square target
/// dimension with smooth filtering, and applies an anti-aliased circular alpha
/// mask so avatars render crisp and jagged-free in Slint's software renderer.
pub fn decode_circular_avatar(bytes: &[u8], target_dim: u32) -> Option<DecodedAvatar> {
    if bytes.is_empty() || target_dim == 0 || target_dim > 256 {
        return None;
    }
    let dyn_img = image::load_from_memory(bytes).ok()?;
    let source_width = dyn_img.width();
    let source_height = dyn_img.height();
    if source_width == 0 || source_height == 0 {
        return None;
    }

    // Center-crop to square before resizing so non-square icons never stretch.
    let side = source_width.min(source_height);
    let x_off = (source_width - side) / 2;
    let y_off = (source_height - side) / 2;
    let cropped = if source_width != source_height {
        dyn_img.crop_imm(x_off, y_off, side, side)
    } else {
        dyn_img
    };

    let resized = if side != target_dim {
        cropped.resize_exact(target_dim, target_dim, FilterType::Triangle)
    } else {
        cropped
    };

    let mut rgba = resized.to_rgba8().into_raw();
    apply_circular_aa_mask(&mut rgba, target_dim);

    Some(DecodedAvatar {
        width: target_dim,
        height: target_dim,
        source_width,
        source_height,
        rgba,
    })
}

fn apply_circular_aa_mask(rgba: &mut [u8], dim: u32) {
    let n = dim as usize;
    let center = (dim as f32) * 0.5;
    let radius = center - 0.75;
    let feather = 1.25_f32;

    for y in 0..n {
        let dy = (y as f32 + 0.5) - center;
        for x in 0..n {
            let dx = (x as f32 + 0.5) - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let alpha_idx = (y * n + x) * 4 + 3;
            if dist >= radius + feather * 0.5 {
                rgba[alpha_idx] = 0;
            } else if dist > radius - feather * 0.5 {
                let t = ((radius + feather * 0.5 - dist) / feather).clamp(0.0, 1.0);
                // Smoothstep curve for silky anti-aliased edge
                let smooth = t * t * (3.0 - 2.0 * t);
                let orig = f32::from(rgba[alpha_idx]);
                rgba[alpha_idx] = (orig * smooth).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

fn sd_rounded_box(px: f32, py: f32, half: f32, radius: f32) -> f32 {
    let qx = px.abs() - (half - radius);
    let qy = py.abs() - (half - radius);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

fn dist_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let vx = bx - ax;
    let vy = by - ay;
    let wx = px - ax;
    let wy = py - ay;
    let t = ((wx * vx + wy * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
    (px - (ax + t * vx)).hypot(py - (ay + t * vy))
}

/// Generates Icon 09 (Minimalist ARAM Sharp A) as a 128x128 4x4 supersampled RGBA
/// window icon matching `assets/icon.svg`, `assets/icon.png`, and `assets/app.ico`.
pub fn generate_app_icon_rgba() -> (u32, u32, Vec<u8>) {
    const DIM: u32 = 128;
    const AA: u32 = 4;
    const BG_FILL: (f32, f32, f32) = (37.0, 37.0, 35.0); // #252523 warm charcoal
    const BG_STROKE: (f32, f32, f32) = (70.0, 69.0, 64.0); // #464540 warm hairline border
    const A_COLOR: (f32, f32, f32) = (242.0, 240.0, 234.0); // #F2F0EA ivory white
    const BAR_COLOR: (f32, f32, f32) = (217.0, 119.0, 87.0); // #D97757 terracotta beam

    let n = DIM as usize;
    let mut rgba = vec![0u8; n * n * 4];
    let scale = 128.0_f32 / (DIM as f32);
    let inv_aa = 1.0_f32 / (AA as f32);
    let inv_samples = 1.0_f32 / ((AA * AA) as f32);
    let half_stroke = (0.6_f32 * scale).max(1.0);

    for y in 0..n {
        for x in 0..n {
            let mut acc_r = 0.0_f32;
            let mut acc_g = 0.0_f32;
            let mut acc_b = 0.0_f32;
            let mut acc_a = 0.0_f32;

            for sy in 0..AA {
                let cy = (y as f32 + (sy as f32 + 0.5) * inv_aa) * scale;
                let py = cy - 64.0;
                for sx in 0..AA {
                    let cx = (x as f32 + (sx as f32 + 0.5) * inv_aa) * scale;
                    let px = cx - 64.0;

                    let sd_rect = sd_rounded_box(px, py, 62.0, 28.0);
                    if sd_rect > 1.0 {
                        continue;
                    }

                    let (mut r, mut g, mut b) = if sd_rect >= 1.0 - 2.0 * half_stroke {
                        BG_STROKE
                    } else {
                        BG_FILL
                    };

                    let d_bar = dist_segment(cx, cy, 44.0, 74.0, 84.0, 74.0) - 4.5;
                    if d_bar <= 0.0 {
                        (r, g, b) = BAR_COLOR;
                    } else {
                        let d_left = dist_segment(cx, cy, 32.0, 98.0, 64.0, 26.0);
                        let d_right = dist_segment(cx, cy, 64.0, 26.0, 96.0, 98.0);
                        if d_left.min(d_right) - 5.0 <= 0.0 {
                            (r, g, b) = A_COLOR;
                        }
                    }

                    acc_r += r;
                    acc_g += g;
                    acc_b += b;
                    acc_a += 1.0;
                }
            }

            if acc_a > 0.0 {
                let idx = (y * n + x) * 4;
                rgba[idx] = (acc_r / acc_a).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = (acc_g / acc_a).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = (acc_b / acc_a).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 3] = (acc_a * inv_samples * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    (DIM, DIM, rgba)
}

pub struct AvatarCache {
    max_entries: usize,
    entries: HashMap<AvatarKey, DecodedAvatar>,
    order: VecDeque<AvatarKey>,
    failed: HashSet<AvatarKey>,
}

impl Default for AvatarCache {
    fn default() -> Self {
        Self::new(64)
    }
}

impl AvatarCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            entries: HashMap::new(),
            order: VecDeque::new(),
            failed: HashSet::new(),
        }
    }

    pub fn get(&self, key: AvatarKey) -> Option<&DecodedAvatar> {
        self.entries.get(&key)
    }

    pub fn contains(&self, key: AvatarKey) -> bool {
        self.entries.contains_key(&key)
    }

    pub fn is_failed(&self, key: AvatarKey) -> bool {
        self.failed.contains(&key)
    }

    pub fn mark_failed(&mut self, key: AvatarKey) {
        if self.failed.len() >= self.max_entries * 2 {
            self.failed.clear();
        }
        self.failed.insert(key);
    }

    pub fn insert(&mut self, key: AvatarKey, avatar: DecodedAvatar) {
        self.failed.remove(&key);
        if let std::collections::hash_map::Entry::Occupied(mut e) = self.entries.entry(key) {
            e.insert(avatar);
            return;
        }
        while self.entries.len() >= self.max_entries {
            if let Some(evicted) = self.order.pop_front() {
                self.entries.remove(&evicted);
            } else {
                break;
            }
        }
        self.order.push_back(key);
        self.entries.insert(key, avatar);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn estimated_bytes(&self) -> usize {
        self.entries.values().map(DecodedAvatar::byte_len).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, ImageFormat, Rgba};
    use std::io::Cursor;

    fn make_test_png(w: u32, h: u32) -> Vec<u8> {
        let img = ImageBuffer::from_fn(w, h, |x, y| {
            Rgba([(x % 255) as u8, (y % 255) as u8, 200, 255])
        });
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    #[test]
    fn decode_resizes_and_masks_circle_cleanly() {
        let png = make_test_png(128, 128);
        let decoded = decode_circular_avatar(&png, 96).unwrap();
        assert_eq!((decoded.width, decoded.height), (96, 96));
        assert_eq!((decoded.source_width, decoded.source_height), (128, 128));
        assert_eq!(decoded.rgba.len(), 96 * 96 * 4);
        // Corner pixel must be fully transparent due to circular mask
        assert_eq!(decoded.rgba[3], 0);
        // Center pixel must remain opaque
        let center_idx = (48 * 96 + 48) * 4 + 3;
        assert_eq!(decoded.rgba[center_idx], 255);
    }

    #[test]
    fn decode_rejects_corrupt_or_empty_bytes() {
        assert!(decode_circular_avatar(&[], 96).is_none());
        assert!(decode_circular_avatar(b"not-an-image", 96).is_none());
    }

    #[test]
    fn cache_evicts_oldest_and_respects_bound() {
        let mut cache = AvatarCache::new(2);
        let png = make_test_png(32, 32);
        let a = decode_circular_avatar(&png, 48).unwrap();
        cache.insert(AvatarKey::Summoner(1), a.clone());
        cache.insert(AvatarKey::Summoner(2), a.clone());
        assert_eq!(cache.len(), 2);
        cache.insert(AvatarKey::Champion(99), a);
        assert_eq!(cache.len(), 2);
        assert!(!cache.contains(AvatarKey::Summoner(1)));
        assert!(cache.contains(AvatarKey::Summoner(2)));
        assert!(cache.contains(AvatarKey::Champion(99)));
        assert_eq!(cache.estimated_bytes(), 2 * 48 * 48 * 4);
    }

    #[test]
    fn app_icon_generates_valid_rgba() {
        let (w, h, rgba) = generate_app_icon_rgba();
        assert_eq!((w, h), (128, 128));
        assert_eq!(rgba.len(), 128 * 128 * 4);
        // Corners outside rounded square are transparent
        assert_eq!(rgba[3], 0);
        // Apex of ivory A at (64, 26) is opaque ivory #F2F0EA
        let apex = (26 * 128 + 64) * 4;
        assert_eq!(&rgba[apex..apex + 4], &[242, 240, 234, 255]);
        // Center of terracotta crossbar at (64, 74) is opaque #D97757
        let bar = (74 * 128 + 64) * 4;
        assert_eq!(&rgba[bar..bar + 4], &[217, 119, 87, 255]);
        // Interior warm charcoal background at (64, 52) is opaque #252523
        let bg = (52 * 128 + 64) * 4;
        assert_eq!(&rgba[bg..bg + 4], &[37, 37, 35, 255]);
    }

    #[test]
    fn decode_backdrop_scales_down_and_preserves_aspect() {
        let large_png = make_test_png(1920, 1080);
        let scaled = decode_profile_backdrop(&large_png, 1280, Some("星之守护者".into())).unwrap();
        assert_eq!((scaled.source_width, scaled.source_height), (1920, 1080));
        assert_eq!((scaled.width, scaled.height), (1280, 720));
        assert_eq!(scaled.rgba.len(), 1280 * 720 * 4);
        assert_eq!(scaled.skin_name.as_deref(), Some("星之守护者"));

        let small_png = make_test_png(800, 450);
        let unscaled = decode_profile_backdrop(&small_png, 1280, None).unwrap();
        assert_eq!((unscaled.width, unscaled.height), (800, 450));

        assert!(decode_profile_backdrop(&[], 1280, None).is_none());
        assert!(decode_profile_backdrop(b"corrupt", 1280, None).is_none());
    }
}
