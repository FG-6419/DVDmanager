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

/// Größte Neigung, die sich ausgleichen lässt (Hundertstelgrad).
pub const TILT_MAX: i16 = 500;

/// Lage eines Scans: Viertelumdrehungen und feine Neigung.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pose {
    /// Viertelumdrehungen im Uhrzeigersinn (0..=3)
    pub turn: u8,
    /// Danach noch um so viele Hundertstelgrad im Uhrzeigersinn drehen (schief aufgelegt)
    pub tilt: i16,
}

/// Aufteilung eines Scans. Alle Angaben beziehen sich auf den gedrehten Scan (liegend:
/// Rückseite links, Vorderseite rechts) und sind Anteile von Breite bzw. Höhe (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverLayout {
    pub pose: Pose,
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

    /// Kleine Arbeitskopie in der Lage `pose`.
    pub fn small_posed(&self, pose: Pose) -> RgbImage {
        straighten(rotate(&self.small, pose.turn), pose.tilt)
    }

    /// Vorschlag: liegend drehen (hochkant gescannt: im Uhrzeigersinn), Neigung ausgleichen,
    /// Rand und Rücken suchen.
    pub fn detect(&self) -> CoverLayout {
        let (w, h) = self.small.dimensions();
        self.detect_turned(if h > w { 1 } else { 0 })
    }

    /// Neigung, Rand und Rücken für vorgegebene Viertelumdrehungen suchen.
    pub fn detect_turned(&self, turn: u8) -> CoverLayout {
        let turn = turn % 4;
        let tilt = find_tilt(&rotate(&self.small, turn));
        self.detect_posed(Pose { turn, tilt })
    }

    /// Rand und Rücken für eine vorgegebene Lage suchen.
    pub fn detect_posed(&self, pose: Pose) -> CoverLayout {
        let img = self.small_posed(pose);
        let crop = find_crop(&img);
        let spine = find_spine(&img, crop);
        CoverLayout { pose, crop, spine }
    }

    /// Vorder- und Rückseite in voller Auflösung, auf `width` Pixel Breite gebracht.
    /// Mit `remove_spine` fällt der Rücken weg, sonst wird in seiner Mitte geteilt
    /// (jede Seite behält ihre Hälfte).
    pub fn split(&self, layout: &CoverLayout, width: u32, remove_spine: bool) -> (RgbImage, RgbImage) {
        self.cut(layout.pose, &layout.rects(remove_spine), width)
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
    pub fn cut(&self, pose: Pose, rects: &CoverRects, width: u32) -> (RgbImage, RgbImage) {
        let img = straighten(rotate(&self.full, pose.turn), pose.tilt);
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

/// Dreht um `tilt` Hundertstelgrad im Uhrzeigersinn um die Mitte. Die Größe bleibt; frei
/// werdende Ecken werden weiß wie der Scannerrand.
fn straighten(img: RgbImage, tilt: i16) -> RgbImage {
    if tilt == 0 {
        return img;
    }
    let (w, h) = img.dimensions();
    let (sin, cos) = (f64::from(tilt) / 100.0).to_radians().sin_cos();
    let (cx, cy) = (f64::from(w.saturating_sub(1)) / 2.0, f64::from(h.saturating_sub(1)) / 2.0);
    let src = img.as_raw();
    let stride = w as usize * 3;
    let mut out = RgbImage::from_pixel(w, h, image::Rgb([255, 255, 255]));
    for (y, row) in out.chunks_exact_mut(stride.max(1)).enumerate() {
        let dy = y as f64 - cy;
        for (x, px) in row.chunks_exact_mut(3).enumerate() {
            let dx = x as f64 - cx;
            let (sx, sy) = (dx * cos + dy * sin + cx, dy * cos - dx * sin + cy);
            if sx < 0.0 || sy < 0.0 || sx > f64::from(w - 1) || sy > f64::from(h - 1) {
                continue;
            }
            let (x0, y0) = (sx as usize, sy as usize);
            let (fx, fy) = ((sx - x0 as f64) as f32, (sy - y0 as f64) as f32);
            let right = if x0 + 1 < w as usize { 3 } else { 0 };
            let down = if y0 + 1 < h as usize { stride } else { 0 };
            let at = y0 * stride + x0 * 3;
            for c in 0..3 {
                let p = |o: usize| f32::from(src[at + o + c]);
                let top = p(0) + (p(right) - p(0)) * fx;
                let bottom = p(down) + (p(down + right) - p(down)) * fx;
                px[c] = (top + (bottom - top) * fy).round() as u8;
            }
        }
    }
    out
}

/// Neigung, die ein schief aufgelegtes Cover gerade rückt (Hundertstelgrad): Gesucht wird
/// der Winkel, bei dem sich die Kanten (Rand, Rücken, Schrift, Bilder) in möglichst wenigen
/// Spalten und Zeilen sammeln. 0, wenn das Cover gerade liegt oder nichts Eindeutiges da ist.
fn find_tilt(img: &RgbImage) -> i16 {
    let g = gray(img);
    let (w, h) = g.dimensions();
    if w < 100 || h < 100 {
        return 0;
    }
    // Kanten: Lage quer zur Kante und entlang der Kante, jeweils ab der Bildmitte
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let (mut upright, mut level) = (Vec::new(), Vec::new());
    for y in 1..h {
        for x in 1..w {
            let v = i32::from(g.get_pixel(x, y)[0]);
            let dx = (v - i32::from(g.get_pixel(x - 1, y)[0])).abs();
            let dy = (v - i32::from(g.get_pixel(x, y - 1)[0])).abs();
            if dx > 40 && dx > 2 * dy {
                upright.push((x as f32 - cx, y as f32 - cy));
            } else if dy > 40 && dy > 2 * dx {
                level.push((y as f32 - cy, -(x as f32 - cx)));
            }
        }
    }
    if upright.len() + level.len() < 500 {
        return 0;
    }
    let size = (w + h) as usize + 8;
    let mid = size as f32 / 2.0;
    let score = |tilt: i16| -> f64 {
        let (sin, cos) = (f32::from(tilt) / 100.0).to_radians().sin_cos();
        [&upright, &level]
            .into_iter()
            .map(|pts| {
                let mut bins = vec![0u32; size];
                for (across, along) in pts {
                    bins[((across * cos - along * sin + mid) as usize).min(size - 1)] += 1;
                }
                bins.iter().map(|n| f64::from(*n) * f64::from(*n)).sum::<f64>()
            })
            .sum()
    };
    let best_of = |list: &mut dyn Iterator<Item = i16>| list.map(|t| (score(t), t)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, 0));
    let coarse = best_of(&mut (-TILT_MAX..=TILT_MAX).step_by(10)).1;
    let (top, fine) = best_of(&mut (coarse - 10..=coarse + 10).step_by(2));
    // Unter einem Zehntelgrad oder ohne deutlichen Gewinn bleibt der Scan, wie er ist
    if fine.abs() < 10 || top < score(0) * 1.05 {
        return 0;
    }
    fine.clamp(-TILT_MAX, TILT_MAX)
}

/// Wo die gespeicherten Seiten landen: neben dem Scan, mit „_a“ (vorn) und „_b“ (hinten).
pub fn output_paths(scan: &Path) -> (PathBuf, PathBuf) {
    let stem = scan.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Cover".into());
    let dir = scan.parent().map(Path::to_path_buf).unwrap_or_default();
    (dir.join(format!("{stem}_a.jpg")), dir.join(format!("{stem}_b.jpg")))
}

/// Bildverbesserung: Helligkeit und Kontrast in Prozent (−50..50), Farbton in Grad
/// (−180..180), Sättigung in Prozent (−100..100, −100 = Graustufen), dazu auf Wunsch eine
/// automatische Tonwertkorrektur (dunkelster Ton wird Schwarz, hellster Weiß).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tone {
    pub brightness: i8,
    pub contrast: i8,
    pub hue: i16,
    pub saturation: i8,
    pub auto: bool,
}

