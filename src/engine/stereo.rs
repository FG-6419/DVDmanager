//! Ton, der nur aus einem Lautsprecher kommt: Ein Kanal einer Stereo-Spur wird auf beide
//! Seiten gelegt.
//!
//! Läuft nach dem Schreiben über die fertigen VOB-Dateien und ändert nur die Tonbytes an
//! Ort und Stelle; Pakete, Zeitstempel, Navigation und IFO-Dateien bleiben unberührt.
//!
//! - LPCM: Die Abtastwerte des einen Kanals werden in den anderen kopiert.
//! - Dolby Digital (AC-3): Die Spur wird mit dem Windows-Decoder dekodiert, der Kanal
//!   umgelegt und mit dem Windows-Encoder bei gleicher Datenrate neu kodiert. Jeder Rahmen
//!   ist dann genau so groß wie vorher und ersetzt ihn an derselben Stelle. Die Laufzeit
//!   des Encoders wird ausgeglichen, Bild und Ton bleiben beisammen.
//! - MPEG-Ton (Layer II, 48 kHz): genauso mit Decoder und Encoder von Windows. Bei fester
//!   Datenrate ist jeder Rahmen gleich groß und ersetzt den alten an derselben Stelle.

use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::path::PathBuf;

use crate::dvd::vob::pack_header_len;
use crate::dvd::{Res, SECTOR};
use crate::engine::audio::{find_sync, frame_len, Codec};
use crate::engine::plan::StereoFix;

/// Was der Durchlauf getan hat.
#[derive(Debug, Default)]
pub struct StereoReport {
    /// Spuren, deren Ton umgelegt wurde
    pub tracks: usize,
    /// Rahmen (AC-3) bzw. Pakete (LPCM), die ersetzt wurden
    pub units: u64,
    /// Hinweise zu Spuren, die so bleiben mussten
    pub notes: Vec<String>,
}

/// Rahmengröße eines AC-3-Rahmens in kBit/s (nur 48 kHz).
fn ac3_kbps(f: &[u8]) -> Option<u32> {
    const RATES: [u32; 19] = [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 576, 640];
    if f.len() < 7 || f[4] >> 6 != 0 {
        return None;
    }
    RATES.get(usize::from(f[4] & 0x3F) >> 1).copied()
}

/// Kanalanordnung (acmod) eines AC-3-Rahmens.
fn ac3_acmod(f: &[u8]) -> Option<u8> {
    f.get(6).map(|b| b >> 5)
}

/// Dialognormierung eines Stereo-Rahmens (acmod 2): Bits 54..59 ab Rahmenanfang.
fn ac3_dialnorm(f: &[u8]) -> u8 {
    let bits = (u16::from(f[6]) << 8) | u16::from(f[7]);
    // acmod(3) dsurmod(2) lfeon(1) → dialnorm beginnt bei Bit 6 dieses 16-Bit-Worts
    ((bits >> 5) & 0x1F) as u8
}

fn set_ac3_dialnorm(f: &mut [u8], v: u8) {
    let mut bits = (u16::from(f[6]) << 8) | u16::from(f[7]);
    bits = (bits & !(0x1F << 5)) | (u16::from(v & 0x1F) << 5);
    f[6] = (bits >> 8) as u8;
    f[7] = bits as u8;
}

/// Verzögerung (Abtastwerte) von Decoder und Encoder zusammen. Um so viel wird der
/// umgelegte Ton vor dem Kodieren vorgezogen (gemessen, siehe tests/stereo_fix.rs).
#[cfg(windows)]
pub const AC3_DELAY: usize = 288;

/// Wie [`AC3_DELAY`], für MPEG-Ton.
#[cfg(windows)]
pub const MPEG_DELAY: usize = 481;

/// Datenrate eines MPEG-1-Layer-II-Rahmens mit 48 kHz, der zwei Kanäle hat (nicht Mono).
fn mpeg_stereo_kbps(f: &[u8]) -> Option<u32> {
    const RATES: [u32; 15] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384];
    if f.len() < 4 || f[0] != 0xFF || f[1] & 0xFE != 0xFC {
        return None;
    }
    // Abtastrate 48 kHz, Kanalmodus nicht Mono
    if (f[2] >> 2) & 3 != 1 || f[3] >> 6 == 3 {
        return None;
    }
    RATES.get(usize::from(f[2] >> 4)).copied().filter(|r| *r > 0)
}

