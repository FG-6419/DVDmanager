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
//! - MPEG-Ton lässt sich so nicht neu kodieren und bleibt, wie er ist.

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

/// Legt den Kanal einer AC-3-Stereo-Spur um: Rahmen hinein, ersetzte Rahmen in derselben
/// Reihenfolge heraus (mit etwas Verzögerung; der Rest kommt mit `finish`).
#[cfg(windows)]
pub struct Ac3Fixer {
    fix: StereoFix,
    dec: crate::engine::audio::MfDecoder,
    enc: crate::engine::audio::MfEncoder,
    kbps: u32,
    /// Noch zu verwerfende Abtastwerte (je Kanal) am Anfang
    skip: usize,
    pcm: Vec<f32>,
    enc_out: Vec<u8>,
    /// Länge und Dialognormierung der Rahmen, deren Ersatz noch aussteht
    waiting: VecDeque<(usize, u8)>,
}

#[cfg(windows)]
impl Ac3Fixer {
    /// Für eine Spur, deren erster Rahmen `first` ist. `None`, wenn sie nicht Stereo mit
    /// 48 kHz ist oder Decoder/Encoder fehlen.
    pub fn new(first: &[u8], fix: StereoFix) -> Result<Self, String> {
        let kbps = ac3_kbps(first).ok_or_else(|| tr!("kein Dolby-Digital-Ton mit 48 kHz", "no Dolby Digital audio at 48 kHz").to_string())?;
        if ac3_acmod(first) != Some(2) {
            return Err(tr!("Spur ist nicht Stereo", "track is not stereo").into());
        }
        let dec = crate::engine::audio::MfDecoder::full(Codec::Ac3, 2)
            .filter(|d| d.channels() == 2)
            .ok_or_else(|| tr!("Dolby-Digital-Decoder von Windows fehlt", "Windows Dolby Digital decoder missing").to_string())?;
        let enc = crate::engine::audio::MfEncoder::new(2, kbps)
            .ok_or_else(|| tr!("Dolby-Digital-Encoder von Windows fehlt", "Windows Dolby Digital encoder missing").to_string())?;
        Ok(Self { fix, dec, enc, kbps, skip: AC3_DELAY, pcm: Vec::new(), enc_out: Vec::new(), waiting: VecDeque::new() })
    }

    pub fn kbps(&self) -> u32 {
        self.kbps
    }

    /// Nimmt einen Rahmen; liefert fertige Ersatzrahmen (je einer für einen früheren
    /// Rahmen, in Reihenfolge). `None` im Ergebnis: dieser Rahmen bleibt, wie er war.
    pub fn feed(&mut self, frame: &[u8]) -> Vec<Option<Vec<u8>>> {
        let dialnorm = if ac3_acmod(frame) == Some(2) && frame.len() >= 8 { ac3_dialnorm(frame) } else { 31 };
        self.waiting.push_back((frame.len(), dialnorm));
        let mut pcm = self.dec.decode_raw(frame);
        self.fix.apply_interleaved(&mut pcm);
        let drop = (self.skip * 2).min(pcm.len());
        self.skip -= drop / 2;
        self.pcm.extend_from_slice(&pcm[drop..]);
        self.encode_ready();
        self.take_frames()
    }

