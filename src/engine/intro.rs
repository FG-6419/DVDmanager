//! Vorspann für die MKV-Datei: zeigt das Titelbild einige Sekunden als Standbild vor dem
//! Film. Das Bild wird im Format des Films kodiert (Größe, Bildrate, Seitenverhältnis), damit
//! Player ohne Umschalten weiterspielen.

use image::imageops::{self, FilterType};
use image::RgbImage;
use serde::{Deserialize, Serialize};

use crate::dvd::Res;
use crate::engine::cut::apply_fade;
use crate::engine::plan::FadeKind;
use crate::mpeg2::decode::{DecodedFrame, Decoder};
use crate::mpeg2::headers::SeqInfo;
use crate::mpeg2::reencode::{encode_frames, Reencoded};

/// Kürzeste und längste Dauer des Vorspanns.
pub const INTRO_MIN_MS: u32 = 1_000;
pub const INTRO_MAX_MS: u32 = 30_000;
/// Länge der Blende am Anfang und am Ende
const FADE_MS: f64 = 500.0;
/// Bilder je Bildgruppe (höchstens gut eine halbe Sekunde, wie auf der DVD)
const GOP_LEN: usize = 15;

/// Einstellung: Titelbild am Anfang des Videos zeigen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoverIntro {
    pub ms: u32,
    /// Aus Schwarz ein- und nach Schwarz ausblenden
    pub fade: bool,
}

impl Default for CoverIntro {
    fn default() -> Self {
        Self { ms: 3_000, fade: true }
    }
}

/// Fertig kodierter Vorspann: Bildgruppen mit je `GOP_LEN` Bildern (die letzte kürzer).
pub struct Intro {
    pub gops: Vec<Reencoded>,
    pub frames: usize,
}

/// Kodiert den Vorspann passend zur ersten Bildgruppe des Films.
pub fn build(cover: &[u8], set: CoverIntro, first_gop: &[u8]) -> Res<Intro> {
    let mut d = Decoder::new();
    d.push(first_gop);
    d.flush();
    let seq = d.seq.clone();
    if !seq.mpeg2 || seq.chroma_format != 1 || seq.width == 0 {
        return Err(tr!("Das Titelbild lässt sich nur vor MPEG-2-Video zeigen.", "The cover picture can only be shown before MPEG-2 video.").into());
    }
    let img = image::load_from_memory(cover).map_err(|e| trf!("Das Titelbild lässt sich nicht lesen: {e}", "The cover picture cannot be read: {e}"))?.to_rgb8();
    let still = picture(&img, &seq);
    let ms = f64::from(set.ms.clamp(INTRO_MIN_MS, INTRO_MAX_MS));
    let frames = (ms * seq.fps() / 1000.0).round().max(1.0) as usize;
    // Sichtbarkeit je Bild: beginnt und endet mit Schwarz
    let last = (frames - 1).max(1) as f64;
    let len = (FADE_MS * seq.fps() / 1000.0).min(last / 3.0).max(1.0);
    let visible = |i: usize| if set.fade { (i as f64 / len).min((last - i as f64) / len).clamp(0.0, 1.0) as f32 } else { 1.0 };

    let mut gops: Vec<Reencoded> = Vec::new();
    // Unbewegte Gruppen sind alle gleich und werden nur einmal kodiert
    let mut steady: Option<Reencoded> = None;
    let mut at = 0;
    while at < frames {
        let n = GOP_LEN.min(frames - at);
        let still_group = n == GOP_LEN && (at..at + n).all(|i| visible(i) >= 0.999);
        if let Some(s) = steady.as_ref().filter(|_| still_group) {
            gops.push(s.clone());
        } else {
            let pics: Vec<DecodedFrame> = (at..at + n)
                .map(|i| {
                    let mut f = still.clone();
                    apply_fade(&mut f, visible(i), FadeKind::Black);
                    f
                })
                .collect();
            // Das große erste Bild muss in den Bildpuffer eines DVD-Decoders passen (224 KB)
            let budget = if still_group { 180_000 } else { n * 30_000 };
            let g = encode_frames(&seq, &pics.iter().collect::<Vec<_>>(), budget.max(120_000));
            if still_group {
                steady = Some(g.clone());
            }
            gops.push(g);
        }
        at += n;
    }
    Ok(Intro { gops, frames })
}