/// Passt der Rahmen zum Lauf (gleiches Format, zwei Kanäle)?
fn fits_run(frame: &[u8], codec: Codec) -> bool {
    match codec {
        Codec::Mpeg => mpeg_stereo_kbps(frame).is_some(),
        _ => ac3_acmod(frame) == Some(2),
    }
}

/// Legt den Kanal einer Stereo-Spur um (Dolby Digital oder MPEG-Ton): Rahmen hinein,
/// ersetzte Rahmen in derselben Reihenfolge heraus (mit etwas Verzögerung; der Rest
/// kommt mit `finish`).
#[cfg(windows)]
pub struct Ac3Fixer {
    codec: Codec,
    /// Abtastwerte je Rahmen
    frame: usize,
    dec: crate::engine::audio::MfDecoder,
    enc: crate::engine::audio::MfEncoder,
    kbps: u32,
    /// Noch zu verwerfende Abtastwerte (je Kanal) am Anfang
    skip: usize,
    pcm: Vec<f32>,
    enc_out: Vec<u8>,
    /// Länge, Dialognormierung und ob ersetzt wird, für Rahmen, deren Ersatz noch aussteht
    waiting: VecDeque<(usize, u8, bool)>,
}

#[cfg(windows)]
impl Ac3Fixer {
    /// Für eine Spur, deren erster Rahmen `first` ist. Fehler, wenn sie nicht Stereo mit
    /// 48 kHz ist oder Decoder/Encoder fehlen.
    pub fn new(first: &[u8]) -> Result<Self, String> {
        let kbps = ac3_kbps(first).ok_or_else(|| tr!("kein Dolby-Digital-Ton mit 48 kHz", "no Dolby Digital audio at 48 kHz").to_string())?;
        if ac3_acmod(first) != Some(2) {
            return Err(tr!("Spur ist nicht Stereo", "track is not stereo").into());
        }
        let dec = crate::engine::audio::MfDecoder::full(Codec::Ac3, 2)
            .filter(|d| d.channels() == 2)
            .ok_or_else(|| tr!("Dolby-Digital-Decoder von Windows fehlt", "Windows Dolby Digital decoder missing").to_string())?;
        let enc = crate::engine::audio::MfEncoder::new(2, kbps)
            .ok_or_else(|| tr!("Dolby-Digital-Encoder von Windows fehlt", "Windows Dolby Digital encoder missing").to_string())?;
        Ok(Self { codec: Codec::Ac3, frame: 1536, dec, enc, kbps, skip: AC3_DELAY, pcm: Vec::new(), enc_out: Vec::new(), waiting: VecDeque::new() })
    }

    /// Für eine MPEG-Ton-Spur (Layer II, 48 kHz, zwei Kanäle), deren erster Rahmen `first` ist.
    pub fn new_mpeg(first: &[u8]) -> Result<Self, String> {
        let kbps = mpeg_stereo_kbps(first).ok_or_else(|| tr!("kein MPEG-Stereoton (Layer II, 48 kHz)", "no MPEG stereo audio (Layer II, 48 kHz)").to_string())?;
        let dec = crate::engine::audio::MfDecoder::full(Codec::Mpeg, 2)
            .filter(|d| d.channels() == 2)
            .ok_or_else(|| tr!("MPEG-Ton-Decoder von Windows fehlt", "Windows MPEG audio decoder missing").to_string())?;
        let enc = crate::engine::audio::MfEncoder::for_codec(Codec::Mpeg, 2, kbps)
            .ok_or_else(|| tr!("MPEG-Ton-Encoder von Windows fehlt", "Windows MPEG audio encoder missing").to_string())?;
        Ok(Self { codec: Codec::Mpeg, frame: 1152, dec, enc, kbps, skip: MPEG_DELAY, pcm: Vec::new(), enc_out: Vec::new(), waiting: VecDeque::new() })
    }

