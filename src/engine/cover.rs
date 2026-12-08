//! Cover-Scan zerlegen: Ein gescanntes, aufgeklapptes DVD-Cover (Rückseite | Rücken |
//! Vorderseite) wird gerade gedreht, vom weißen Scannerrand befreit und in Vorder- und
//! Rückseite geteilt. Beide Seiten werden auf eine feste Breite gebracht und neben dem
//! Scan gespeichert: „Name_a.jpg“ (vorn) und „Name_b.jpg“ (hinten).

use std::path::{Path, PathBuf};

use image::imageops::{self, FilterType};
use image::{GrayImage, RgbImage};

/// Breite der gespeicherten Seiten in Pixeln.
pub const OUT_WIDTH: u32 = 1000;

/// Ein DVD-Cover misst 273 × 183 mm, der Rücken etwa 14 mm (Slim-Hüllen weniger).
const SPINE_SHARE: f32 = 14.0 / 273.0;

/// Aufteilung eines Scans. Alle Angaben beziehen sich auf den gedrehten Scan (liegend:
/// Rückseite links, Vorderseite rechts) und sind Anteile von Breite bzw. Höhe (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverLayout {
    /// Viertelumdrehungen im Uhrzeigersinn (0..=3)
    pub turn: u8,
    /// Cover ohne Scannerrand: links, oben, rechts, unten
    pub crop: [f32; 4],
    /// Rücken: linke und rechte Kante
    pub spine: (f32, f32),
}

/// Ausschnitte von Rück- und Vorderseite im gedrehten Scan: links, oben, rechts, unten
/// als Anteile von Breite bzw. Höhe (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverRects {
    pub back: [f32; 4],
    pub front: [f32; 4],
}

impl CoverLayout {
    /// Rahmen aus der Erkennung. Mit `remove_spine` endet die Rückseite an der linken und
    /// beginnt die Vorderseite an der rechten Rückenkante, sonst stoßen beide in der Mitte
    /// des Rückens aneinander.
    pub fn rects(&self, remove_spine: bool) -> CoverRects {
        let [l, t, r, b] = self.crop;
        let (mut a, mut z) = self.spine;
        if !remove_spine {
            a = (a + z) / 2.0;
            z = a;
        }
        CoverRects { back: [l, t, a, b], front: [z, t, r, b] }
    }
}

/// Scan in voller Größe und eine kleine Arbeitskopie (für Erkennung und Vorschau).
pub struct CoverScan {
    pub full: RgbImage,
    pub small: RgbImage,
}

impl CoverScan {
    pub fn load(path: &Path) -> Result<Self, String> {
        let img = image::open(path).map_err(|e| format!("{}: {e}", path.display()))?.to_rgb8();
        Ok(Self::from_image(img))
    }

    pub fn from_image(full: RgbImage) -> Self {
        let (w, h) = full.dimensions();
        let scale = 1200.0 / w.max(h) as f32;
        let small = if scale < 1.0 {
            imageops::resize(&full, ((w as f32 * scale).round() as u32).max(1), ((h as f32 * scale).round() as u32).max(1), FilterType::Triangle)
        } else {
            full.clone()
        };
        Self { full, small }
    }

    /// Kleine Arbeitskopie in der Lage `turn`.
    pub fn small_turned(&self, turn: u8) -> RgbImage {
        rotate(&self.small, turn)
    }

    /// Vorschlag: liegend drehen (hochkant gescannt: im Uhrzeigersinn), Rand und Rücken suchen.
    pub fn detect(&self) -> CoverLayout {
        let (w, h) = self.small.dimensions();
        self.detect_turned(if h > w { 1 } else { 0 })
    }

    /// Rand und Rücken für eine vorgegebene Lage suchen.
    pub fn detect_turned(&self, turn: u8) -> CoverLayout {
        let img = self.small_turned(turn % 4);
        let crop = find_crop(&img);
        let spine = find_spine(&img, crop);
        CoverLayout { turn: turn % 4, crop, spine }
    }

