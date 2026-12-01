//! Liest Matroska-Dateien (MKV) mit MPEG-2-Bild für den Import: wie sie das Programm
//! selbst schreibt (siehe `mkv.rs`) oder z. B. MakeMKV von DVDs erzeugt. Bild- und
//! Tonblöcke gehen ohne Neukodierung an denselben Umpacker wie VOB- und MPEG-Dateien.
//!
//! Übernommen werden MPEG-2-Bild, Dolby Digital (AC3), MPEG-Ton und PCM sowie die
//! Kapitel. Andere Tonformate (z. B. DTS, AAC) und Untertitel entfallen.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use crate::dvd::Res;

/// Beginnt die Datei mit dem EBML-Kopf von Matroska?
pub fn is_mkv_head(head: &[u8]) -> bool {
    head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3])
}

// IDs der Elemente
const EBML: u32 = 0x1A45_DFA3;
const DOC_TYPE: u32 = 0x4282;
const SEGMENT: u32 = 0x1853_8067;
const INFO: u32 = 0x1549_A966;
const TIMESTAMP_SCALE: u32 = 0x2A_D7B1;
const TRACKS: u32 = 0x1654_AE6B;
const TRACK_ENTRY: u32 = 0xAE;
const TRACK_NUMBER: u32 = 0xD7;
const TRACK_TYPE: u32 = 0x83;
const CODEC_ID: u32 = 0x86;
const CODEC_PRIVATE: u32 = 0x63A2;
const AUDIO: u32 = 0xE1;
const SAMPLING_FREQ: u32 = 0xB5;
const CHANNELS: u32 = 0x9F;
const BIT_DEPTH: u32 = 0x6264;
const CONTENT_ENCODINGS: u32 = 0x6D80;
const CONTENT_ENCODING: u32 = 0x6240;
const CONTENT_COMPRESSION: u32 = 0x5034;
const COMP_ALGO: u32 = 0x4254;
const COMP_SETTINGS: u32 = 0x4255;
const CLUSTER: u32 = 0x1F43_B675;
const CLUSTER_TS: u32 = 0xE7;
const SIMPLE_BLOCK: u32 = 0xA3;
const BLOCK_GROUP: u32 = 0xA0;
const BLOCK: u32 = 0xA1;
const CHAPTERS: u32 = 0x1043_A770;
const EDITION: u32 = 0x45B9;
const CHAPTER_ATOM: u32 = 0xB6;
const CHAPTER_START: u32 = 0x91;

/// Elemente auf oberster Ebene des Segments; sie beenden einen Cluster unbekannter Größe.
const TOP_LEVEL: [u32; 7] = [CLUSTER, INFO, TRACKS, CHAPTERS, 0x1C53_BB6B, 0x1254_C367, 0x114D_9B74];

/// Was aus einer Spur wird.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TrackKind {
    Mpeg2Video,
    Ac3,
    MpegAudio,
    /// PCM: Bits je Wert, Abtastrate, Kanäle, Big-Endian?
    Pcm { bits: u8, rate: u32, ch: u8, big: bool },
    /// Wird nicht übernommen (Codec-Kennung für die Meldung)
    Other(String),
}

#[derive(Clone, Debug)]
pub(crate) struct Track {
    pub number: u64,
    pub kind: TrackKind,
    pub private: Vec<u8>,
    /// Header-Stripping: diese Bytes stehen vor jedem Rahmen
    pub strip: Vec<u8>,
}

/// Ein Rahmen aus einem Block: Spur, Zeit (90 kHz, ab Dateianfang), Daten.
pub(crate) struct Frame {
    pub track: u64,
    pub pts: i64,
    pub data: Vec<u8>,
}

/// Empfänger der gelesenen Daten.
pub(crate) trait Sink {
    fn tracks(&mut self, tracks: &[Track]) -> Res<()>;
    fn frame(&mut self, f: Frame) -> Res<()>;
    fn chapters(&mut self, starts_ms: Vec<u64>);
    /// Fortschritt (0..1); false bricht ab
    fn progress(&mut self, f: f32) -> bool;
}

struct Reader {
    r: BufReader<File>,
    pos: u64,
    len: u64,
}