    /// Für eine Spur im Format `codec`, deren erster Rahmen `first` ist.
    fn for_codec(codec: Codec, first: &[u8]) -> Result<Self, String> {
        match codec {
            Codec::Mpeg => Self::new_mpeg(first),
            _ => Self::new(first),
        }
    }

    /// Nur für Messungen: Verzögerung, die ausgeglichen wird (Abtastwerte).
    pub fn with_delay(mut self, samples: usize) -> Self {
        self.skip = samples;
        self
    }

    pub fn kbps(&self) -> u32 {
        self.kbps
    }

    /// Nimmt einen Rahmen samt der Kanal-Kopie, die für ihn gilt; liefert fertige
    /// Ersatzrahmen (je einer für einen früheren Rahmen, in Reihenfolge). `None` im
    /// Ergebnis: dieser Rahmen bleibt, wie er war (auch bei `StereoFix::Off`). Rahmen ohne
    /// Kopie laufen trotzdem durch Decoder und Encoder, damit an den Grenzen nichts fehlt.
    pub fn feed(&mut self, frame: &[u8], fix: StereoFix) -> Vec<Option<Vec<u8>>> {
        let dialnorm = if self.codec == Codec::Ac3 && ac3_acmod(frame) == Some(2) && frame.len() >= 8 { ac3_dialnorm(frame) } else { 31 };
        self.waiting.push_back((frame.len(), dialnorm, fix.is_on()));
        let mut pcm = self.dec.decode_raw(frame);
        fix.apply_interleaved(&mut pcm);
        let drop = (self.skip * 2).min(pcm.len());
        self.skip -= drop / 2;
        self.pcm.extend_from_slice(&pcm[drop..]);
        self.encode_ready();
        self.take_frames()
    }

    /// Restliche Rahmen: Stille hinterher, damit der Encoder alles herausgibt.
    pub fn finish(&mut self) -> Vec<Option<Vec<u8>>> {
        let want = self.waiting.len() * self.frame * 2 + self.frame * 2 * 2;
        if self.pcm.len() < want {
            self.pcm.resize(want, 0.0);
        }
        self.encode_ready();
        self.enc.finish(&mut self.enc_out);
        let mut out = self.take_frames();
        // Was der Encoder nicht mehr geliefert hat, bleibt im Original
        out.extend(self.waiting.drain(..).map(|_| None));
        out
    }

    fn encode_ready(&mut self) {
        let step = self.frame * 2;
        let n = self.pcm.len() / step * step;
        if n > 0 {
            let chunk: Vec<f32> = self.pcm.drain(..n).collect();
            self.enc.encode(&chunk, &mut self.enc_out);
        }
    }

    fn take_frames(&mut self) -> Vec<Option<Vec<u8>>> {
        let mut out = Vec::new();
        let mut pos = 0;
        while !self.waiting.is_empty() {
            let Some(s) = find_sync(&self.enc_out, pos, self.codec) else { break };
            let Some(len) = frame_len(&self.enc_out[s..], self.codec) else {
                pos = s + 1;
                continue;
            };
            if s + len > self.enc_out.len() {
                pos = s;
                break;
            }
            let (want_len, dialnorm, write) = self.waiting.pop_front().unwrap_or((0, 31, false));
            let mut f = self.enc_out[s..s + len].to_vec();
            if write && len == want_len {
                if self.codec == Codec::Ac3 && ac3_acmod(&f) == Some(2) {
                    set_ac3_dialnorm(&mut f, dialnorm);
                    crate::engine::audiofade::ac3::fix_crc(&mut f);
                }
                out.push(Some(f));
            } else {
                out.push(None);
            }
            pos = s + len;
        }
        self.enc_out.drain(..pos.min(self.enc_out.len()));
        out
    }
}

