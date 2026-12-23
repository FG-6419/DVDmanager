//! Einstellungen und Größenrechnung: Was bleibt erhalten, wie stark wird verkleinert,
//! und passt alles auf den Rohling?

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::dvd::model::{CellKey, CellStats, Disc};
use crate::dvd::source::Space;
use crate::dvd::SECTOR;
use crate::mpeg2::requant::VideoOpts;

/// Geschätzter Restanteil, wenn ein Abschnitt nur als Standbild bleibt.
pub const STILL_RATIO: f64 = 0.12;
/// Zielgröße, wenn keine Grenze gelten soll.
pub const NO_TARGET: u64 = 1 << 40;
/// Reserve gegen Abweichungen beim Verkleinern.
pub const SAFETY: f64 = 0.992;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum VideoMode {
    /// Unverändert übernehmen
    Keep,
    /// So weit verkleinern, dass alles passt
    Auto,
    /// Fester Anteil (0.05..1.0)
    Custom(f32),
    /// Nur noch ein Standbild je Zelle
    Still,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Smoothing {
    Off,
    Low,
    Medium,
    High,
}

impl Smoothing {
    pub fn cutoff(self) -> u8 {
        match self {
            Smoothing::Off => 64,
            Smoothing::Low => 44,
            Smoothing::Medium => 30,
            Smoothing::High => 18,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Smoothing::Off => tr!("Aus", "Off"),
            Smoothing::Low => tr!("Leicht", "Light"),
            Smoothing::Medium => tr!("Mittel", "Medium"),
            Smoothing::High => tr!("Stark", "Strong"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ItemId {
    Title(usize),
    Menu(u8),
    Unused(u8),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ItemSettings {
    pub video: VideoMode,
    pub smoothing: Smoothing,
    pub audio: [bool; 8],
    pub subs: [bool; 32],
    /// Je Tonspur (physische Nummer): einen Stereo-Kanal auf beide Seiten legen
    #[serde(default, skip_serializing_if = "no_stereo_fix")]
    pub stereo: [StereoFix; 8],
    /// Kamerawinkel (0 = erster) bei Titeln mit mehreren Winkeln. Gilt für Vorschau und
    /// Neu-Zusammenstellen; die ganze DVD behält alle Winkel.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: u8,
    /// Tonversatz in Millisekunden: positiv = Ton später (eilt nach), negativ = früher.
    /// Gilt für alle Tonspuren des Titels bzw. Eintrags.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub audio_delay_ms: i32,
}

/// Größter einstellbarer Tonversatz (Millisekunden, je Richtung).
pub const AUDIO_DELAY_MAX_MS: i32 = 1_000;

fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

pub fn no_stereo_fix(f: &[StereoFix; 8]) -> bool {
    f.iter().all(|s| !s.is_on())
}

impl Default for ItemSettings {
    fn default() -> Self {
        Self { video: VideoMode::Keep, smoothing: Smoothing::Off, audio: [true; 8], subs: [true; 32], stereo: [StereoFix::Off; 8], angle: 0, audio_delay_ms: 0 }
    }
}

/// Schnitt innerhalb eines Eintrags. Zeiten zählen ab dem Beginn des ersten gewählten Kapitels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Cut {
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    /// Bildgenau schneiden; sonst am nächsten Schlüsselbild (Anfang der VOBU).
    pub exact: bool,
    /// Schnittmodus „Ausschneiden“: Das Stück zwischen Anfang und Ende entfällt, was davor
    /// und danach liegt, wird zusammengeführt. Sonst bleibt nur das Stück dazwischen.
    #[serde(default, skip_serializing_if = "is_false")]
    pub remove: bool,
}

impl Cut {
    pub fn is_active(&self) -> bool {
        self.start_ms.is_some() || self.end_ms.is_some()
    }

    /// Schneidet der Schnitt wirklich etwas ab? Marken genau am Rand (vorbelegt) zählen nicht.
    pub fn is_trim(&self, total: u64) -> bool {
        if self.remove {
            return self.kept_ms(total) < total;
        }
        self.start() > CUT_EDGE_MS || self.end().saturating_add(CUT_EDGE_MS) < total
    }

    /// Bereiche, die nach dem Schnitt bleiben (Zeitachse des Eintrags, Länge `total`).
    /// Beim Behalten einer, beim Ausschneiden bis zu zwei (davor und danach).
    pub fn kept_ranges(&self, total: u64) -> Vec<(u64, u64)> {
        let (a, b) = self.effective(total);
        let b = b.min(total);
        if !self.remove {
            return vec![(a, b)];
        }
        // Ohne beide Marken wird nichts ausgeschnitten. Ebenso, wenn beide noch am Rand
        // stehen (vorbelegt beim Hinzufügen): Erst ein Verschieben markiert ein Stück.
        let untouched = a == 0 && b >= total;
        if self.start_ms.is_none() || self.end_ms.is_none() || b <= a || untouched {
            return vec![(0, total)];
        }
        [(0, a), (b, total)].into_iter().filter(|(x, y)| y > x && y - x > CUT_EDGE_MS).collect()
    }

    /// Länge nach dem Schnitt.
    pub fn kept_ms(&self, total: u64) -> u64 {
        self.kept_ranges(total).iter().map(|(a, b)| b - a).sum()
    }

    /// Anfang und Ende, wobei Marken am Rand als "kein Schnitt" gelten.
    pub fn effective(&self, total: u64) -> (u64, u64) {
        let start = if self.start() <= CUT_EDGE_MS { 0 } else { self.start() };
        let end = if self.end().saturating_add(CUT_EDGE_MS) >= total { u64::MAX } else { self.end() };
        (start, end)
    }

    /// Vorbelegung: ganzer gewählter Bereich.
    pub fn whole(total: u64, exact: bool) -> Self {
        Self { start_ms: Some(0), end_ms: Some(total), exact, remove: false }
    }

    pub fn start(&self) -> u64 {
        self.start_ms.unwrap_or(0)
    }

    pub fn end(&self) -> u64 {
        self.end_ms.unwrap_or(u64::MAX)
    }
}

/// Abstand zum Rand, ab dem eine Marke als Schnitt zählt (eine halbe Bilddauer).
pub const CUT_EDGE_MS: u64 = 20;

/// Ein Eintrag beim Neu-Zusammenstellen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReauthorEntry {
    pub title: usize,
    pub first_chapter: usize,
    /// Einschließlich; Index in den Kapiteln des Titels.
    pub last_chapter: usize,
    pub settings: ItemSettings,
    pub cut: Cut,
    /// Eigene Kapitelmarken (Millisekunden, gleiche Zeitachse wie der Schnitt, also ab
    /// dem Beginn des ersten gewählten Kapitels). Kapitel 1 beginnt immer am Anfang und
    /// steht nicht in der Liste. `None`: die Kapitel der DVD bleiben.
    #[serde(default)]
    pub chapter_marks: Option<Vec<u64>>,
    /// Ein- und Ausblenden am Anfang und Ende des Eintrags
    #[serde(default)]
    pub fade: Fades,
    /// Eigener Name, z. B. für die Datei beim Export als Einzeldateien
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Zweiter Teil nach dem Ausschneiden eines Stücks: läuft nahtlos im selben Titel
    /// weiter wie der vorige Eintrag (siehe [`Plan::joins_prev`]).
    #[serde(default, skip_serializing_if = "is_false")]
    pub joined: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Art einer Blende.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FadeKind {
    #[default]
    None,
    /// Aus Schwarz einblenden bzw. nach Schwarz abblenden
    Black,
    /// Aus Weiß bzw. nach Weiß
    White,
}

/// Blenden eines Eintrags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fades {
    pub fade_in: FadeKind,
    pub fade_out: FadeKind,
    /// Dauer der Einblende in Millisekunden (0 = Standard)
    pub ms: u32,
    /// Dauer der Ausblende in Millisekunden (0 = wie die Einblende, so bleiben ältere
    /// Projekte mit nur einer Dauer gleich)
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub ms_out: u32,
    /// Ton mit ein- und ausblenden (sonst läuft er in voller Lautstärke weiter)
    #[serde(default)]
    pub audio: bool,
    /// Schnittmodus „Ausschneiden“: Blende an der Nahtstelle, also Ausblenden vor dem
    /// entfernten Stück und Einblenden danach
    #[serde(default, skip_serializing_if = "is_no_fade")]
    pub seam: FadeKind,
    /// Dauer der Aus- und der Einblende an der Nahtstelle (0 = Standard)
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub seam_ms: u32,
}

fn is_no_fade(k: &FadeKind) -> bool {
    *k == FadeKind::None
}

/// Standarddauer einer Blende.
pub const FADE_DEFAULT_MS: u32 = 1_000;

impl Fades {
    pub fn is_active(&self) -> bool {
        self.fade_in != FadeKind::None || self.fade_out != FadeKind::None || self.seam != FadeKind::None
    }

    /// Eingestellte Dauer der Blende an der Nahtstelle (je Seite).
    pub fn seam_len(&self) -> f64 {
        f64::from(if self.seam_ms == 0 { FADE_DEFAULT_MS } else { self.seam_ms })
    }

    /// Eingestellte Dauer der Einblende.
    pub fn in_ms(&self) -> f64 {
        f64::from(if self.ms == 0 { FADE_DEFAULT_MS } else { self.ms })
    }

    /// Eingestellte Dauer der Ausblende.
    pub fn out_ms(&self) -> f64 {
        if self.ms_out == 0 { self.in_ms() } else { f64::from(self.ms_out) }
    }

    /// Wirksame Längen von Ein- und Ausblende im sichtbaren Bereich `start..end`: jede
    /// höchstens halb so lang wie der Bereich.
    pub fn lens(&self, start: f64, end: f64) -> (f64, f64) {
        let half = ((end - start) / 2.0).max(1.0);
        (self.in_ms().min(half), self.out_ms().min(half))
    }

    /// Wie [`Fades::at`], aber nur innerhalb von `start..=end`. Für die Vorschau des ganzen
    /// Titels: Außerhalb des Schnitts läuft das Bild unverändert weiter, statt schwarz
    /// oder weiß zu bleiben.
    pub fn at_inside(&self, t: f64, start: f64, end: f64) -> Option<(f32, FadeKind)> {
        if t < start || t > end {
            return None;
        }
        self.at(t, start, end)
    }

    /// Sichtbarkeit des Bildes (1 = voll, 0 = ganz Schwarz/Weiß) und Zielfarbe an einer
    /// Stelle `t` der Zeitachse des Eintrags, wenn der sichtbare Bereich `start..end` ist.
    /// `None`, wenn dort keine Blende wirkt.
    pub fn at(&self, t: f64, start: f64, end: f64) -> Option<(f32, FadeKind)> {
        let (d_in, d_out) = self.lens(start, end);
        let mut out: Option<(f32, FadeKind)> = None;
        if self.fade_in != FadeKind::None && t < start + d_in {
            let a = ((t - start) / d_in).clamp(0.0, 1.0) as f32;
            out = Some((a, self.fade_in));
        }
        if self.fade_out != FadeKind::None && t > end - d_out {
            let a = ((end - t) / d_out).clamp(0.0, 1.0) as f32;
            if out.is_none_or(|o| a < o.0) {
                out = Some((a, self.fade_out));
            }
        }
        out
    }
}

/// Vorgabe für den Mindestabstand zwischen zwei Kapitelmarken.
pub const CHAPTER_GAP_DEFAULT_MS: u64 = 1_000;
/// Kleinster einstellbarer Abstand. Kapitel beginnen auf der DVD immer am Anfang einer
/// VOBU (meist 0,4–0,6 s, höchstens 1 s lang); Marken in derselben VOBU werden beim
/// Export zu einem Kapitel.
pub const CHAPTER_GAP_MIN_MS: u64 = 500;
/// Größter einstellbarer Abstand.
pub const CHAPTER_GAP_MAX_MS: u64 = 10_000;

static CHAPTER_GAP_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(CHAPTER_GAP_DEFAULT_MS);

/// Mindestabstand zwischen zwei Kapitelmarken (einstellbar).
pub fn min_chapter_gap_ms() -> u64 {
    CHAPTER_GAP_MS.load(std::sync::atomic::Ordering::Relaxed)
}

/// Setzt den Mindestabstand (wird auf den erlaubten Bereich begrenzt).
pub fn set_min_chapter_gap_ms(ms: u64) {
    CHAPTER_GAP_MS.store(ms.clamp(CHAPTER_GAP_MIN_MS, CHAPTER_GAP_MAX_MS), std::sync::atomic::Ordering::Relaxed);
}

impl ReauthorEntry {
    pub fn new(title: usize, first_chapter: usize, last_chapter: usize, settings: ItemSettings) -> Self {
        Self { title, first_chapter, last_chapter, settings, cut: Cut::default(), chapter_marks: None, fade: Fades::default(), name: None, joined: false }
    }

    /// Teile, die ausgegeben werden, mit einfachem Schnitt und ihren Blenden. Beim Behalten
    /// einer; beim Ausschneiden bis zu zwei, wobei die Blende der Nahtstelle zur Aus- bzw.
    /// Einblende der Teile wird.
    pub fn output_parts(&self, total: u64) -> Vec<(Cut, Fades)> {
        if !self.cut.remove {
            return vec![(self.cut, self.fade)];
        }
        let f = self.fade;
        let ranges = self.cut.kept_ranges(total);
        let two = ranges.len() == 2;
        ranges
            .into_iter()
            .enumerate()
            .map(|(k, (a, b))| {
                let mut p = Fades { seam: FadeKind::None, seam_ms: 0, ..f };
                let (in_ms, out_ms, seam_ms) = (f.in_ms() as u32, f.out_ms() as u32, f.seam_len() as u32);
                if two && k == 0 {
                    p.fade_out = f.seam;
                    p.ms = in_ms;
                    p.ms_out = seam_ms;
                } else if two {
                    p.fade_in = f.seam;
                    p.ms = seam_ms;
                    p.ms_out = out_ms;
                }
                (Cut { start_ms: Some(a), end_ms: Some(b), exact: self.cut.exact, remove: false }, p)
            })
            .collect()
    }

    /// Wirksame Blenden: nur bei bildgenauem Schnitt. Ohne ihn wird an Bildgruppen
    /// geschnitten und nichts neu kodiert; eingestellte Werte bleiben aber erhalten.
    pub fn active_fade(&self) -> Fades {
        if self.cut.exact {
            self.fade
        } else {
            Fades::default()
        }
    }

    /// Kapitelanfänge der DVD im gewählten Bereich (ohne das erste Kapitel), auf der
    /// Zeitachse des Eintrags.
    pub fn original_marks(&self, disc: &Disc) -> Vec<u64> {
        let Some(t) = disc.titles.get(self.title) else { return Vec::new() };
        let base = t.chapters.get(self.first_chapter).map(|c| c.start_ms).unwrap_or(0);
        t.chapters
            .iter()
            .take(self.last_chapter + 1)
            .skip(self.first_chapter + 1)
            .map(|c| c.start_ms.saturating_sub(base))
            .collect()
    }

    /// Sortiert, entfernt doppelte und zu dicht liegende Marken sowie Marken am Anfang.
    pub fn normalize_marks(marks: &mut Vec<u64>) {
        Self::normalize_marks_gap(marks, min_chapter_gap_ms());
    }

    /// Wie `normalize_marks`, mit vorgegebenem Mindestabstand.
    pub fn normalize_marks_gap(marks: &mut Vec<u64>, gap: u64) {
        marks.sort_unstable();
        let mut out: Vec<u64> = Vec::with_capacity(marks.len());
        for &m in marks.iter() {
            let last = out.last().copied().unwrap_or(0);
            if m >= gap && m >= last + gap {
                out.push(m);
            }
        }
        *marks = out;
    }

    /// Ersetzt die Marke `existing` durch eine an `new_at`. Beim Verschieben entfällt
    /// außerdem die bisherige Stelle `moved_from` der verschobenen Marke.
    pub fn replace_mark(marks: &mut Vec<u64>, existing: u64, moved_from: Option<u64>, new_at: u64) {
        for old in std::iter::once(existing).chain(moved_from) {
            if let Some(k) = marks.iter().position(|m| *m == old) {
                marks.remove(k);
            }
        }
        marks.push(new_at);
        Self::normalize_marks(marks);
        marks.truncate(98);
    }

    /// Eigene Kapitelmarken auf der Zeitachse der Ausgabe (nach dem Schnitt).
    /// Marken außerhalb des geschnittenen Bereichs entfallen.
    pub fn output_marks(&self, disc: &Disc) -> Option<Vec<u64>> {
        let marks = self.chapter_marks.as_ref()?;
        let total = entry_duration_ms(disc, self);
        // Beim Ausschneiden zwei Bereiche, die in der Ausgabe aneinanderschließen
        let mut out: Vec<u64> = Vec::new();
        let mut offset = 0;
        for (start, end) in self.cut.kept_ranges(total) {
            out.extend(marks.iter().filter(|m| **m > start && **m < end).map(|m| offset + m - start));
            offset += end - start;
        }
        Self::normalize_marks(&mut out);
        Some(out)
    }

    /// Anzahl der Kapitel, die der Eintrag in der neuen DVD hat.
    pub fn chapter_count(&self, disc: &Disc) -> usize {
        match self.output_marks(disc) {
            Some(m) => m.len() + 1,
            None => self.last_chapter + 1 - self.first_chapter.min(self.last_chapter),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    FullDisc,
    Reauthor,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub mode: Mode,
    pub target_sectors: u64,
    pub items: HashMap<ItemId, ItemSettings>,
    pub reauthor: Vec<ReauthorEntry>,
    pub remove_puo: bool,
    pub region_free: bool,
    /// VOB-Dateien wie auf einer normalen DVD in Teile von knapp 1 GB zerlegen.
    pub split_vob: bool,
    /// Bildmodus für alles, was noch nicht eigens eingestellt ist (Standard: Original).
    pub default_video: VideoMode,
    /// Ton an jeder Schnittstelle ganz kurz aus- und einblenden, damit es nicht knackt.
    pub declick: bool,
    /// Ausgabe danach auf beschädigte Tonrahmen und Zeitsprünge prüfen.
    pub verify: bool,
    /// Übersichtsbild (JPG) der Ausgabe: Abstand der Vorschaubilder in Sekunden.
    pub sheet_secs: Option<u32>,
    /// Neu zusammenstellen: Einträge zu einem Titel zusammenfassen, jeder Eintrag
    /// beginnt dort ein Kapitel (Kapitelmarke an jedem Schnitt).
    pub chapters_at_cuts: bool,
    /// Titelbild (JPEG/PNG), das beim MKV-Export in die Datei eingebettet wird
    pub mkv_cover: Option<std::path::PathBuf>,
    /// Das Titelbild zusätzlich als Vorspann am Anfang des Videos zeigen
    pub mkv_intro: Option<crate::engine::intro::CoverIntro>,
}

/// Ton, der nur aus einem Lautsprecher kommt: einen Kanal auf beide Seiten kopieren.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StereoFix {
    #[default]
    Off,
    /// Der linke Kanal kommt aus beiden Lautsprechern
    LeftToBoth,
    /// Der rechte Kanal kommt aus beiden Lautsprechern
    RightToBoth,
}

impl StereoFix {
    pub fn is_on(self) -> bool {
        self != StereoFix::Off
    }

    /// Ein Stereo-Abtastpaar (links, rechts) entsprechend umlegen.
    pub fn apply<T: Copy>(self, l: T, r: T) -> (T, T) {
        match self {
            StereoFix::Off => (l, r),
            StereoFix::LeftToBoth => (l, l),
            StereoFix::RightToBoth => (r, r),
        }
    }

    /// Verschachtelte Stereo-Abtastwerte (L, R, L, R …) umlegen.
    pub fn apply_interleaved<T: Copy>(self, data: &mut [T]) {
        if !self.is_on() {
            return;
        }
        for p in data.chunks_exact_mut(2) {
            (p[0], p[1]) = self.apply(p[0], p[1]);
        }
    }
}

/// Länge der Ton-Blende an Schnittstellen (je Seite).
pub const DECLICK_MS: f64 = 15.0;

/// Eine einmal aufgelöste Entscheidung für eine Zelle.
#[derive(Clone, Copy, Debug)]
pub struct CellDecision {
    pub mode: VideoMode,
    pub smooth_cutoff: u8,
    pub keep_audio: [bool; 8],
    pub keep_sub: [bool; 32],
    /// Kanal-Kopie je Tonspur (wird nach dem Schreiben angewandt)
    pub stereo: [StereoFix; 8],
    /// Tonversatz (ms), wird auf die Zeitstempel der Tonpakete gerechnet
    pub audio_delay_ms: i32,
}

impl CellDecision {
    pub fn keep_all() -> Self {
        Self {
            mode: VideoMode::Keep,
            smooth_cutoff: 64,
            keep_audio: [true; 8],
            keep_sub: [true; 32],
            stereo: [StereoFix::Off; 8],
            audio_delay_ms: 0,
        }
    }

    pub fn from_settings(s: &ItemSettings) -> Self {
        Self {
            mode: s.video,
            smooth_cutoff: s.smoothing.cutoff(),
            keep_audio: s.audio,
            keep_sub: s.subs,
            stereo: s.stereo,
            audio_delay_ms: s.audio_delay_ms.clamp(-AUDIO_DELAY_MAX_MS, AUDIO_DELAY_MAX_MS),
        }
    }

    pub fn video_opts(&self, auto_ratio: f32) -> VideoOpts {
        match self.mode {
            VideoMode::Keep => VideoOpts { ratio: 1.0, smooth_cutoff: 64, still: false },
            VideoMode::Auto => VideoOpts { ratio: auto_ratio, smooth_cutoff: self.smooth_cutoff, still: false },
            VideoMode::Custom(r) => VideoOpts { ratio: r, smooth_cutoff: self.smooth_cutoff, still: false },
            VideoMode::Still => VideoOpts { ratio: STILL_RATIO as f32, smooth_cutoff: 64, still: true },
        }
    }

    fn fixed_sectors(&self, s: &CellStats) -> f64 {
        let mut v = s.nav;
        for i in 0..8 {
            if self.keep_audio[i] {
                v += s.audio[i];
            }
        }
        for i in 0..32 {
            if self.keep_sub[i] {
                v += s.sub[i];
            }
        }
        v
    }
}

#[derive(Clone, Debug, Default)]
pub struct Estimate {
    pub video: f64,
    pub audio: f64,
    pub subs: f64,
    pub overhead: f64,
    pub total: f64,
    pub source_total: f64,
    /// Anteil, auf den "Automatisch" verkleinert
    pub auto_ratio: f32,
    pub fits: bool,
    pub auto_video_in: f64,
}

impl Plan {
    pub fn new(target_sectors: u64) -> Self {
        Self {
            mode: Mode::FullDisc,
            target_sectors,
            items: HashMap::new(),
            reauthor: Vec::new(),
            remove_puo: false,
            region_free: false,
            split_vob: true,
            default_video: VideoMode::Keep,
            declick: true,
            verify: true,
            sheet_secs: None,
            chapters_at_cuts: false,
            mkv_cover: None,
            mkv_intro: None,
        }
    }

    /// Gleiche Arbeit wie `other`? Verglichen wird, was Rückgängig zurücknimmt und was in ein
    /// Projekt gehört: Einträge, Einstellungen, Zielgröße. Ansicht (Ganze DVD oder neu
    /// zusammenstellen) und Optionen des Export-Dialogs zählen nicht.
    pub fn same_edits(&self, other: &Plan) -> bool {
        self.target_sectors == other.target_sectors
            && self.chapters_at_cuts == other.chapters_at_cuts
            && self.default_video == other.default_video
            && self.reauthor == other.reauthor
            && self.items.keys().chain(other.items.keys()).all(|id| self.settings(*id) == other.settings(*id))
    }

    /// Übernimmt die Arbeit aus `from`, behält aber die Optionen des Export-Dialogs.
    pub fn take_edits(&mut self, from: Plan) {
        *self = Plan {
            remove_puo: self.remove_puo,
            region_free: self.region_free,
            split_vob: self.split_vob,
            declick: self.declick,
            verify: self.verify,
            sheet_secs: self.sheet_secs,
            mkv_cover: self.mkv_cover.take(),
            mkv_intro: self.mkv_intro,
            ..from
        };
    }

    /// Läuft Eintrag `i` nahtlos als Fortsetzung des vorigen weiter? Nur solange er
    /// direkt hinter dem Teil steht, aus dem er beim Ausschneiden entstanden ist (gleicher
    /// Bereich der DVD, dahinter). Verschieben, Kopieren oder Löschen heben das von selbst auf.
    pub fn joins_prev(&self, i: usize) -> bool {
        let (Some(e), Some(p)) = (self.reauthor.get(i), i.checked_sub(1).and_then(|k| self.reauthor.get(k))) else { return false };
        e.joined
            && p.title == e.title
            && p.first_chapter == e.first_chapter
            && p.last_chapter == e.last_chapter
            && p.cut.end_ms.is_some_and(|end| end <= e.cut.start())
    }

    /// Plan für die Ausgabe: Einträge im Schnittmodus „Ausschneiden“ werden zu Einträgen
    /// mit einfachem Schnitt. Liegt vor und nach dem entfernten Stück etwas, entstehen zwei
    /// Teile, die als ein Titel nahtlos ineinander übergehen (siehe [`Plan::joins_prev`]);
    /// die Blende der Nahtstelle wird zur Aus- bzw. Einblende der Teile.
    pub fn expanded(&self, disc: &Disc) -> Plan {
        let mut out = self.clone();
        if !self.reauthor.iter().any(|e| e.cut.remove) {
            return out;
        }
        out.reauthor = Vec::with_capacity(self.reauthor.len() + 1);
        for e in &self.reauthor {
            if !e.cut.remove {
                out.reauthor.push(e.clone());
                continue;
            }
            let total = entry_duration_ms(disc, e);
            for (k, (cut, fade)) in e.output_parts(total).into_iter().enumerate() {
                let mut p = e.clone();
                p.cut = cut;
                p.fade = fade;
                if k > 0 {
                    p.name = None;
                    p.joined = true;
                }
                out.reauthor.push(p);
            }
        }
        out
    }

    /// Welche Einträge zusammen einen Titel der neuen DVD bilden (Indizes in `reauthor`).
    /// Ohne `chapters_at_cuts` ist jeder Eintrag ein eigener Titel. Mit der Option werden
    /// aufeinanderfolgende Einträge zusammengefasst, solange Bild, Ton und Untertitel
    /// gleich aufgebaut sind (ein Titel kann nur ein Format haben); sonst beginnt ein
    /// neuer Titel.
    pub fn title_groups(&self, disc: &Disc) -> Vec<Vec<usize>> {
        let attrs = |e: &ReauthorEntry| -> Option<&[u8]> {
            let t = disc.titles.get(e.title)?;
            let v = disc.vts.get(&t.vts)?;
            // Nur die Angaben für die Titel (ab 0x200), nicht die für Menüs
            v.raw.get(0x200..crate::engine::author::ATTR_END)
        };
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for (i, e) in self.reauthor.iter().enumerate() {
            let join = (self.chapters_at_cuts || self.joins_prev(i))
                && groups.last().and_then(|g| g.last()).is_some_and(|&p| {
                    let a = attrs(&self.reauthor[p]);
                    a.is_some() && a == attrs(e)
                });
            match groups.last_mut() {
                Some(g) if join => g.push(i),
                _ => groups.push(vec![i]),
            }
        }
        groups
    }

    /// Plan für die Ausgabe gewählter Titel in eine einzige Datei. selected bezieht sich
    /// auf die Titel der DVD oder, beim Neu-Zusammenstellen, auf die Einträge der Liste.
    pub fn for_single_file(&self, disc: &Disc, selected: &[bool], keep_target: bool) -> Plan {
        let is_on = |i: usize| selected.get(i).copied().unwrap_or(false);
        let entries: Vec<ReauthorEntry> = match self.mode {
            Mode::FullDisc => disc
                .titles
                .iter()
                .enumerate()
                .filter(|(i, _)| is_on(*i))
                .map(|(i, t)| ReauthorEntry {
                    title: i,
                    first_chapter: 0,
                    last_chapter: t.chapters.len().saturating_sub(1),
                    settings: self.settings(ItemId::Title(i)),
                    cut: Cut::default(),
                    chapter_marks: None,
                    fade: Fades::default(),
                    name: None,
                    joined: false,
                })
                .collect(),
            Mode::Reauthor => self
                .reauthor
                .iter()
                .enumerate()
                .filter(|(i, _)| is_on(*i))
                .map(|(_, e)| e.clone())
                .collect(),
        };
        let mut plan = self.clone();
        plan.mode = Mode::Reauthor;
        plan.reauthor = entries;
        if !keep_target {
            plan.target_sectors = NO_TARGET;
        }
        plan
    }

    pub fn settings(&self, id: ItemId) -> ItemSettings {
        self.items.get(&id).cloned().unwrap_or(ItemSettings { video: self.default_video, ..Default::default() })
    }

    /// Behält in allen Titeln nur Ton und Untertitel einer Sprache, sofern es sie gibt.
    pub fn keep_only_language(&mut self, disc: &Disc, lang: &str) {
        for (i, t) in disc.titles.iter().enumerate() {
            let id = ItemId::Title(i);
            let mut s = self.settings(id);
            if t.audio.iter().any(|a| a.attr.lang == lang) {
                for a in &t.audio {
                    s.audio[a.phys as usize] = a.attr.lang == lang;
                }
            }
            if t.subs.iter().any(|a| a.attr.lang == lang) {
                for a in &t.subs {
                    for p in &a.phys {
                        s.subs[*p as usize] = a.attr.lang == lang;
                    }
                }
            }
            self.items.insert(id, s);
        }
    }

    /// Entscheidung für eine Zelle im Ganze-DVD-Modus.
    pub fn decide(&self, disc: &Disc, key: &CellKey) -> CellDecision {
        let (space, vob, cell) = *key;
        if space.menu {
            return CellDecision::from_settings_menu(&self.settings(ItemId::Menu(space.vts)));
        }
        if let Some(&owner) = disc.cell_owner.get(&(space, vob, cell)) {
            return CellDecision::from_settings(&self.settings(ItemId::Title(owner)));
        }
        CellDecision::from_settings_menu(&self.settings(ItemId::Unused(space.vts)))
    }

    /// Standardwerte: Hauptfilm-Sprachfilter übernehmen wir aus der Oberfläche.
    pub fn estimate(&self, disc: &Disc) -> Estimate {
        let mut e = Estimate { auto_ratio: 1.0, ..Default::default() };
        let mut fixed_video = 0.0;
        let mut auto_video = 0.0;
        let mut account = |stats: &CellStats, d: &CellDecision, e: &mut Estimate| {
            e.source_total += stats.total;
            e.overhead += stats.nav;
            for i in 0..8 {
                if d.keep_audio[i] {
                    e.audio += stats.audio[i];
                }
            }
            for i in 0..32 {
                if d.keep_sub[i] {
                    e.subs += stats.sub[i];
                }
            }
            match d.mode {
                VideoMode::Keep => fixed_video += stats.video,
                VideoMode::Auto => auto_video += stats.video,
                VideoMode::Custom(r) => fixed_video += stats.video * f64::from(r),
                VideoMode::Still => fixed_video += stats.video * STILL_RATIO,
            }
        };

        match self.mode {
            Mode::FullDisc => {
                for (key, stats) in &disc.stats {
                    let d = self.decide(disc, key);
                    account(stats, &d, &mut e);
                }
                e.overhead += ifo_overhead(disc);
            }
            Mode::Reauthor => {
                for entry in &self.reauthor {
                    let d = CellDecision::from_settings(&entry.settings);
                    let keep = entry_kept_fraction(disc, entry);
                    for key in reauthor_cells(disc, entry) {
                        let mut stats = disc.stats_for(&key);
                        stats.scale(keep);
                        account(&stats, &d, &mut e);
                    }
                    e.overhead += 40.0;
                }
                e.overhead += 10.0;
            }
        }

        let target = self.target_sectors as f64 * SAFETY;
        let fixed = e.overhead + e.audio + e.subs + fixed_video;
        let room = target - fixed;
        e.auto_video_in = auto_video;
        let ratio = if auto_video > 0.0 { (room / auto_video).clamp(0.05, 1.0) } else { 1.0 };
        e.auto_ratio = ratio as f32;
        e.video = fixed_video + auto_video * ratio;
        e.total = e.video + e.audio + e.subs + e.overhead;
        e.fits = e.total <= self.target_sectors as f64 + 0.5;
        e
    }

    /// Plan-Werte passend zum, was gerade ausgewählt ist.
    pub fn out_stats_for_item(&self, stats: &CellStats, s: &ItemSettings, auto_ratio: f32) -> f64 {
        let d = CellDecision::from_settings(s);
        let v = match s.video {
            VideoMode::Keep => stats.video,
            VideoMode::Auto => stats.video * f64::from(auto_ratio),
            VideoMode::Custom(r) => stats.video * f64::from(r),
            VideoMode::Still => stats.video * STILL_RATIO,
        };
        d.fixed_sectors(stats) + v
    }
}

impl CellDecision {
    /// Menüs und ungenutzte Bereiche behalten immer alle Spuren.
    pub fn from_settings_menu(s: &ItemSettings) -> Self {
        Self {
            mode: s.video,
            smooth_cutoff: s.smoothing.cutoff(),
            keep_audio: [true; 8],
            keep_sub: [true; 32],
            stereo: [StereoFix::Off; 8],
            audio_delay_ms: 0,
        }
    }
}

/// Sektoren der Tabellen (IFO und Sicherungskopie).
pub fn ifo_overhead(disc: &Disc) -> f64 {
    let mut n = disc.vmg.raw.len() * 2;
    for v in disc.vts.values() {
        n += v.raw.len() * 2;
    }
    (n / SECTOR) as f64
}

/// Zellen eines Neu-Zusammenstellen-Eintrags in Abspielreihenfolge (ohne Zusatzwinkel).
pub fn reauthor_cells(disc: &Disc, entry: &ReauthorEntry) -> Vec<CellKey> {
    let mut out = Vec::new();
    for (_, _, key) in reauthor_play_cells(disc, entry) {
        out.push(key);
    }
    out
}

/// (PGC-Index, Zellenindex in der PGC, Schlüssel)
pub fn reauthor_play_cells(disc: &Disc, entry: &ReauthorEntry) -> Vec<(usize, usize, CellKey)> {
    let Some(t) = disc.titles.get(entry.title) else { return Vec::new() };
    let Some(v) = disc.vts.get(&t.vts) else { return Vec::new() };
    let first = t.chapters.get(entry.first_chapter).map(|c| c.first_cell_idx).unwrap_or(0);
    let end = t.chapters.get(entry.last_chapter + 1).map(|c| c.first_cell_idx).unwrap_or(t.cells.len());
    let mut out = Vec::new();
    for (idx, pc) in t.cells.iter().enumerate().take(end).skip(first) {
        if v.pgcs.get(pc.pgc).and_then(|p| p.cells.get(pc.cell_idx)).is_none() {
            continue;
        }
        if !t.plays_cell(v, idx, entry.settings.angle) {
            continue; // Nur der gewählte Kamerawinkel kommt mit
        }
        out.push((pc.pgc, pc.cell_idx, (Space::title(t.vts), pc.vob_id, pc.cell_id)));
    }
    out
}

/// Warum sich Einträge nicht zu einem zusammenführen lassen.
#[derive(Clone, Debug, PartialEq)]
pub enum MergeProblem {
    TooFew,
    /// Aus verschiedenen Titeln der DVD
    DifferentTitles,
    /// Zwischen zwei Einträgen fehlt ein Stück (Stelle im Titel, ms)
    Gap(u64),
    /// Zwei Einträge überschneiden sich (Stelle im Titel, ms)
    Overlap(u64),
}

/// So weit (1 s) dürfen Schnittkanten auseinander liegen und gelten trotzdem als lückenlos
/// (Schnitte am Schlüsselbild).
const MERGE_TOLERANCE_MS: u64 = 1_000;

/// Führt Einträge desselben Titels, die lückenlos aneinander anschließen (etwa nach
/// „An Kapiteln teilen“), wieder zu einem Eintrag zusammen. Reihenfolge in der Liste egal;
/// es zählt die Lage im Titel. Einstellungen und Einblende vom ersten, Ausblende vom
/// letzten Teil. Die Nahtstellen werden Kapitelmarken, außer sie fallen ohnehin auf
/// Kapitel der DVD und kein Teil hatte eigene Marken.
pub fn merge_entries(disc: &Disc, parts: &[ReauthorEntry]) -> Result<ReauthorEntry, MergeProblem> {
    if parts.len() < 2 {
        return Err(MergeProblem::TooFew);
    }
    let title = parts[0].title;
    if parts.iter().any(|p| p.title != title) {
        return Err(MergeProblem::DifferentTitles);
    }
    let Some(t) = disc.titles.get(title) else { return Err(MergeProblem::DifferentTitles) };
    let chapter_start = |c: usize| t.chapters.get(c).map(|c| c.start_ms).unwrap_or(0);
    // Lage jedes Teils im ganzen Titel (ms)
    let mut spans: Vec<(u64, u64, &ReauthorEntry)> = parts
        .iter()
        .map(|p| {
            let total = entry_duration_ms(disc, p);
            let (a, b) = p.cut.effective(total);
            let base = chapter_start(p.first_chapter);
            (base + a, base + b.min(total), p)
        })
        .collect();
    spans.sort_by_key(|s| s.0);
    for w in spans.windows(2) {
        let (end, next) = (w[0].1, w[1].0);
        if next > end + MERGE_TOLERANCE_MS {
            return Err(MergeProblem::Gap(end));
        }
        if end > next + MERGE_TOLERANCE_MS {
            return Err(MergeProblem::Overlap(next));
        }
    }
    let (first, last) = (spans[0].2, spans[spans.len() - 1].2);
    let first_chapter = parts.iter().map(|p| p.first_chapter).min().unwrap_or(0);
    let last_chapter = parts.iter().map(|p| p.last_chapter).max().unwrap_or(0);
    let base = chapter_start(first_chapter);
    let mut m = ReauthorEntry::new(title, first_chapter, last_chapter, first.settings.clone());
    let exact = parts.iter().any(|p| p.cut.exact);
    m.cut = Cut { start_ms: Some(spans[0].0 - base), end_ms: Some(spans[spans.len() - 1].1 - base), exact, remove: false };
    m.fade = first.fade;
    m.fade.fade_out = last.fade.fade_out;
    // „Name – Teil 2“ wird wieder „Name“
    m.name = first.name.as_ref().map(|n| {
        n.rsplit_once(" – ")
            .filter(|(_, tail)| {
                let num = tail.strip_prefix("Teil ").or_else(|| tail.strip_prefix("part "));
                num.is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
            })
            .map(|(head, _)| head.to_string())
            .unwrap_or_else(|| n.clone())
    });
    // Kapitelmarken: Nahtstellen und die Marken der Teile, auf der neuen Zeitachse
    let seams: Vec<u64> = spans.iter().skip(1).map(|s| s.0 - base).collect();
    let dvd = m.original_marks(disc);
    let near = |x: u64, list: &[u64]| list.iter().any(|d| d.abs_diff(x) <= MERGE_TOLERANCE_MS);
    let all_dvd = parts.iter().all(|p| p.chapter_marks.is_none());
    if !(all_dvd && seams.iter().all(|s| near(*s, &dvd))) {
        let mut marks = seams;
        for (a, b, p) in &spans {
            let own = p.chapter_marks.clone().unwrap_or_else(|| p.original_marks(disc));
            let pbase = chapter_start(p.first_chapter);
            marks.extend(own.into_iter().map(|x| pbase + x).filter(|x| x > a && x < b).map(|x| x - base));
        }
        ReauthorEntry::normalize_marks(&mut marks);
        m.chapter_marks = Some(marks);
    }
    Ok(m)
}

/// Dauer eines Eintrags vor dem Schnitt (ohne zusätzliche Kamerawinkel).
pub fn entry_duration_ms(disc: &Disc, entry: &ReauthorEntry) -> u64 {
    let Some(t) = disc.titles.get(entry.title) else { return 0 };
    let mut ms = 0;
    for (pgc, cell, _) in reauthor_play_cells(disc, entry) {
        if let Some(c) = t.cells.iter().find(|c| c.pgc == pgc && c.cell_idx == cell) {
            ms += c.ms;
        }
    }
    ms
}

/// Anteil, der nach dem Schnitt übrig bleibt.
pub fn entry_kept_fraction(disc: &Disc, entry: &ReauthorEntry) -> f64 {
    let total = entry_duration_ms(disc, entry);
    if !entry.cut.is_trim(total) {
        return 1.0;
    }
    if total == 0 {
        return 1.0;
    }
    entry.cut.kept_ms(total) as f64 / total as f64
}

/// Gängige Rohlingsgrößen.
pub fn dvd5_sectors() -> u64 {
    2_295_104
}

pub fn dvd9_sectors() -> u64 {
    4_171_712
}

pub fn fmt_size(sectors: f64) -> String {
    let bytes = sectors * SECTOR as f64;
    let mb = bytes / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        crate::i18n::decimal(format!("{:.2} GB", mb / 1024.0))
    } else if mb >= 10.0 {
        format!("{mb:.0} MB")
    } else {
        crate::i18n::decimal(format!("{mb:.1} MB"))
    }
}

#[cfg(test)]
mod fade_tests {
    use super::*;

    #[test]
    fn separate_fade_durations() {
        let f = Fades { fade_in: FadeKind::Black, fade_out: FadeKind::White, ms: 1_000, ms_out: 3_000, audio: false, ..Default::default() };
        assert_eq!(f.lens(0.0, 20_000.0), (1_000.0, 3_000.0));
        assert_eq!(f.at(5_000.0, 0.0, 20_000.0), None);
        let (a, k) = f.at(17_500.0, 0.0, 20_000.0).unwrap();
        assert_eq!(k, FadeKind::White);
        assert!((a - 2_500.0 / 3_000.0).abs() < 1e-4);
        // Kurzer Bereich: jede Blende höchstens halb so lang
        assert_eq!(f.lens(0.0, 4_000.0), (1_000.0, 2_000.0));
    }

    #[test]
    fn whole_title_view_outside_cut_is_untouched() {
        let f = Fades { fade_in: FadeKind::Black, fade_out: FadeKind::Black, ms: 2_000, ms_out: 0, audio: true, ..Default::default() };
        // Vor und hinter dem Schnitt: im Export ganz schwarz, in der Gesamtansicht unverändert
        assert_eq!(f.at(500.0, 1_000.0, 9_000.0).map(|x| x.0), Some(0.0));
        assert_eq!(f.at_inside(500.0, 1_000.0, 9_000.0), None);
        assert_eq!(f.at_inside(9_500.0, 1_000.0, 9_000.0), None);
        // Im Schnitt wie gehabt
        assert_eq!(f.at_inside(2_000.0, 1_000.0, 9_000.0), f.at(2_000.0, 1_000.0, 9_000.0));
    }

    #[test]
    fn replace_close_marker() {
        // Neue Marke 0,4 s neben der vorhandenen bei 20 s: diese wird ersetzt
        let mut m = vec![10_000, 20_000, 30_000];
        ReauthorEntry::replace_mark(&mut m, 20_000, None, 20_400);
        assert_eq!(m, vec![10_000, 20_400, 30_000]);
        // Marke von 30 s auf 20,5 s verschoben: alte Stelle und vorhandene entfallen
        let mut m = vec![10_000, 20_000, 30_000];
        ReauthorEntry::replace_mark(&mut m, 20_000, Some(30_000), 20_500);
        assert_eq!(m, vec![10_000, 20_500]);
    }

    #[test]
    fn old_projects_keep_one_duration() {
        let f: Fades = serde_json::from_str(r#"{"fade_in":"Black","fade_out":"Black","ms":2000,"audio":true}"#).unwrap();
        assert_eq!((f.in_ms(), f.out_ms()), (2_000.0, 2_000.0));
        assert!(!serde_json::to_string(&f).unwrap().contains("ms_out"));
    }
}
