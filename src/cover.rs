//! The cover of a song: the one in its file, one beside it, one that was found online, or one that is drawn from its name. The drawn
//! ones look the same every time, and those of one artist belong together.
use lofty::{file::TaggedFileExt, picture::PictureType};
use std::{fs, path::Path, sync::Arc};

#[derive(Clone)]
pub struct Art {
    pub mime: &'static str,
    pub bytes: Arc<Vec<u8>>,
}
impl Art {
    /// `None` unless it is a picture everybody can show.
    pub fn new(bytes: Vec<u8>) -> Option<Art> {
        let mime = match bytes.as_slice() {
            [0xff, 0xd8, 0xff, ..] => "image/jpeg",
            [0x89, b'P', b'N', b'G', ..] => "image/png",
            [b'B', b'M', ..] => "image/bmp",
            _ => return None,
        };
        (bytes.len() <= MOST).then(|| Art { mime, bytes: Arc::new(bytes) })
    }
}
const MOST: usize = 12 * 1024 * 1024;
const BESIDE: [&str; 3] = ["cover", "folder", "front"];

/// The one that came with the song.
pub fn own(path: &Path) -> Option<Art> {
    inside(path).or_else(|| beside(path))
}
pub fn drawn_for(path: &Path) -> Art {
    let (title, artist) = crate::remote::names(path);
    drawn(&title, &artist)
}
fn inside(path: &Path) -> Option<Art> {
    let file = lofty::read_from_path(path).ok()?;
    let all = || file.tags().iter().flat_map(|t| t.pictures());
    let p = all().find(|p| p.pic_type() == PictureType::CoverFront).or_else(|| all().next())?;
    Art::new(p.data().to_vec())
}
fn beside(path: &Path) -> Option<Art> {
    let dir = path.parent()?;
    BESIDE
        .iter()
        .flat_map(|n| ["jpg", "jpeg", "png"].map(|e| dir.join(format!("{n}.{e}"))))
        .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() <= MOST as u64))
        .and_then(|p| Art::new(fs::read(p).ok()?))
}

const SIDE: usize = 256;
type Rgb = [f32; 3];
/// Numbers from 0 to 1 that depend on the words only.
struct Dice(u64);
impl Dice {
    fn new(a: &str, b: &str) -> Dice {
        Dice(u64::from_str_radix(&crate::name::key(a, b), 16).unwrap_or(1) | 1)
    }
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32 / (1u64 << 24) as f32
    }
    fn between(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.roll()
    }
}
fn hsl(h: f32, s: f32, l: f32) -> Rgb {
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n| {
        let k = (n + h.rem_euclid(1.0) * 12.0) % 12.0;
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    })
}
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
/// 1 inside, 0 outside, soft for a pixel between them.
fn cover(d: f32) -> f32 {
    (0.5 - d * SIDE as f32).clamp(0.0, 1.0)
}