/// LPCM-Paket an Ort und Stelle umlegen. `data`: Abtastwerte des Pakets.
fn fix_lpcm(data: &mut [u8], bits: u8, ch: usize, fix: StereoFix) {
    if ch < 2 || !fix.is_on() {
        return;
    }
    let (src, dst) = match fix {
        StereoFix::LeftToBoth => (0, 1),
        _ => (1, 0),
    };
    match bits {
        16 => {
            for g in data.chunks_exact_mut(2 * ch) {
                g.copy_within(src * 2..src * 2 + 2, dst * 2);
            }
        }
        _ => {
            // Je zwei Abtastwerte: erst die oberen 16 Bit aller Kanäle, dann die unteren Bits
            let low = if bits == 24 { 1 } else { 0 };
            let group = if bits == 24 { 6 * ch } else { 5 * ch };
            for g in data.chunks_exact_mut(group) {
                for k in 0..2 {
                    let base = k * ch * 2;
                    g.copy_within(base + src * 2..base + src * 2 + 2, base + dst * 2);
                }
                if low == 1 {
                    for k in 0..2 {
                        let base = 4 * ch + k * ch;
                        g[base + dst] = g[base + src];
                    }
                } else {
                    // 20 Bit: untere Halbbytes entfallen (unter der Hörschwelle)
                    g[4 * ch..].fill(0);
                }
            }
        }
    }
}

/// Lage eines Stücks Nutzdaten: fortlaufende Byte-Nummer im Strom der Spur, Datei, Stelle,
/// und die Kanal-Kopie, die für das Paket gilt.
#[derive(Clone, Copy)]
struct Seg {
    at: u64,
    file: usize,
    off: u64,
    len: usize,
    fix: StereoFix,
}

/// Fortlaufende Dateien eines Titelsets (oder eine einzelne Datei) und die Abschnitte darin:
/// ab Sektor (gezählt über alle Dateien) gilt die Kanal-Kopie je Tonspur.
pub struct ZonedGroup {
    pub files: Vec<PathBuf>,
    pub zones: Vec<(u64, [StereoFix; 8])>,
}

impl ZonedGroup {
    /// Kanal-Kopie aller Spuren ab Sektor 0 (ganze Gruppe gleich).
    pub fn whole(files: Vec<PathBuf>, fixes: [StereoFix; 8]) -> Self {
        Self { files, zones: vec![(0, fixes)] }
    }
}

fn write_at(files: &[File], f: usize, off: u64, data: &[u8]) -> Res<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while done < data.len() {
            let n = files[f].seek_write(&data[done..], off + done as u64).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("write".into());
            }
            done += n;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::FileExt;
        files[f].write_all_at(data, off).map_err(|e| e.to_string())
    }
}

/// Strom einer AC-3- oder MPEG-Ton-Spur, verteilt auf viele Pakete.
#[cfg(windows)]
struct Ac3Track {
    codec: Codec,
    phys: u8,
    fixer: Option<Ac3Fixer>,
    failed: Option<String>,
    buf: Vec<u8>,
    /// Byte-Nummer von `buf[0]` und Gesamtzahl gelesener Bytes
    buf_at: u64,
    total: u64,
    segs: VecDeque<Seg>,
    /// Lage der Rahmen, deren Ersatz noch aussteht
    frames: VecDeque<(u64, usize)>,
    replaced: u64,
}

#[cfg(windows)]
impl Ac3Track {
    fn new(codec: Codec, phys: u8) -> Self {
        Self { codec, phys, fixer: None, failed: None, buf: Vec::new(), buf_at: 0, total: 0, segs: VecDeque::new(), frames: VecDeque::new(), replaced: 0 }
    }

    /// Kanal-Kopie für das Paket, in dem Byte `at` liegt.
    fn fix_at(&self, at: u64) -> StereoFix {
        self.segs.iter().rev().find(|s| s.at <= at).map(|s| s.fix).unwrap_or_default()
    }