impl Tone {
    /// Ändert nichts am Bild.
    pub fn is_neutral(&self) -> bool {
        self.brightness == 0 && self.contrast == 0 && !self.auto && !self.changes_colour()
    }

    /// Farbton oder Sättigung verstellt.
    pub fn changes_colour(&self) -> bool {
        self.hue != 0 || self.saturation != 0
    }

    /// Farbmatrix für Farbton-Drehung und Sättigung (wie die Filter „hueRotate“ und
    /// „saturate“ in SVG/CSS); die Helligkeit eines Bildpunkts bleibt dabei weitgehend gleich.
    pub fn colour_matrix(&self) -> [[f32; 3]; 3] {
        let s = 1.0 + f32::from(self.saturation) / 100.0;
        let sat = [
            [0.213 + 0.787 * s, 0.715 - 0.715 * s, 0.072 - 0.072 * s],
            [0.213 - 0.213 * s, 0.715 + 0.285 * s, 0.072 - 0.072 * s],
            [0.213 - 0.213 * s, 0.715 - 0.715 * s, 0.072 + 0.928 * s],
        ];
        let (sn, cs) = (f32::from(self.hue)).to_radians().sin_cos();
        let hue = [
            [0.213 + cs * 0.787 - sn * 0.213, 0.715 - cs * 0.715 - sn * 0.715, 0.072 - cs * 0.072 + sn * 0.928],
            [0.213 - cs * 0.213 + sn * 0.143, 0.715 + cs * 0.285 + sn * 0.140, 0.072 - cs * 0.072 - sn * 0.283],
            [0.213 - cs * 0.213 - sn * 0.787, 0.715 - cs * 0.715 + sn * 0.715, 0.072 + cs * 0.928 + sn * 0.072],
        ];
        let mut m = [[0.0f32; 3]; 3];
        for (r, row) in m.iter_mut().enumerate() {
            for (c, v) in row.iter_mut().enumerate() {
                *v = (0..3).map(|k| hue[r][k] * sat[k][c]).sum();
            }
        }
        m
    }