fn drawn(title: &str, artist: &str) -> Art {
    let mut own = Dice::new(title, artist);
    // Songs without an artist have nobody to share their colours with.
    let mut theirs = if artist.is_empty() { Dice::new(title, "colours") } else { Dice::new(artist, "colours") };
    let hue = theirs.roll() + own.between(-0.05, 0.05);
    let away = [0.09, 0.42, 0.5, 0.58][(theirs.roll() * 4.0) as usize % 4];
    let (dark, base) = (hsl(hue, 0.62, 0.17), hsl(hue + 0.04, 0.58, 0.42));
    let (warm, pale) = (hsl(hue + away, 0.82, 0.62), hsl(hue + away + 0.05, 0.75, 0.84));
    let kind = (own.roll() * 5.0) as usize % 5;
    let lean = own.between(0.0, std::f32::consts::TAU);
    let (sin, cos) = lean.sin_cos();
    let v: [f32; 8] = std::array::from_fn(|_| own.roll());
    let at = |x: f32, y: f32| -> Rgb {
        // From -1 to 1, turned.
        let (u, w) = (x * cos - y * sin, x * sin + y * cos);
        let ground = mix(dark, base, 0.5 + w * 0.55);
        match kind {
            // A sun behind hills.
            0 => {
                let r = 0.42 + v[0] * 0.18;
                let mut c = mix(ground, mix(warm, pale, 0.5 - w), cover((x - 0.3 + v[1] * 0.6).hypot(y + 0.28) - r));
                for i in 0..3 {
                    let i = i as f32;
                    let hill = 0.12 + i * 0.26 + 0.11 * (x * (2.2 + v[2] * 2.0) + v[3] * 6.0 + i * 1.9).sin();
                    c = mix(c, mix(base, dark, 0.35 + i * 0.3), cover(hill - y));
                }
                c
            }
            // Rings around a point off the middle.
            1 => {
                let d = (x - 0.5 + v[0]).hypot(y - 0.5 + v[1]);
                let n = 3.0 + (v[2] * 3.0).floor();
                let band = (d * n).fract();
                let on = cover((band - 0.5).abs() / n - 0.25 / n);
                mix(ground, mix(warm, pale, d * 0.6), on * (1.0 - d * 0.42).max(0.12))
            }
            // Slanted bands, each another width.
            2 => {
                let mut c = ground;
                for i in 0..4 {
                    let mid = -0.8 + i as f32 * 0.5 + (v[i] - 0.5) * 0.3;
                    c = mix(c, mix(warm, if i % 2 == 0 { pale } else { base }, v[i + 4]), cover((u - mid).abs() - 0.04 - v[7 - i] * 0.13));
                }
                c
            }
            // Two discs that share a part.
            3 => {
                let (a, b) = (cover((u + 0.28).hypot(w) - 0.42 - v[0] * 0.12), cover((u - 0.3).hypot(w + 0.08) - 0.34 - v[1] * 0.14));
                let c = mix(mix(ground, warm, a), mix(base, pale, 0.3), b * (1.0 - a));
                mix(c, pale, a * b)
            }
            // Soft lights.
            _ => {
                let glow = |i: usize, r: f32| {
                    let d = (x - v[i] * 1.6 + 0.8).hypot(y - v[i + 1] * 1.6 + 0.8) / r;
                    (-d * d).exp()
                };
                mix(mix(mix(ground, warm, glow(0, 0.75)), pale, glow(2, 0.45)), dark, glow(4, 0.6) * 0.7)
            }
        }
    };
    let size = SIDE * SIDE * 3;
    let mut out = Vec::with_capacity(54 + size);
    // The simplest picture file there is; rows go from the bottom up.
    out.extend(b"BM");
    out.extend((54 + size as u32).to_le_bytes());
    for n in [0u32, 54, 40, SIDE as u32, SIDE as u32, 1 | 24 << 16, 0, size as u32, 2835, 2835, 0, 0] {
        out.extend(n.to_le_bytes());
    }
    for y in (0..SIDE).rev() {
        for x in 0..SIDE {
            let to = |v: usize| (v as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0;
            let [r, g, b] = at(to(x), to(y)).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            out.extend([b, g, r]);
        }
    }
    Art { mime: "image/bmp", bytes: Arc::new(out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_song_has_a_cover_of_its_own() {
        let a = drawn("A Song", "Somebody");
        assert_eq!(a.bytes, drawn("A Song", "Somebody").bytes);
        assert_ne!(a.bytes, drawn("Another", "Somebody").bytes);
        assert_eq!(a.bytes.len(), 54 + SIDE * SIDE * 3);
        for n in 0..40 {
            assert!(Art::new(drawn(&n.to_string(), "").bytes.to_vec()).is_some());
        }
    }
    #[test]
    fn what_is_in_the_file_comes_first() {
        let dir = std::env::temp_dir().join(format!("rusty-cover-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let song = dir.join("Somebody - A Song.mp3");
        // An ID3 tag with one picture, and a few silent frames.
        let jpeg = [0xff, 0xd8, 0xff, 0xe0, 7, 7, 7];
        let mut pic = b"\0image/jpeg\0\x03\0".to_vec();
        pic.extend(jpeg);
        let mut frame = b"APIC".to_vec();
        frame.extend((pic.len() as u32).to_be_bytes());
        frame.extend([0, 0]);
        frame.extend(pic);
        let mut sound = vec![];
        for _ in 0..8 {
            sound.extend([0xff, 0xfb, 0x90, 0x00]);
            sound.extend([0; 413]);
        }
        fs::write(&song, &sound).unwrap();
        assert!(own(&song).is_none());
        assert_eq!(drawn_for(&song).mime, "image/bmp");
        fs::write(dir.join("cover.png"), b"\x89PNG....").unwrap();
        assert_eq!(own(&song).unwrap().mime, "image/png");
        let mut file = b"ID3\x03\0\0\0\0\0".to_vec();
        file.push(frame.len() as u8);
        file.extend(frame);
        file.extend(&sound);
        fs::write(&song, file).unwrap();
        assert_eq!(*own(&song).unwrap().bytes, jpeg);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn nonsense_is_not_a_picture() {
        assert!(Art::new(b"<svg>".to_vec()).is_none() && Art::new(vec![]).is_none());
    }
}