    /// Vorder- und Rückseite in voller Auflösung, auf `width` Pixel Breite gebracht.
    /// Mit `remove_spine` fällt der Rücken weg, sonst wird in seiner Mitte geteilt
    /// (jede Seite behält ihre Hälfte).
    pub fn split(&self, layout: &CoverLayout, width: u32, remove_spine: bool) -> (RgbImage, RgbImage) {
        self.cut(layout.turn, &layout.rects(remove_spine), width)
    }

    /// Größe des Scans in voller Auflösung, in der Lage `turn`.
    pub fn turned_size(&self, turn: u8) -> (u32, u32) {
        let (w, h) = self.full.dimensions();
        if turn % 2 == 1 {
            (h, w)
        } else {
            (w, h)
        }
    }

    /// Vorder- und Rückseite aus frei gesetzten Rahmen, auf `width` Pixel Breite gebracht.
    pub fn cut(&self, turn: u8, rects: &CoverRects, width: u32) -> (RgbImage, RgbImage) {
        let img = rotate(&self.full, turn);
        let (w, h) = img.dimensions();
        let px = |f: f32, n: u32| ((f.clamp(0.0, 1.0) * n as f32).round() as u32).min(n);
        let part = |r: [f32; 4]| -> RgbImage {
            let (x0, y0) = (px(r[0], w).min(w - 1), px(r[1], h).min(h - 1));
            let cw = px(r[2], w).saturating_sub(x0).max(1);
            let ch = px(r[3], h).saturating_sub(y0).max(1);
            let piece = imageops::crop_imm(&img, x0, y0, cw, ch).to_image();
            let nh = ((ch as f64 * width as f64 / cw as f64).round() as u32).max(1);
            imageops::resize(&piece, width, nh, FilterType::Lanczos3)
        };
        (part(rects.front), part(rects.back))
    }
}

/// Dreht um `turn` Viertel im Uhrzeigersinn.
fn rotate(img: &RgbImage, turn: u8) -> RgbImage {
    match turn % 4 {
        1 => imageops::rotate90(img),
        2 => imageops::rotate180(img),
        3 => imageops::rotate270(img),
        _ => img.clone(),
    }
}

/// Wo die gespeicherten Seiten landen: neben dem Scan, mit „_a“ (vorn) und „_b“ (hinten).
pub fn output_paths(scan: &Path) -> (PathBuf, PathBuf) {
    let stem = scan.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Cover".into());
    let dir = scan.parent().map(Path::to_path_buf).unwrap_or_default();
    (dir.join(format!("{stem}_a.jpg")), dir.join(format!("{stem}_b.jpg")))
}

/// Zerlegt und speichert; liefert die Pfade (vorn, hinten).
pub fn save(scan: &CoverScan, turn: u8, rects: &CoverRects, src: &Path) -> Result<(PathBuf, PathBuf), String> {
    let (front, back) = scan.cut(turn, rects, OUT_WIDTH);
    let (pa, pb) = output_paths(src);
    write_jpeg(&front, &pa)?;
    write_jpeg(&back, &pb)?;
    Ok((pa, pb))
}

fn write_jpeg(img: &RgbImage, path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut w = std::io::BufWriter::new(file);
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, 92).encode_image(img).map_err(|e| format!("{}: {e}", path.display()))
}

fn gray(img: &RgbImage) -> GrayImage {
    image::DynamicImage::ImageRgb8(img.clone()).to_luma8()
}