    fn push(&mut self, files: &[File], file: usize, off: u64, data: &[u8], fix: StereoFix) -> Res<()> {
        if self.failed.is_some() {
            return Ok(());
        }
        self.segs.push_back(Seg { at: self.total, file, off, len: data.len(), fix });
        self.total += data.len() as u64;
        self.buf.extend_from_slice(data);
        let mut pos = 0;
        loop {
            let Some(s) = find_sync(&self.buf, pos, self.codec) else {
                pos = self.buf.len().saturating_sub(1);
                break;
            };
            let Some(len) = frame_len(&self.buf[s..], self.codec).filter(|l| *l > 7) else {
                if s + 8 > self.buf.len() {
                    // Kopf reicht ins nächste Paket: auf den Rest warten
                    pos = s;
                    break;
                }
                pos = s + 1;
                continue;
            };
            if s + len > self.buf.len() {
                pos = s;
                break;
            }
            let frame = self.buf[s..s + len].to_vec();
            let at = self.buf_at + s as u64;
            let fix = self.fix_at(at);
            pos = s + len;
            if self.fixer.as_ref().is_some_and(|f| !fits_run(&frame, self.codec) || f.kbps != self.kbps_of(&frame)) {
                // Anderer Ton (z. B. 5.1 oder andere Datenrate in einem anderen Titel): hier endet der Lauf
                self.finish(files)?;
            }
            if self.fixer.is_none() {
                if !fix.is_on() {
                    // Vor dem ersten umzulegenden Rahmen: nichts zu tun, Lage vergessen
                    let keep_from = self.buf_at + pos as u64;
                    while self.segs.len() > 1 && self.segs.front().is_some_and(|s| s.at + (s.len as u64) <= keep_from) {
                        self.segs.pop_front();
                    }
                    continue;
                }
                match Ac3Fixer::for_codec(self.codec, &frame) {
                    Ok(f) => self.fixer = Some(f),
                    Err(e) => {
                        self.failed = Some(e);
                        return Ok(());
                    }
                }
            }
            self.frames.push_back((at, len));
            let out = self.fixer.as_mut().map(|f| f.feed(&frame, fix)).unwrap_or_default();
            self.write(files, out)?;
        }
        self.buf.drain(..pos);
        self.buf_at += pos as u64;
        Ok(())
    }

    /// Datenrate eines Rahmens (kBit/s); 0, wenn unbekannt.
    fn kbps_of(&self, frame: &[u8]) -> u32 {
        match self.codec {
            Codec::Mpeg => mpeg_stereo_kbps(frame),
            _ => ac3_kbps(frame),
        }
        .unwrap_or(0)
    }

    /// Laufenden Durchgang abschließen; danach beginnt beim nächsten umzulegenden Rahmen
    /// ein neuer.
    fn finish(&mut self, files: &[File]) -> Res<()> {
        let out = match self.fixer.take() {
            Some(mut f) if self.failed.is_none() => f.finish(),
            _ => return Ok(()),
        };
        self.write(files, out)?;
        self.frames.clear();
        Ok(())
    }

    fn write(&mut self, files: &[File], out: Vec<Option<Vec<u8>>>) -> Res<()> {
        for f in out {
            let Some((at, len)) = self.frames.pop_front() else { break };
            if let Some(data) = f.filter(|d| d.len() == len) {
                let end = at + len as u64;
                for s in self.segs.iter().filter(|s| s.at < end && s.at + s.len as u64 > at) {
                    let a = at.max(s.at);
                    let b = end.min(s.at + s.len as u64);
                    write_at(files, s.file, s.off + (a - s.at), &data[(a - at) as usize..(b - at) as usize])?;
                }
                self.replaced += 1;
            }
            // Stücke vor dem nächsten offenen Rahmen werden nicht mehr gebraucht
            let keep_from = self.frames.front().map(|f| f.0).unwrap_or(self.buf_at);
            while self.segs.front().is_some_and(|s| s.at + (s.len as u64) <= keep_from) {
                self.segs.pop_front();
            }
        }
        Ok(())
    }
}

/// Stelle der Spur `codec`/`phys` in der Liste; legt sie an, wenn es sie noch nicht gibt.
#[cfg(windows)]
fn track_index(tracks: &mut Vec<Ac3Track>, codec: Codec, phys: u8) -> usize {
    match tracks.iter().position(|t| t.codec == codec && t.phys == phys) {
        Some(k) => k,
        None => {
            tracks.push(Ac3Track::new(codec, phys));
            tracks.len() - 1
        }
    }
}