    /// Wendet die ganze Bildverbesserung an: erst Tonwerte (Automatik, Helligkeit,
    /// Kontrast), dann Farbton und Sättigung.
    pub fn apply(&self, img: &mut RgbImage, levels: (u8, u8)) {
        if self.is_neutral() {
            return;
        }
        if self.auto || self.brightness != 0 || self.contrast != 0 {
            apply_lut(img, &self.lut(levels));
        }
        if self.changes_colour() {
            let m = self.colour_matrix();
            for p in img.pixels_mut() {
                let [r, g, b] = [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])];
                for (c, row) in m.iter().enumerate() {
                    p[c] = (row[0] * r + row[1] * g + row[2] * b).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    /// Umrechnungstabelle für jeden Farbkanal. `levels` = Schwarz- und Weißpunkt der
    /// automatischen Korrektur (nur mit `auto`).
    pub fn lut(&self, levels: (u8, u8)) -> [u8; 256] {
        let (lo, hi) = if self.auto { (f32::from(levels.0), f32::from(levels.1)) } else { (0.0, 255.0) };
        let span = (hi - lo).max(1.0);
        let contrast = 1.0 + f32::from(self.contrast) / 100.0;
        let offset = f32::from(self.brightness) / 100.0 * 255.0;
        let mut lut = [0u8; 256];
        for (v, out) in lut.iter_mut().enumerate() {
            let x = (v as f32 - lo) / span * 255.0;
            let x = (x - 127.5) * contrast + 127.5 + offset;
            *out = x.round().clamp(0.0, 255.0) as u8;
        }
        lut
    }
}

/// Wendet die Tabelle auf alle Farbkanäle an.
pub fn apply_lut(img: &mut RgbImage, lut: &[u8; 256]) {
    for v in img.iter_mut() {
        *v = lut[usize::from(*v)];
    }
}

impl CoverScan {
    /// Schwarz- und Weißpunkt für die automatische Korrektur: die Helligkeit, unter bzw. über
    /// der 0,5 % der Bildpunkte in den beiden Rahmen liegen (Scannerrand bleibt außen vor).
    pub fn auto_levels(&self, pose: Pose, rects: &CoverRects) -> (u8, u8) {
        let img = self.small_posed(pose);
        let (w, h) = img.dimensions();
        let mut hist = [0u64; 256];
        for r in [rects.back, rects.front] {
            let x0 = ((r[0].clamp(0.0, 1.0) * w as f32) as u32).min(w);
            let x1 = ((r[2].clamp(0.0, 1.0) * w as f32) as u32).min(w);
            let y0 = ((r[1].clamp(0.0, 1.0) * h as f32) as u32).min(h);
            let y1 = ((r[3].clamp(0.0, 1.0) * h as f32) as u32).min(h);
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = img.get_pixel(x, y);
                    let l = (u32::from(p[0]) * 299 + u32::from(p[1]) * 587 + u32::from(p[2]) * 114) / 1000;
                    hist[l as usize] += 1;
                }
            }
        }
        let total: u64 = hist.iter().sum();
        if total == 0 {
            return (0, 255);
        }
        let cut = total / 200;
        let mut acc = 0;
        let lo = hist.iter().position(|&c| {
            acc += c;
            acc > cut
        });
        acc = 0;
        let hi = hist.iter().rposition(|&c| {
            acc += c;
            acc > cut
        });
        let (mut lo, mut hi) = (lo.unwrap_or(0) as i32, hi.unwrap_or(255) as i32);
        // Sehr flache Bilder nicht übermäßig aufblasen: mindestens 96 Stufen Abstand
        if hi - lo < 96 {
            let mid = (lo + hi) / 2;
            lo = (mid - 48).max(0);
            hi = (lo + 96).min(255);
        }
        (lo as u8, hi as u8)
    }
}