impl Reader {
    fn byte(&mut self) -> Res<u8> {
        let mut b = [0u8; 1];
        self.r.read_exact(&mut b).map_err(|e| e.to_string())?;
        self.pos += 1;
        Ok(b[0])
    }

    /// Kennung eines Elements (mit Längenbits)
    fn id(&mut self) -> Res<u32> {
        let first = self.byte()?;
        let n = first.leading_zeros() as usize + 1;
        if n > 4 {
            return Err(tr!("Ungültige MKV-Datei (Elementkennung).", "Invalid MKV file (element ID).").into());
        }
        let mut v = u32::from(first);
        for _ in 1..n {
            v = (v << 8) | u32::from(self.byte()?);
        }
        Ok(v)
    }

    /// Größe eines Elements; `None` = unbekannt
    fn size(&mut self) -> Res<Option<u64>> {
        let first = self.byte()?;
        let n = first.leading_zeros() as usize + 1;
        if n > 8 {
            return Err(tr!("Ungültige MKV-Datei (Elementgröße).", "Invalid MKV file (element size).").into());
        }
        let mask = if n == 8 { 0 } else { 0xFFu8 >> n };
        let mut v = u64::from(first & mask);
        let mut all_ones = (first & mask) == mask;
        for _ in 1..n {
            let b = self.byte()?;
            all_ones &= b == 0xFF;
            v = (v << 8) | u64::from(b);
        }
        Ok(if all_ones { None } else { Some(v) })
    }

    fn bytes(&mut self, n: u64) -> Res<Vec<u8>> {
        if n > 256 << 20 || self.pos + n > self.len {
            return Err(tr!("Ungültige MKV-Datei (Element zu groß).", "Invalid MKV file (element too large).").into());
        }
        let mut v = vec![0u8; n as usize];
        self.r.read_exact(&mut v).map_err(|e| e.to_string())?;
        self.pos += n;
        Ok(v)
    }

    fn skip(&mut self, n: u64) -> Res<()> {
        self.r.seek_relative(n as i64).map_err(|e| e.to_string())?;
        self.pos += n;
        Ok(())
    }

    fn seek(&mut self, to: u64) -> Res<()> {
        self.r.seek(SeekFrom::Start(to)).map_err(|e| e.to_string())?;
        self.pos = to;
        Ok(())
    }
}

/// Elemente in einem Speicherbereich (Kopfdaten, Spuren, Blockgruppen).
fn children(mut d: &[u8]) -> Vec<(u32, &[u8])> {
    let mut out = Vec::new();
    while !d.is_empty() {
        let Some((id, n)) = read_id(d) else { break };
        d = &d[n..];
        let Some((size, m)) = read_vint(d) else { break };
        d = &d[m..];
        let size = (size as usize).min(d.len());
        out.push((id, &d[..size]));
        d = &d[size..];
    }
    out
}

fn read_id(d: &[u8]) -> Option<(u32, usize)> {
    let first = *d.first()?;
    let n = first.leading_zeros() as usize + 1;
    if n > 4 || d.len() < n {
        return None;
    }
    Some((d[..n].iter().fold(0u32, |v, b| (v << 8) | u32::from(*b)), n))
}

/// Zahl variabler Länge ohne Längenbits
fn read_vint(d: &[u8]) -> Option<(u64, usize)> {
    let first = *d.first()?;
    let n = first.leading_zeros() as usize + 1;
    if n > 8 || d.len() < n {
        return None;
    }
    let mask = if n == 8 { 0 } else { 0xFFu8 >> n };
    Some((d[1..n].iter().fold(u64::from(first & mask), |v, b| (v << 8) | u64::from(*b)), n))
}

fn uint(d: &[u8]) -> u64 {
    d.iter().take(8).fold(0u64, |v, b| (v << 8) | u64::from(*b))
}

fn float(d: &[u8]) -> f64 {
    match d.len() {
        4 => f64::from(f32::from_be_bytes([d[0], d[1], d[2], d[3]])),
        8 => f64::from_be_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]),
        _ => 0.0,
    }
}