/// Legt in allen Dateigruppen (je Gruppe ein fortlaufender Strom, z. B. VTS_01_1..n.VOB)
/// die Kanäle um, jeweils so, wie es der Abschnitt vorgibt, in dem ein Paket liegt.
pub fn fix_groups(groups: &[ZonedGroup], progress: &mut dyn FnMut(f32) -> bool) -> Res<StereoReport> {
    let mut report = StereoReport::default();
    let groups: Vec<&ZonedGroup> = groups.iter().filter(|g| g.zones.iter().any(|(_, f)| f.iter().any(|x| x.is_on()))).collect();
    if groups.is_empty() {
        return Ok(report);
    }
    let total: u64 = groups.iter().flat_map(|g| &g.files).filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum::<u64>().max(1);
    let mut done = 0u64;
    let mut tracks_seen = [false; 8];
    // Ohne Windows-Encoder bleibt MPEG-Ton, wie er ist
    #[allow(unused_mut)]
    let mut mpeg_seen = [false; 8];
    for group in groups {
        let files: Vec<File> = group
            .files
            .iter()
            .map(|p| OpenOptions::new().read(true).write(true).open(p).map_err(|e| format!("{}: {e}", p.display())))
            .collect::<Res<_>>()?;
        let mut zones = group.zones.clone();
        zones.sort_by_key(|z| z.0);
        // Spuren, die irgendwo in der Gruppe umgelegt werden
        let mut any_on = [false; 8];
        for (_, f) in &zones {
            for k in 0..8 {
                any_on[k] |= f[k].is_on();
            }
        }
        let mut zi = 0usize;
        let mut fixes = [StereoFix::Off; 8];
        let mut sector_base = 0u64;
        #[cfg(windows)]
        let mut ac3: Vec<Ac3Track> = Vec::new();
        let mut lpcm_done = [0u64; 8];
        for (fi, file) in files.iter().enumerate() {
            let len = file.metadata().map_err(|e| e.to_string())?.len();
            let mut off = 0u64;
            let mut chunk = vec![0u8; SECTOR * 512];
            while off < len {
                let n = ((len - off) as usize).min(chunk.len()) / SECTOR * SECTOR;
                if n == 0 {
                    break;
                }
                read_at(file, off, &mut chunk[..n])?;
                for (si, s) in chunk[..n].chunks_exact_mut(SECTOR).enumerate() {
                    let at = off + (si * SECTOR) as u64;
                    let sector = sector_base + at / SECTOR as u64;
                    while zi < zones.len() && zones[zi].0 <= sector {
                        fixes = zones[zi].1;
                        zi += 1;
                    }
                    let h = pack_header_len(s);
                    if h + 9 > s.len() || s[h] != 0 || s[h + 1] != 0 || s[h + 2] != 1 {
                        continue;
                    }
                    let id = s[h + 3];
                    let end = (h + 6 + usize::from(u16::from_be_bytes([s[h + 4], s[h + 5]]))).min(SECTOR);
                    let p = h + 9 + usize::from(s[h + 8]);
                    if (0xC0..=0xC7).contains(&id) {
                        // MPEG-Ton: Nutzdaten direkt nach dem Paketkopf
                        let phys = usize::from(id & 7);
                        if any_on[phys] && p < end {
                            #[cfg(windows)]
                            {
                                let k = track_index(&mut ac3, Codec::Mpeg, phys as u8);
                                ac3[k].push(&files, fi, at + p as u64, &s[p..end], fixes[phys])?;
                            }
                            #[cfg(not(windows))]
                            {
                                mpeg_seen[phys] |= fixes[phys].is_on();
                            }
                        }
                        continue;
                    }
                    if id != 0xBD || p + 7 > end {
                        continue;
                    }
                    let sub = s[p];
                    let phys = usize::from(sub & 7);
                    let fix = fixes[phys];
                    if !any_on[phys] {
                        continue;
                    }
                    match sub & 0xF8 {
                        // Dolby Digital: die ganze Spur läuft durch, ersetzt wird nur, wo umgelegt wird
                        0x80 => {
                            #[cfg(windows)]
                            {
                                let k = track_index(&mut ac3, Codec::Ac3, phys as u8);
                                ac3[k].push(&files, fi, at + (p + 4) as u64, &s[p + 4..end], fix)?;
                            }
                        }
                        0xA0 if fix.is_on() => {
                            let info = s[p + 5];
                            let bits = match info >> 6 {
                                0 => 16,
                                1 => 20,
                                _ => 24,
                            };
                            let ch = usize::from(info & 7) + 1;
                            if ch == 2 {
                                fix_lpcm(&mut s[p + 7..end], bits, ch, fix);
                                write_at(&files, fi, at, s)?;
                                lpcm_done[phys] += 1;
                            }
                        }
                        _ => {}
                    }
                }
                off += n as u64;
                done += n as u64;
                if !progress(done as f32 / total as f32) {
                    return Err(tr!("abgebrochen", "cancelled").into());
                }
            }
            sector_base += len / SECTOR as u64;
        }
        #[cfg(windows)]
        for t in &mut ac3 {
            t.finish(&files)?;
            let n = usize::from(t.phys) + 1;
            match &t.failed {
                Some(e) => report.notes.push(trf!("Tonspur {n}: nicht umgelegt ({e})", "Audio track {n}: not changed ({e})")),
                None if t.replaced > 0 => {
                    report.units += t.replaced;
                    tracks_seen[usize::from(t.phys)] = true;
                }
                None => {}
            }
        }
        for (k, n) in lpcm_done.iter().enumerate() {
            if *n > 0 {
                report.units += n;
                tracks_seen[k] = true;
            }
        }
        for f in &files {
            f.sync_all().map_err(|e| e.to_string())?;
        }
    }
    report.tracks = tracks_seen.iter().filter(|b| **b).count();
    for (k, seen) in mpeg_seen.iter().enumerate() {
        if *seen {
            report.notes.push(trf!(
                "Tonspur {}: MPEG-Ton lässt sich nicht umlegen und bleibt, wie er ist.",
                "Audio track {}: MPEG audio cannot be changed and stays as it is.",
                k + 1
            ));
        }
    }
    report.notes.dedup();
    Ok(report)
}