    /// Restliche Rahmen: Stille hinterher, damit der Encoder alles herausgibt.
    pub fn finish(&mut self) -> Vec<Option<Vec<u8>>> {
        let want = self.waiting.len() * 1536 * 2 + 1536 * 2 * 2;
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
        let step = 1536 * 2;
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
            let Some(s) = find_sync(&self.enc_out, pos, Codec::Ac3) else { break };
            let Some(len) = frame_len(&self.enc_out[s..], Codec::Ac3) else {
                pos = s + 1;
                continue;
            };
            if s + len > self.enc_out.len() {
                pos = s;
                break;
            }
            let (want_len, dialnorm) = self.waiting.pop_front().unwrap_or((0, 31));
            let mut f = self.enc_out[s..s + len].to_vec();
            if len == want_len {
                if ac3_acmod(&f) == Some(2) {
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

/// Lage eines Stücks Nutzdaten: fortlaufende Byte-Nummer im Strom der Spur, Datei, Stelle.
#[derive(Clone, Copy)]
struct Seg {
    at: u64,
    file: usize,
    off: u64,
    len: usize,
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

/// Strom einer AC-3-Spur, verteilt auf viele Pakete.
#[cfg(windows)]
struct Ac3Track {
    phys: u8,
    fix: StereoFix,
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
    fn new(phys: u8, fix: StereoFix) -> Self {
        Self { phys, fix, fixer: None, failed: None, buf: Vec::new(), buf_at: 0, total: 0, segs: VecDeque::new(), frames: VecDeque::new(), replaced: 0 }
    }

    fn push(&mut self, files: &[File], file: usize, off: u64, data: &[u8]) -> Res<()> {
        if self.failed.is_some() {
            return Ok(());
        }
        self.segs.push_back(Seg { at: self.total, file, off, len: data.len() });
        self.total += data.len() as u64;
        self.buf.extend_from_slice(data);
        let mut pos = 0;
        loop {
            let Some(s) = find_sync(&self.buf, pos, Codec::Ac3) else {
                pos = self.buf.len().saturating_sub(1);
                break;
            };
            let Some(len) = frame_len(&self.buf[s..], Codec::Ac3).filter(|l| *l > 7) else {
                pos = s + 1;
                continue;
            };
            if s + len > self.buf.len() {
                pos = s;
                break;
            }
            let frame = self.buf[s..s + len].to_vec();
            if self.fixer.is_none() {
                match Ac3Fixer::new(&frame, self.fix) {
                    Ok(f) => self.fixer = Some(f),
                    Err(e) => {
                        self.failed = Some(e);
                        return Ok(());
                    }
                }
            }
            self.frames.push_back((self.buf_at + s as u64, len));
            let out = self.fixer.as_mut().map(|f| f.feed(&frame)).unwrap_or_default();
            self.write(files, out)?;
            pos = s + len;
        }
        self.buf.drain(..pos);
        self.buf_at += pos as u64;
        Ok(())
    }

    fn finish(&mut self, files: &[File]) -> Res<()> {
        let out = match self.fixer.as_mut() {
            Some(f) if self.failed.is_none() => f.finish(),
            _ => return Ok(()),
        };
        self.write(files, out)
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

/// Legt in allen Dateigruppen (je Gruppe ein fortlaufender Strom, z. B. VTS_01_1..n.VOB)
/// die Kanäle der gewählten Spuren um. `fixes` je physischer Tonspur.
pub fn fix_groups(groups: &[Vec<PathBuf>], fixes: &[StereoFix; 8], progress: &mut dyn FnMut(f32) -> bool) -> Res<StereoReport> {
    let mut report = StereoReport::default();
    if fixes.iter().all(|f| !f.is_on()) {
        return Ok(report);
    }
    let total: u64 = groups.iter().flatten().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum::<u64>().max(1);
    let mut done = 0u64;
    let mut tracks_seen = [false; 8];
    let mut mpeg_seen = [false; 8];
    for group in groups {
        let files: Vec<File> = group
            .iter()
            .map(|p| OpenOptions::new().read(true).write(true).open(p).map_err(|e| format!("{}: {e}", p.display())))
            .collect::<Res<_>>()?;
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
                    let h = pack_header_len(s);
                    if h + 9 > s.len() || s[h] != 0 || s[h + 1] != 0 || s[h + 2] != 1 {
                        continue;
                    }
                    let id = s[h + 3];
                    let end = (h + 6 + usize::from(u16::from_be_bytes([s[h + 4], s[h + 5]]))).min(SECTOR);
                    let p = h + 9 + usize::from(s[h + 8]);
                    if (0xC0..=0xC7).contains(&id) && fixes[usize::from(id & 7)].is_on() {
                        mpeg_seen[usize::from(id & 7)] = true;
                        continue;
                    }
                    if id != 0xBD || p + 7 > end {
                        continue;
                    }
                    let sub = s[p];
                    let phys = usize::from(sub & 7);
                    let fix = fixes[phys];
                    if !fix.is_on() {
                        continue;
                    }
                    match sub & 0xF8 {
                        0x80 => {
                            #[cfg(windows)]
                            {
                                let k = match ac3.iter().position(|t| usize::from(t.phys) == phys) {
                                    Some(k) => k,
                                    None => {
                                        ac3.push(Ac3Track::new(phys as u8, fix));
                                        ac3.len() - 1
                                    }
                                };
                                ac3[k].push(&files, fi, at + (p + 4) as u64, &s[p + 4..end])?;
                            }
                        }
                        0xA0 => {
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