/// Das Titelbild als Videobild: ganz sichtbar, mittig, Rest schwarz. Berücksichtigt, dass
/// die Bildpunkte einer DVD nicht quadratisch sind.
fn picture(img: &RgbImage, seq: &SeqInfo) -> DecodedFrame {
    let (w, h) = (seq.width as usize, seq.height as usize);
    let (stride, rows) = (seq.mb_width() * 16, seq.mb_height() * 16);
    let shown_w = h as f64 * f64::from(seq.display_aspect());
    let (iw, ih) = (f64::from(img.width().max(1)), f64::from(img.height().max(1)));
    let scale = (shown_w / iw).min(h as f64 / ih);
    // Gerade Maße und Lage: Farbe liegt nur für je 2 × 2 Bildpunkte vor
    let even = |v: f64, max: usize| (((v / 2.0).round() as usize) * 2).clamp(2, max);
    let pw = even(iw * scale * w as f64 / shown_w, w);
    let ph = even(ih * scale, h);
    let (x0, y0) = ((w - pw) / 4 * 2, (h - ph) / 4 * 2);
    let small = imageops::resize(img, pw as u32, ph as u32, FilterType::Lanczos3);

    let mut f = DecodedFrame {
        width: w,
        height: h,
        stride,
        y: vec![16; stride * rows],
        u: vec![128; stride / 2 * rows / 2],
        v: vec![128; stride / 2 * rows / 2],
        aspect: seq.display_aspect(),
        duration: 1.0 / seq.fps(),
        interlaced: false,
        tag: 0,
        gop: 0,
        tr: 0,
        frame_ms: 1000.0 / seq.fps(),
    };
    let rgb = |x: usize, y: usize| small.get_pixel(x as u32, y as u32).0.map(f32::from);
    for y in 0..ph {
        for x in 0..pw {
            let [r, g, b] = rgb(x, y);
            f.y[(y0 + y) * stride + x0 + x] = (16.0 + 0.257 * r + 0.504 * g + 0.098 * b).round() as u8;
        }
    }
    for y in (0..ph).step_by(2) {
        for x in (0..pw).step_by(2) {
            let mut s = [0f32; 3];
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let c = rgb(x + dx, y + dy);
                for k in 0..3 {
                    s[k] += c[k] / 4.0;
                }
            }
            let at = (y0 + y) / 2 * (stride / 2) + (x0 + x) / 2;
            f.u[at] = (128.0 - 0.148 * s[0] - 0.291 * s[1] + 0.439 * s[2]).round() as u8;
            f.v[at] = (128.0 + 0.439 * s[0] - 0.368 * s[1] - 0.071 * s[2]).round() as u8;
        }
    }
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mpeg2::bits::BitWriter;
    use crate::mpeg2::reencode::write_seq_from;

    fn cover() -> Vec<u8> {
        // Hochkant wie eine DVD-Vorderseite, einfarbig orange
        let img = RgbImage::from_pixel(260, 366, image::Rgb([230, 120, 20]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn sequence(aspect: u8) -> Vec<u8> {
        let mut w = BitWriter::new();
        write_seq_from(&mut w, &SeqInfo { width: 720, height: 576, aspect, mpeg2: true, ..Default::default() });
        w.out
    }

    fn decode(i: &Intro) -> Vec<DecodedFrame> {
        let mut d = Decoder::new();
        for g in &i.gops {
            d.push(&g.es);
        }
        d.flush();
        std::iter::from_fn(|| d.pop_frame()).collect()
    }

    #[test]
    fn cover_keeps_its_shape_and_fades() {
        for (aspect, ratio) in [(2u8, 4.0 / 3.0), (3, 16.0 / 9.0)] {
            let intro = build(&cover(), CoverIntro { ms: 2_000, fade: true }, &sequence(aspect)).unwrap();
            let pics = decode(&intro);
            assert_eq!((intro.frames, pics.len()), (50, 50));
            assert!(intro.gops.iter().all(|g| g.pics[0].1 - g.pics[0].0 < 200_000), "erstes Bild zu groß");
            let mid = &pics[25];
            let row = &mid.y[288 * mid.stride..288 * mid.stride + 720];
            let wide = row.iter().filter(|v| **v > 60).count() as f64;
            // Breite auf dem Schirm im Verhältnis zur Höhe wie beim Bild
            let shape = wide * (576.0 * ratio / 720.0) / 576.0;
            assert!((shape - 260.0 / 366.0).abs() < 0.02, "{shape}");
            assert!(row[5] < 20 && row[714] < 20, "Rand nicht schwarz");
            let centre = |f: &DecodedFrame| f.y[288 * f.stride + 360];
            assert!(centre(&pics[0]) < 20 && centre(&pics[49]) < 20);
            assert!(centre(&pics[6]) > centre(&pics[2]) && centre(mid) > 120);
            // Farbe bleibt orange
            let px = &mid.to_rgba()[(288 * 720 + 360) * 4..][..3];
            assert!((i32::from(px[0]) - 230).abs() < 8 && (i32::from(px[1]) - 120).abs() < 8 && (i32::from(px[2]) - 20).abs() < 12, "{px:?}");
        }
    }

    #[test]
    fn without_fade_the_cover_is_there_at_once() {
        let intro = build(&cover(), CoverIntro { ms: 1_000, fade: false }, &sequence(3)).unwrap();
        let pics = decode(&intro);
        assert_eq!(pics.len(), 25);
        assert!(pics.iter().all(|f| f.y[288 * f.stride + 360] > 120));
    }
}