fn read_at(file: &File, off: u64, buf: &mut [u8]) -> Res<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while done < buf.len() {
            let n = file.seek_read(&mut buf[done..], off + done as u64).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("read".into());
            }
            done += n;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::FileExt;
        file.read_exact_at(buf, off).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lpcm_16_bit_copies_left() {
        // L = 1, R = 2 (16 Bit, Big-Endian), drei Abtastpaare
        let mut d: Vec<u8> = (0..3).flat_map(|_| [0u8, 1, 0, 2]).collect();
        fix_lpcm(&mut d, 16, 2, StereoFix::LeftToBoth);
        assert_eq!(d, [0, 1, 0, 1].repeat(3));
        let mut d: Vec<u8> = (0..3).flat_map(|_| [0u8, 1, 0, 2]).collect();
        fix_lpcm(&mut d, 16, 2, StereoFix::RightToBoth);
        assert_eq!(d, [0, 2, 0, 2].repeat(3));
    }

    #[test]
    fn lpcm_24_bit_copies_low_bytes() {
        // zwei Abtastwerte je Kanal: oben L0 R0 L1 R1, unten l0 r0 l1 r1
        let mut d = vec![0, 1, 0, 2, 0, 3, 0, 4, 11, 12, 13, 14];
        fix_lpcm(&mut d, 24, 2, StereoFix::RightToBoth);
        assert_eq!(d, vec![0, 2, 0, 2, 0, 4, 0, 4, 12, 12, 14, 14]);
    }

    #[test]
    fn dialnorm_roundtrip() {
        let mut f = vec![0x0B, 0x77, 0, 0, 0x1C, 0x40, 0x40 | 0x05, 0x40];
        let v = ac3_dialnorm(&f);
        set_ac3_dialnorm(&mut f, 27);
        assert_eq!(ac3_dialnorm(&f), 27);
        assert_eq!(f[6] >> 5, 2, "acmod bleibt");
        set_ac3_dialnorm(&mut f, v);
        assert_eq!(f, vec![0x0B, 0x77, 0, 0, 0x1C, 0x40, 0x45, 0x40]);
    }
}