fn parse_track(d: &[u8]) -> Track {
    let (mut number, mut ttype, mut codec, mut private, mut strip) = (0, 0, String::new(), Vec::new(), Vec::new());
    let (mut rate, mut ch, mut bits) = (48_000u32, 2u8, 16u8);
    let mut unsupported_encoding = false;
    for (id, body) in children(d) {
        match id {
            TRACK_NUMBER => number = uint(body),
            TRACK_TYPE => ttype = uint(body),
            CODEC_ID => codec = String::from_utf8_lossy(body).trim_end_matches('\0').to_string(),
            CODEC_PRIVATE => private = body.to_vec(),
            AUDIO => {
                for (id, b) in children(body) {
                    match id {
                        SAMPLING_FREQ => rate = float(b).round() as u32,
                        CHANNELS => ch = uint(b).clamp(1, 8) as u8,
                        BIT_DEPTH => bits = uint(b) as u8,
                        _ => {}
                    }
                }
            }
            CONTENT_ENCODINGS => {
                for (_, enc) in children(body).into_iter().filter(|c| c.0 == CONTENT_ENCODING) {
                    for (_, comp) in children(enc).into_iter().filter(|c| c.0 == CONTENT_COMPRESSION) {
                        let mut algo = 0;
                        let mut settings = Vec::new();
                        for (id, b) in children(comp) {
                            match id {
                                COMP_ALGO => algo = uint(b),
                                COMP_SETTINGS => settings = b.to_vec(),
                                _ => {}
                            }
                        }
                        if algo == 3 {
                            strip = settings;
                        } else {
                            unsupported_encoding = true;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let kind = if unsupported_encoding {
        TrackKind::Other(format!("{codec} (komprimiert)"))
    } else {
        match (ttype, codec.as_str()) {
            (1, "V_MPEG2") => TrackKind::Mpeg2Video,
            (2, "A_AC3") => TrackKind::Ac3,
            (2, "A_MPEG/L2" | "A_MPEG/L1") => TrackKind::MpegAudio,
            (2, "A_PCM/INT/BIG") if matches!(bits, 16 | 24) => TrackKind::Pcm { bits, rate, ch, big: true },
            (2, "A_PCM/INT/LIT") if matches!(bits, 16 | 24) => TrackKind::Pcm { bits, rate, ch, big: false },
            _ => TrackKind::Other(codec.clone()),
        }
    };
    Track { number, kind, private, strip }
}

/// Zerlegt einen Block in Spur, Zeit relativ zum Cluster und Rahmen (mit Lacing).
fn split_block(d: &[u8]) -> Option<(u64, i16, Vec<&[u8]>)> {
    let (track, n) = read_vint(d)?;
    if d.len() < n + 3 {
        return None;
    }
    let rel = i16::from_be_bytes([d[n], d[n + 1]]);
    let flags = d[n + 2];
    let mut p = n + 3;
    let lacing = (flags >> 1) & 3;
    if lacing == 0 {
        return Some((track, rel, vec![&d[p..]]));
    }
    let count = usize::from(*d.get(p)?) + 1;
    p += 1;
    let mut sizes: Vec<usize> = Vec::with_capacity(count);
    match lacing {
        // Xiph: Größen als Folge von 255ern
        1 => {
            for _ in 0..count - 1 {
                let mut s = 0usize;
                loop {
                    let b = *d.get(p)?;
                    p += 1;
                    s += usize::from(b);
                    if b != 255 {
                        break;
                    }
                }
                sizes.push(s);
            }
        }
        // Feste Größe
        2 => {
            let each = (d.len() - p) / count;
            sizes = vec![each; count - 1];
        }
        // EBML: erste Größe absolut, dann Differenzen
        _ => {
            let (first, m) = read_vint(&d[p..])?;
            p += m;
            let mut last = first as i64;
            sizes.push(first as usize);
            for _ in 1..count - 1 {
                let (raw, m) = read_vint(&d[p..])?;
                p += m;
                let bias = (1i64 << (7 * m - 1)) - 1;
                last += raw as i64 - bias;
                sizes.push(usize::try_from(last).ok()?);
            }
        }
    }
    let mut frames = Vec::with_capacity(count);
    for s in sizes {
        frames.push(d.get(p..p + s)?);
        p += s;
    }
    frames.push(d.get(p..)?);
    Some((track, rel, frames))
}

/// Liest die Datei und gibt Spuren, Rahmen und Kapitel an `sink`.
pub(crate) fn read(path: &Path, sink: &mut dyn Sink) -> Res<()> {
    let f = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut r = Reader { r: BufReader::with_capacity(1 << 20, f), pos: 0, len };

    // EBML-Kopf
    if r.id()? != EBML {
        return Err(tr!("Das ist keine MKV-Datei.", "This is not an MKV file.").into());
    }
    let size = r.size()?.unwrap_or(0);
    let head = r.bytes(size)?;
    let doc = children(&head).into_iter().find(|c| c.0 == DOC_TYPE).map(|c| String::from_utf8_lossy(c.1).to_string()).unwrap_or_default();
    if !doc.starts_with("matroska") && !doc.starts_with("webm") {
        return Err(tr!("Das ist keine MKV-Datei.", "This is not an MKV file.").into());
    }
    // Segment
    loop {
        let id = r.id()?;
        let size = r.size()?;
        if id == SEGMENT {
            break;
        }
        r.skip(size.unwrap_or(0))?;
    }
    let seg_end = len;
    let mut scale: u64 = 1_000_000;
    let mut tracks: Vec<Track> = Vec::new();
    let mut announced = false;
    let mut cluster_ts: i64 = 0;
    // Cluster unbekannter Größe: dessen Inhalt wird auf derselben Ebene gelesen
    let mut in_cluster = false;
    let mut chapters: Option<Vec<u64>> = None;

    while r.pos < seg_end {
        let Ok(id) = r.id() else { break };
        let Ok(size) = r.size() else { break };
        if TOP_LEVEL.contains(&id) {
            in_cluster = false;
        }
        match id {
            INFO => {
                let body = r.bytes(size.unwrap_or(0))?;
                if let Some(s) = children(&body).into_iter().find(|c| c.0 == TIMESTAMP_SCALE) {
                    scale = uint(s.1).max(1);
                }
            }
            TRACKS => {
                let body = r.bytes(size.unwrap_or(0))?;
                tracks = children(&body).into_iter().filter(|c| c.0 == TRACK_ENTRY).map(|c| parse_track(c.1)).collect();
            }
            CHAPTERS => {
                let body = r.bytes(size.unwrap_or(0))?;
                // Erste Ausgabe (Edition) mit ihren Kapitelanfängen
                if let Some(ed) = children(&body).into_iter().find(|c| c.0 == EDITION) {
                    let mut starts: Vec<u64> = children(ed.1)
                        .into_iter()
                        .filter(|c| c.0 == CHAPTER_ATOM)
                        .filter_map(|c| children(c.1).into_iter().find(|x| x.0 == CHAPTER_START).map(|x| uint(x.1) / 1_000_000))
                        .collect();
                    starts.sort_unstable();
                    starts.dedup();
                    chapters = Some(starts);
                }
            }
            CLUSTER => {
                if !announced {
                    sink.tracks(&tracks)?;
                    announced = true;
                }
                match size {
                    // Bekannte Größe: Inhalt gleich hier lesen
                    Some(_) => in_cluster = true,
                    None => in_cluster = true,
                }
                if !sink.progress(r.pos as f32 / len.max(1) as f32) {
                    return Err(tr!("Abgebrochen", "Cancelled").into());
                }
            }
            CLUSTER_TS if in_cluster => cluster_ts = uint(&r.bytes(size.unwrap_or(0))?) as i64,
            SIMPLE_BLOCK | BLOCK_GROUP if in_cluster => {
                let body = r.bytes(size.unwrap_or(0))?;
                let block = if id == SIMPLE_BLOCK {
                    Some(body.as_slice())
                } else {
                    children(&body).into_iter().find(|c| c.0 == BLOCK).map(|c| c.1)
                };
                if let Some((track, rel, frames)) = block.and_then(split_block) {
                    let Some(t) = tracks.iter().find(|t| t.number == track) else { continue };
                    if matches!(t.kind, TrackKind::Other(_)) {
                        continue;
                    }
                    let ns = (cluster_ts + i64::from(rel)) as i128 * i128::from(scale);
                    let pts = (ns * 9 / 100_000) as i64;
                    // Gelacte Tonrahmen tragen nur eine Zeit; der Umpacker zählt selbst weiter.
                    for (k, fr) in frames.into_iter().enumerate() {
                        let mut data = Vec::with_capacity(t.strip.len() + fr.len());
                        data.extend_from_slice(&t.strip);
                        data.extend_from_slice(fr);
                        sink.frame(Frame { track, pts: if k == 0 { pts } else { -1 }, data })?;
                    }
                }
            }
            // Übrige Elemente (SeekHead, Cues, Tags, Anhänge …) überspringen
            _ => match size {
                Some(n) if r.pos + n <= len => r.skip(n)?,
                Some(_) => break,
                None => {}
            },
        }
    }
    if !announced {
        sink.tracks(&tracks)?;
    }
    if let Some(c) = chapters {
        sink.chapters(c);
    }
    let _ = r.seek(0);
    Ok(())
}

/// 24-Bit-PCM (je Wert drei Bytes, Kanäle abwechselnd) in die DVD-Anordnung: je zwei
/// Abtastzeitpunkte erst die oberen 16 Bit aller Werte, dann die unteren Bytes.
pub(crate) fn pcm24_to_dvd(data: &[u8], ch: u8, big: bool) -> Vec<u8> {
    let ch = usize::from(ch.max(1));
    let group = 2 * ch * 3;
    let mut out = Vec::with_capacity(data.len());
    for g in data.chunks_exact(group) {
        let val = |k: usize| {
            let s = &g[3 * k..3 * k + 3];
            if big { [s[0], s[1], s[2]] } else { [s[2], s[1], s[0]] }
        };
        for k in 0..2 * ch {
            let v = val(k);
            out.extend_from_slice(&[v[0], v[1]]);
        }
        for k in 0..2 * ch {
            out.push(val(k)[2]);
        }
    }
    out
}

/// 16-Bit-PCM auf Big-Endian bringen (DVD-LPCM ist Big-Endian).
pub(crate) fn pcm16_to_dvd(data: &[u8], big: bool) -> Vec<u8> {
    if big {
        return data.to_vec();
    }
    let mut out = data.to_vec();
    for s in out.chunks_exact_mut(2) {
        s.swap(0, 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ebml_lacing() {
        // Spur 1, Zeit +5, EBML-Lacing mit drei Rahmen: 3, 5 (Differenz +2) und Rest 1 Byte
        let mut d = vec![0x81, 0x00, 0x05, 0x06, 0x02];
        d.push(0x83); // erste Größe 3
        d.push(0xC1); // Differenz: 0x41 - 63 = +2
        d.extend_from_slice(&[1, 1, 1, 2, 2, 2, 2, 2, 3]);
        let (t, rel, frames) = split_block(&d).unwrap();
        assert_eq!((t, rel), (1, 5));
        assert_eq!(frames, vec![&[1u8, 1, 1][..], &[2, 2, 2, 2, 2][..], &[3][..]]);
    }

    #[test]
    fn xiph_lacing() {
        let mut d = vec![0x82, 0xFF, 0xFE, 0x02, 0x01, 2];
        d.extend_from_slice(&[9, 9, 7]);
        let (t, rel, frames) = split_block(&d).unwrap();
        assert_eq!((t, rel), (2, -2));
        assert_eq!(frames, vec![&[9u8, 9][..], &[7][..]]);
    }

    #[test]
    fn pcm24_layout_roundtrip() {
        // Zwei Kanäle, zwei Zeitpunkte: Werte A..D mit je drei Bytes
        let src = [0xA1, 0xA2, 0xA3, 0xB1, 0xB2, 0xB3, 0xC1, 0xC2, 0xC3, 0xD1, 0xD2, 0xD3];
        let dvd = pcm24_to_dvd(&src, 2, true);
        assert_eq!(dvd, vec![0xA1, 0xA2, 0xB1, 0xB2, 0xC1, 0xC2, 0xD1, 0xD2, 0xA3, 0xB3, 0xC3, 0xD3]);
    }
}