/// Scannerrand: Zeilen und Spalten am Rand, die fast weiß und fast einfarbig sind.
fn find_crop(img: &RgbImage) -> [f32; 4] {
    let g = gray(img);
    let (w, h) = g.dimensions();
    if w < 8 || h < 8 {
        return [0.0, 0.0, 1.0, 1.0];
    }
    let blank = |vals: &mut dyn Iterator<Item = u8>| -> bool {
        let (mut n, mut sum, mut low) = (0u32, 0u64, 0u32);
        for v in vals {
            n += 1;
            sum += u64::from(v);
            if v < 200 {
                low += 1;
            }
        }
        n > 0 && sum / u64::from(n) > 225 && low * 50 < n
    };
    let col = |x: u32| blank(&mut (0..h).map(|y| g.get_pixel(x, y)[0]));
    let row = |y: u32| blank(&mut (0..w).map(|x| g.get_pixel(x, y)[0]));
    // Höchstens ein Drittel je Seite abschneiden
    let mut l = 0;
    while l < w / 3 && col(l) {
        l += 1;
    }
    let mut r = w;
    while r > w - w / 3 && col(r - 1) {
        r -= 1;
    }
    let mut t = 0;
    while t < h / 3 && row(t) {
        t += 1;
    }
    let mut b = h;
    while b > h - h / 3 && row(b - 1) {
        b -= 1;
    }
    [l as f32 / w as f32, t as f32 / h as f32, r as f32 / w as f32, b as f32 / h as f32]
}