/// Zerlegt und speichert; liefert die Pfade (vorn, hinten).
pub fn save(scan: &CoverScan, pose: Pose, rects: &CoverRects, tone: Tone, src: &Path) -> Result<(PathBuf, PathBuf), String> {
    let (mut front, mut back) = scan.cut(pose, rects, OUT_WIDTH);
    if !tone.is_neutral() {
        let levels = if tone.auto { scan.auto_levels(pose, rects) } else { (0, 255) };
        tone.apply(&mut front, levels);
        tone.apply(&mut back, levels);
    }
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
        assert_eq!(l.pose, Pose::default());
        let w = 586.0;
        assert!((l.crop[0] * w - 20.0).abs() <= 1.0 && (l.crop[2] * w - 566.0).abs() <= 1.0, "{l:?}");
        assert!((l.spine.0 * w - 279.0).abs() <= 2.0 && (l.spine.1 * w - 307.0).abs() <= 2.0, "{l:?}");
    }

    #[test]
    fn portrait_scan_is_turned_clockwise() {
        // Hochkant gescannt wie üblich: Vorderseite oben (gegen den Uhrzeigersinn gedreht)
        let scan = CoverScan::from_image(imageops::rotate270(&sample()));
        let l = scan.detect();
        assert_eq!(l.pose, Pose { turn: 1, tilt: 0 });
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
    fn tilted_scan_is_straightened() {
        // Doppelt so groß, damit Zehntelgrade sichtbar werden
        let big = imageops::resize(&sample(), 1172, 792, FilterType::Nearest);
        for tilt in [130i16, -240] {
            let scan = CoverScan::from_image(straighten(big.clone(), tilt));
            let l = scan.detect();
            assert!((l.pose.tilt + tilt).abs() <= 10, "geneigt {tilt}, erkannt {}", l.pose.tilt);
            // Rand und Rücken liegen danach wieder wie beim geraden Scan
            assert!((l.crop[0] * 586.0 - 20.0).abs() <= 3.0 && (l.crop[2] * 586.0 - 566.0).abs() <= 3.0, "{l:?}");
            assert!((l.spine.0 * 586.0 - 279.0).abs() <= 3.0 && (l.spine.1 * 586.0 - 307.0).abs() <= 3.0, "{l:?}");
        }
    }

    #[test]
    fn free_rects_are_cut() {
        let scan = CoverScan::from_image(sample());
        let (w, h) = (586.0, 396.0);
        // Vorderseite: 200 × 100 px, Rückseite: 100 × 200 px
        let rects = CoverRects { back: [30.0 / w, 20.0 / h, 130.0 / w, 220.0 / h], front: [320.0 / w, 20.0 / h, 520.0 / w, 120.0 / h] };
        let (front, back) = scan.cut(Pose::default(), &rects, 100);
        assert_eq!((front.width(), front.height()), (100, 50));
        assert_eq!((back.width(), back.height()), (100, 200));
        assert!(back.pixels().all(|p| p[2] > p[1]), "hinten blau");
    }

    #[test]
    fn tone_table() {
        let neutral = Tone::default();
        assert!(neutral.is_neutral());
        assert!(neutral.lut((0, 255)).iter().enumerate().all(|(i, v)| usize::from(*v) == i));
        // Heller: alles nach oben, Weiß bleibt Weiß
        let lut = Tone { brightness: 20, ..Tone::default() }.lut((0, 255));
        assert_eq!(lut[0], 51);
        assert_eq!(lut[255], 255);
        // Mehr Kontrast: Dunkles dunkler, Helles heller, Mitte bleibt
        let lut = Tone { contrast: 50, ..Tone::default() }.lut((0, 255));
        assert!(lut[64] < 64 && lut[192] > 192 && (i32::from(lut[128]) - 128).abs() <= 1);
        // Automatik: Schwarzpunkt 40 → 0, Weißpunkt 200 → 255
        let lut = Tone { auto: true, ..Tone::default() }.lut((40, 200));
        assert_eq!((lut[40], lut[200], lut[20], lut[230]), (0, 255, 0, 255));
    }

    #[test]
    fn hue_and_saturation() {
        let px = |tone: Tone, rgb: [u8; 3]| {
            let mut img = RgbImage::from_pixel(1, 1, Rgb(rgb));
            tone.apply(&mut img, (0, 255));
            img.get_pixel(0, 0).0
        };
        // Grau bleibt Grau, egal wie gedreht oder gesättigt
        for t in [Tone { hue: 90, ..Tone::default() }, Tone { saturation: 80, ..Tone::default() }] {
            let g = px(t, [120, 120, 120]);
            assert!(g.iter().all(|v| v.abs_diff(120) <= 1), "{g:?}");
        }
        // Sättigung −100: Graustufen
        let g = px(Tone { saturation: -100, ..Tone::default() }, [200, 40, 40]);
        assert!(g[0].abs_diff(g[1]) <= 1 && g[1].abs_diff(g[2]) <= 1, "{g:?}");
        // Mehr Sättigung: Rot wird kräftiger
        let r = px(Tone { saturation: 50, ..Tone::default() }, [180, 90, 90]);
        assert!(r[0] > 180 && r[1] < 90, "{r:?}");
        // Farbton +120°: Rot wird grünlich, −120°: bläulich
        let g = px(Tone { hue: 120, ..Tone::default() }, [200, 30, 30]);
        assert!(g[1] > g[0] && g[1] > g[2], "{g:?}");
        let b = px(Tone { hue: -120, ..Tone::default() }, [200, 30, 30]);
        assert!(b[2] > b[0] && b[2] > b[1], "{b:?}");
    }

    #[test]
    fn auto_levels_find_black_and_white() {
        // Flauer Scan: Töne nur zwischen 60 und 190
        let img = RgbImage::from_fn(200, 100, |x, _| {
            let v = 60 + (x * 130 / 199) as u8;
            Rgb([v, v, v])
        });
        let scan = CoverScan::from_image(img);
        let rects = CoverRects { back: [0.0, 0.0, 0.5, 1.0], front: [0.5, 0.0, 1.0, 1.0] };
        let (lo, hi) = scan.auto_levels(Pose::default(), &rects);
        assert!((60..=62).contains(&lo) && (188..=190).contains(&hi), "{lo} {hi}");
    }

    #[test]
    fn names_get_suffixes() {
        let (a, b) = output_paths(Path::new("F:/Scans/Film.jpeg"));
        assert_eq!(a, Path::new("F:/Scans/Film_a.jpg"));
        assert_eq!(b, Path::new("F:/Scans/Film_b.jpg"));
    }
}