/// Rücken: zwei senkrechte Kanten nahe der Mitte des Covers, 2 bis 8 % der Breite
/// auseinander. Ohne deutliche Kanten: nach Maß (Mitte, Rücken 14 von 273 mm).
fn find_spine(img: &RgbImage, crop: [f32; 4]) -> (f32, f32) {
    let (w, h) = img.dimensions();
    let x0 = (crop[0] * w as f32) as u32;
    let x1 = ((crop[2] * w as f32) as u32).min(w);
    let y0 = (crop[1] * h as f32) as u32;
    let y1 = ((crop[3] * h as f32) as u32).min(h);
    let cw = x1.saturating_sub(x0);
    let fallback = {
        let mid = (crop[0] + crop[2]) / 2.0;
        let half = (crop[2] - crop[0]) * SPINE_SHARE / 2.0;
        (mid - half, mid + half)
    };
    if cw < 40 || y1 <= y0 + 8 {
        return fallback;
    }
    // Kantenstärke je Spalte: Anteil der Zeilen mit deutlichem Farbsprung zur Nachbarspalte.
    // Ein Anteil (statt einer Summe) bevorzugt Kanten, die über die ganze Höhe gehen.
    let edge: Vec<f32> = (0..w)
        .map(|x| {
            if x <= x0 || x >= x1 {
                return 0.0;
            }
            let mut hits = 0u32;
            for y in y0..y1 {
                let (a, b) = (img.get_pixel(x - 1, y), img.get_pixel(x, y));
                let d: i32 = (0..3).map(|c| (i32::from(a[c]) - i32::from(b[c])).abs()).sum();
                if d > 60 {
                    hits += 1;
                }
            }
            hits as f32 / (y1 - y0) as f32
        })
        .collect();
    // Glätten über ±1 Spalte (Kanten liegen beim Verkleinern oft zwischen zwei Spalten)
    let score = |x: u32| -> f32 {
        let i = x as usize;
        edge[i] + 0.5 * edge.get(i.wrapping_sub(1)).copied().unwrap_or(0.0) + 0.5 * edge.get(i + 1).copied().unwrap_or(0.0)
    };
    let at = |f: f32| x0 + (f * cw as f32) as u32;
    let (min_w, max_w) = ((cw as f32 * 0.02) as u32, (cw as f32 * 0.08) as u32);
    let mut best = (0.0f32, 0u32, 0u32);
    for a in at(0.40)..at(0.52) {
        for b in (a + min_w.max(2))..=(a + max_w).min(at(0.60)) {
            // Mitte des Rückens nahe der Mitte des Covers
            let centre = ((a + b) as f32 / 2.0 - x0 as f32) / cw as f32;
            if (centre - 0.5).abs() > 0.06 {
                continue;
            }
            let s = score(a).min(score(b));
            if s > best.0 {
                best = (s, a, b);
            }
        }
    }
    if best.0 < 0.25 {
        return fallback;
    }
    (best.1 as f32 / w as f32, best.2 as f32 / w as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    /// Liegendes Cover 546 × 366 (2 px = 1 mm), Rücken 28 px in der Mitte, mit Rand.
    fn sample() -> RgbImage {
        let (w, h) = (546 + 40, 366 + 30);
        RgbImage::from_fn(w, h, |x, y| {
            if x < 20 || x >= 566 || y < 15 || y >= 381 {
                return Rgb([250, 250, 250]);
            }
            let cx = x - 20;
            if (259..287).contains(&cx) {
                Rgb([200, 30, 30]) // Rücken
            } else if cx < 259 {
                Rgb([((cx * 7 + y * 3) % 90) as u8 + 20, 60, 120]) // Rückseite
            } else {
                Rgb([40, ((cx * 5 + y) % 80) as u8 + 90, 50]) // Vorderseite
            }
        })
    }

    #[test]
    fn finds_border_and_spine() {
        let scan = CoverScan::from_image(sample());
        let l = scan.detect();
        assert_eq!(l.turn, 0);
        let w = 586.0;
        assert!((l.crop[0] * w - 20.0).abs() <= 1.0 && (l.crop[2] * w - 566.0).abs() <= 1.0, "{l:?}");
        assert!((l.spine.0 * w - 279.0).abs() <= 2.0 && (l.spine.1 * w - 307.0).abs() <= 2.0, "{l:?}");
    }

    #[test]
    fn portrait_scan_is_turned_clockwise() {
        // Hochkant gescannt wie üblich: Vorderseite oben (gegen den Uhrzeigersinn gedreht)
        let scan = CoverScan::from_image(imageops::rotate270(&sample()));
        let l = scan.detect();
        assert_eq!(l.turn, 1);
        let (front, back) = scan.split(&l, 100, true);
        assert_eq!(front.width(), 100);
        // Vorderseite grünlich, Rückseite bläulich
        let avg = |img: &RgbImage, c: usize| img.pixels().map(|p| u64::from(p[c])).sum::<u64>() / u64::from(img.width() * img.height());
        assert!(avg(&front, 1) > avg(&front, 2), "vorn grün");
        assert!(avg(&back, 2) > avg(&back, 1), "hinten blau");
        // Seitenverhältnis einer Seite (259 × 366) bleibt
        let ratio = front.height() as f32 / front.width() as f32;
        assert!((ratio - 366.0 / 259.0).abs() < 0.03, "{ratio}");
        assert!(back.pixels().all(|p| p[0] < 150), "kein Rücken in der Rückseite");
    }

    #[test]
    fn spine_can_be_kept() {
        let scan = CoverScan::from_image(sample());
        let l = scan.detect();
        let (front, back) = scan.split(&l, 100, false);
        // Jede Seite behält die Hälfte des Rückens: 259 + 14 = 273 von 366 Höhe
        let ratio = front.height() as f32 / front.width() as f32;
        assert!((ratio - 366.0 / 273.0).abs() < 0.03, "{ratio}");
        let red = |img: &RgbImage, x: u32| {
            let p = img.get_pixel(x, img.height() / 2);
            p[0] > 150 && p[1] < 80
        };
        assert!(red(&back, 98), "Rücken am rechten Rand der Rückseite");
        assert!(red(&front, 1), "Rücken am linken Rand der Vorderseite");
    }

    #[test]
    fn free_rects_are_cut() {
        let scan = CoverScan::from_image(sample());
        let (w, h) = (586.0, 396.0);
        // Vorderseite: 200 × 100 px, Rückseite: 100 × 200 px
        let rects = CoverRects { back: [30.0 / w, 20.0 / h, 130.0 / w, 220.0 / h], front: [320.0 / w, 20.0 / h, 520.0 / w, 120.0 / h] };
        let (front, back) = scan.cut(0, &rects, 100);
        assert_eq!((front.width(), front.height()), (100, 50));
        assert_eq!((back.width(), back.height()), (100, 200));
        assert!(back.pixels().all(|p| p[2] > p[1]), "hinten blau");
    }

    #[test]
    fn names_get_suffixes() {
        let (a, b) = output_paths(Path::new("F:/Scans/Film.jpeg"));
        assert_eq!(a, Path::new("F:/Scans/Film_a.jpg"));
        assert_eq!(b, Path::new("F:/Scans/Film_b.jpg"));
    }
}
