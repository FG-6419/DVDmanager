//! Die Anwendung: Zustand, Hintergrundarbeiten und der Bildaufbau je Frame.

mod check;
mod cover;
mod dialogs;
mod history;
mod preview;
mod queue;
mod recover;
mod scenes;
mod style;
mod thumbs;
mod views;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Instant;

use eframe::egui::{self, Color32, Margin};

use discslim::dvd::model::{Category, Disc};
use discslim::dvd::source::Source;
use discslim::engine::backup::{BackupMsg, BackupSummary};
use discslim::engine::batch::Queue;
use discslim::engine::plan::{dvd5_sectors, dvd9_sectors, ItemId, Mode, Plan, NO_TARGET};
use discslim::engine::project::{self, Project};

use preview::PreviewState;
use style::Pal;

/// Was in der Liste gewählt ist.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Selection {
    None,
    Item(ItemId),
    Entry(usize),
    /// Ein Titel der DVD in der Quellliste beim Neu-Zusammenstellen (nur ansehen)
    Source(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TargetKind {
    Dvd5,
    Dvd9,
    Custom,
    /// Ohne Größengrenze
    Unlimited,
}

enum LoadMsg {
    Progress(f32, String),
    Done(Box<Disc>),
    Failed(String),
}

struct Loader {
    rx: Receiver<LoadMsg>,
    progress: f32,
    text: String,
    cancel: Arc<AtomicBool>,
    is_sample: bool,
    /// Mitlaufendes Vorschaubild
    live: thumbs::LiveView,
}


#[derive(Clone, Copy, PartialEq)]
pub enum OutputKind {
    Folder,
    Iso,
    Burn,
    Vob,
    /// Schlichter MPEG-2-Strom mit einer Tonspur
    Mpeg,
    /// Matroska mit Kapiteln (Bild und eine Tonspur)
    Mkv,
}

/// Kapitelmarke, die zu nah an einer vorhandenen landen würde.
#[derive(Clone, Copy, Debug)]
pub struct MarkConflict {
    /// Eintrag in der Liste „Neue DVD“
    pub entry: usize,
    /// Gewünschte Stelle der neuen bzw. verschobenen Marke
    pub new_at: u64,
    /// Vorhandene Marke in weniger als einer Sekunde Abstand
    pub existing: u64,
    /// Beim Verschieben: bisherige Stelle der verschobenen Marke
    pub moved_from: Option<u64>,
}

pub struct BackupDialog {
    pub kind: OutputKind,
    pub folder: String,
    pub iso: String,
    pub vob: String,
    pub mpg: String,
    pub mkv: String,
    /// Tonspur für die MPEG-2-Datei (physische Nummer)
    pub mpeg_audio: Option<u8>,
    /// VOB-Dateien nicht in Teile von knapp 1 GB zerlegen.
    pub no_split: bool,
    /// Welche Titel in die einzelne VOB-Datei kommen.
    pub vob_sel: Vec<bool>,
    /// Automatik soll auch für die VOB-Datei die Zielgröße einhalten.
    pub vob_keep_target: bool,
    pub deep: bool,
    /// Vorhandene Dateien, die überschrieben würden (Rückfrage läuft)
    pub overwrite: Option<Vec<String>>,
    /// ISO: danach den Windows-Brenner öffnen
    pub burn: bool,
    /// VOB/MPEG/MKV: jeden gewählten Titel als eigene Datei
    pub separate: bool,
    /// Zielordner für die Einzeldateien
    pub separate_dir: String,
    /// Namen der Titel (zugleich Dateinamen beim Export als Einzeldateien)
    pub names: Vec<String>,
    /// Einzeldateien: Zusatz an jeden Dateinamen hängen (z. B. „_Neu“)
    pub suffix_on: bool,
    pub suffix: String,
    /// Einzeldateien: Namensvorlage mit {Name}, {Nr}, {DVD} und erste Nummer
    pub template: String,
    pub start_nr: u32,
    /// Name der DVD bzw. Datei (für {DVD})
    pub label: String,
    /// Schreibweise der Dateiendungen (aus den Einstellungen)
    pub ext: ExtStyle,
}

/// Schreibweise der Dateiendungen beim Export.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct ExtStyle {
    /// Groß schreiben: VOB, MPEG, MKV
    pub upper: [bool; 3],
    /// MPEG-2 als .mpeg statt .mpg
    pub mpeg_long: bool,
}

pub struct Job {
    pub rx: Receiver<BackupMsg>,
    pub cancel: Arc<AtomicBool>,
    pub started: Instant,
    pub stage: String,
    pub current: String,
    pub fraction: f32,
    pub sectors_out: u64,
    pub ratio: f64,
    /// Mitlaufendes Vorschaubild
    pub live: thumbs::LiveView,
    /// Restzeit aus dem Fortschritt der letzten Zeit
    pub eta: Eta,
}

/// Schätzt die Restzeit aus dem Tempo der letzten Minute statt aus dem Durchschnitt seit
/// Beginn. Vorbereitung und langsame Anläufe des Laufwerks verfälschen sie so nicht lange.
#[derive(Default)]
pub struct Eta {
    samples: std::collections::VecDeque<(f64, f32)>,
}

impl Eta {
    const WINDOW: f64 = 60.0;
    const MIN_SPAN: f64 = 4.0;

    /// Neuer Stand `f` (0..1) zur Zeit `t` (Sekunden seit Beginn).
    pub fn push(&mut self, t: f64, f: f32) {
        if self.samples.back().is_some_and(|&(_, last)| f < last) {
            self.samples.clear(); // Stand zurückgesetzt
        }
        self.samples.push_back((t, f));
        while self.samples.len() > 2 && self.samples.front().is_some_and(|&(t0, _)| t - t0 > Self::WINDOW) {
            self.samples.pop_front();
        }
    }

    /// Restzeit in Sekunden, sobald genug Verlauf da ist.
    pub fn remaining(&self) -> Option<f64> {
        let (&(t0, f0), &(t1, f1)) = (self.samples.front()?, self.samples.back()?);
        let (dt, df) = (t1 - t0, f64::from(f1 - f0));
        if dt < Self::MIN_SPAN || df <= 0.0 {
            return None;
        }
        Some(f64::from(1.0 - f1).max(0.0) * dt / df)
    }
}

#[cfg(test)]
mod eta_tests {
    use super::Eta;

    #[test]
    fn uses_recent_speed() {
        let mut e = Eta::default();
        // langsamer Anlauf, dann gleichmäßig 1 % je Sekunde
        e.push(0.0, 0.0);
        e.push(30.0, 0.01);
        assert!(e.remaining().is_some());
        for s in 31..=120 {
            e.push(f64::from(s), 0.01 + (s - 30) as f32 * 0.01);
        }
        let r = e.remaining().unwrap();
        // 9 % fehlen bei 1 %/s
        assert!((r - 9.0).abs() < 0.5, "{r}");
    }

    #[test]
    fn waits_for_history() {
        let mut e = Eta::default();
        assert!(e.remaining().is_none());
        e.push(0.0, 0.0);
        e.push(1.0, 0.05);
        assert!(e.remaining().is_none());
        e.push(5.0, 0.05);
        assert!(e.remaining().is_some());
    }
}

pub enum JobResult {
    Ok(BackupSummary),
    Failed(String),
    Cancelled,
}

#[derive(Clone)]
pub struct Prefs {
    pub dark: bool,
    pub lang: String,
    pub only_lang: bool,
    pub deep_default: bool,
    pub target_kind: TargetKind,
    pub custom_mb: u32,
    /// Zuletzt gewähltes Backup-Ziel und seine Optionen
    pub backup_kind: OutputKind,
    pub folder_dir: String,
    pub file_dir: String,
    pub no_split: bool,
    pub remove_puo: bool,
    pub region_free: bool,
    pub vob_keep_target: bool,
    /// Export als Einzeldateien: Zusatz an die Dateinamen hängen, und welcher
    pub file_suffix_on: bool,
    pub file_suffix: String,
    /// Export als Einzeldateien: Namensvorlage
    pub file_template: String,
    /// Vorschau mit Kompression, Schnittansicht, bildgenau als Vorgabe für neue Schnitte
    pub compressed: bool,
    pub cut_view: bool,
    pub cut_exact: bool,
    /// Sprungweite der Sekunden-Knöpfe beim Schneiden
    pub jump_secs: u32,
    /// Abstand für "Kapitel gleichmäßig verteilen" (Minuten)
    pub chapter_every_min: u32,
    /// Warteschlange: Ausgabe (ISO oder Ordner) und Zielordner für neu hinzugefügte DVDs
    pub batch_kind: OutputKind,
    pub batch_dir: String,
    /// Hauptverzeichnisse aus den Einstellungen: dort öffnen die Dialoge nach dem Start.
    pub load_dir: String,
    pub save_dir: String,
    /// Ordner für Projektdateien (Öffnen und Speichern)
    pub project_dir: String,
    /// Ton an Schnittstellen kurz blenden, Ausgabe prüfen, Übersichtsbild und sein Bildabstand
    pub declick: bool,
    pub verify: bool,
    pub sheet: bool,
    pub sheet_secs: u32,
    /// Titel in der Liste links beim Anklicken gleich abspielen
    pub autoplay: bool,
    /// Vorschaubilder der Einträge dauerhaft als Schleife abspielen (nicht von einer DVD im Laufwerk)
    pub thumb_anim: bool,
    /// Länge der Schleife in Sekunden (auch beim Überfahren mit der Maus)
    pub thumb_loop_secs: u32,
    /// Mindestabstand zwischen Kapitelmarken in Millisekunden
    pub chapter_gap_ms: u64,
    /// Dateiendung beim Export groß schreiben: VOB, MPEG (.mpg), MKV
    pub ext: ExtStyle,
    /// Mitlaufendes Vorschaubild beim Einlesen und beim Export (über den Knopf dort)
    pub live_preview: bool,
    /// Zoombare Zeitleiste mit Standbildern unter der Vorschau ausgeklappt
    pub timeline_open: bool,
    /// Tonspur (Lautstärkeverlauf) in der Zeitleiste zeigen
    pub timeline_wave: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            dark: true,
            lang: "de".into(),
            only_lang: false,
            deep_default: false,
            target_kind: TargetKind::Dvd5,
            custom_mb: 700,
            backup_kind: OutputKind::Iso,
            folder_dir: String::new(),
            file_dir: String::new(),
            no_split: false,
            remove_puo: false,
            region_free: false,
            vob_keep_target: true,
            file_suffix_on: false,
            file_suffix: "_Neu".into(),
            file_template: "{Name}".into(),
            compressed: false,
            cut_view: false,
            cut_exact: false,
            jump_secs: 10,
            chapter_every_min: 5,
            batch_kind: OutputKind::Iso,
            batch_dir: String::new(),
            load_dir: String::new(),
            save_dir: String::new(),
            project_dir: String::new(),
            declick: true,
            verify: true,
            sheet: false,
            sheet_secs: 60,
            autoplay: false,
            thumb_anim: false,
            thumb_loop_secs: 5,
            chapter_gap_ms: discslim::engine::plan::CHAPTER_GAP_DEFAULT_MS,
            ext: ExtStyle::default(),
            live_preview: false,
            timeline_open: true,
            timeline_wave: true,
        }
    }
}

pub struct App {
    pal: Pal,
    prefs: Prefs,
    frames: u64,
    screenshot: Option<PathBuf>,
    shot_taken: Arc<AtomicBool>,
    shot_requested: bool,

    disc: Option<Arc<Disc>>,
    plan: Plan,
    sel: Selection,
    loader: Option<Loader>,
    error: Option<String>,
    preview: PreviewState,

    backup_dlg: Option<BackupDialog>,
    job: Option<Job>,
    result: Option<JobResult>,
    settings_open: bool,
    about_open: bool,

    drives: Vec<(String, PathBuf, bool)>,
    drives_at: Option<Instant>,
    keep_plan_on_load: bool,
    /// Mehrfachauswahl in der Liste „Neue DVD“ (Strg/Umschalt+Klick); leer = nur `sel`
    marked: std::collections::BTreeSet<usize>,
    /// Ausgangspunkt für Umschalt+Klick: der zuletzt ohne Umschalt geklickte Eintrag
    mark_anchor: Option<usize>,
    /// Verlauf für Rückgängig und Wiederholen
    history: history::History,
    /// Automatische Sicherung nicht gespeicherter Arbeit
    recovery: recover::Recovery,
    /// Zuletzt geöffnete Projekte
    recent: recover::Recent,
    /// Eintrag der Liste „Neue DVD“, der gerade umbenannt wird: Index, Text, Fokus schon gesetzt
    rename: Option<(usize, String, bool)>,
    /// Vorschaubilder der Einträge und die Schleife unter der Maus
    thumbs: Option<thumbs::Thumbs>,
    hover_loop: Option<thumbs::HoverLoop>,
    /// Dauerhaft laufende Schleifen der Vorschaubilder (Einstellung), je Eintrag und Seite
    anim_loops: std::collections::HashMap<(usize, u8), thumbs::HoverLoop>,
    /// Liegt die Quelle auf einem optischen Laufwerk? (Pfad, Ergebnis) – zwischengespeichert
    optical: Option<(PathBuf, bool)>,
    target_before_sample: Option<(TargetKind, u32)>,

    /// Projekt, dessen DVD gerade geladen wird; danach gilt sein Plan.
    pending_project: Option<Project>,
    /// Datei, in der das aktuelle Projekt zuletzt gespeichert oder aus der es geladen wurde
    project_path: Option<PathBuf>,
    /// Sperre der aktuellen Projektdatei gegen Löschen und Verschieben (Pfad, Griff)
    project_lock: Option<(PathBuf, Option<std::fs::File>)>,
    /// Kurze Meldung in der Kopfzeile (Text, seit)
    notice: Option<(String, Instant)>,
    /// Zuletzt gesetzte oder verschobene Kapitelmarke (Eintrag, Zeit), in der Liste
    /// hervorgehoben; `bool`: noch in den sichtbaren Bereich rollen
    last_mark: Option<(usize, u64, bool)>,
    /// Neue oder verschobene Kapitelmarke zu nah an einer vorhandenen: Rückfrage offen
    mark_conflict: Option<MarkConflict>,
    /// Stapelverarbeitung
    queue: Queue,
    queue_open: bool,
    /// Szenenerkennung für einen Eintrag
    scene_dlg: Option<scenes::SceneDialog>,
    /// „Datei prüfen“: laufende Prüfung bzw. ihr Bericht
    file_check: Option<check::FileCheck>,
    cover: Option<cover::CoverDialog>,
    /// Zuletzt gewählte Orte in dieser Sitzung (zum Laden bzw. Speichern)
    last_load_dir: Option<PathBuf>,
    last_save_dir: Option<PathBuf>,
    /// In dieser Sitzung zuletzt gewählter Projektordner
    last_project_dir: Option<PathBuf>,
    /// Nur im Entwicklungs-Build: springt für Prüfbilder in einen bestimmten Zustand.
    #[cfg(debug_assertions)]
    dev_state: Option<String>,
}

fn target_sectors(p: &Prefs) -> u64 {
    match p.target_kind {
        TargetKind::Dvd5 => dvd5_sectors(),
        TargetKind::Dvd9 => dvd9_sectors(),
        TargetKind::Custom => u64::from(p.custom_mb) * 1024 * 1024 / 2048,
        TargetKind::Unlimited => discslim::engine::plan::NO_TARGET,
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>, mut open: Vec<PathBuf>) -> Self {
        let mut prefs = Prefs::default();
        if let Some(st) = cc.storage {
            if let Some(v) = st.get_string("dark") {
                prefs.dark = v == "1";
            }
            if let Some(v) = st.get_string("lang") {
                prefs.lang = v;
            }
            if let Some(v) = st.get_string("only_lang") {
                prefs.only_lang = v == "1";
            }
            if let Some(v) = st.get_string("deep") {
                prefs.deep_default = v == "1";
            }
            if let Some(v) = st.get_string("autoplay") {
                prefs.autoplay = v == "1";
            }
            for (i, key) in ["ext_upper_vob", "ext_upper_mpg", "ext_upper_mkv"].iter().enumerate() {
                if let Some(v) = st.get_string(key) {
                    prefs.ext.upper[i] = v == "1";
                }
            }
            if let Some(v) = st.get_string("ext_mpeg_long") {
                prefs.ext.mpeg_long = v == "1";
            }
            if let Some(v) = st.get_string("thumb_anim") {
                prefs.thumb_anim = v == "1";
            }
            if let Some(v) = st.get_string("live_preview") {
                prefs.live_preview = v == "1";
            }
            if let Some(v) = st.get_string("timeline_open") {
                prefs.timeline_open = v == "1";
            }
            if let Some(v) = st.get_string("timeline_wave") {
                prefs.timeline_wave = v == "1";
            }
            if let Some(v) = st.get_string("thumb_loop_secs").and_then(|v| v.parse::<u32>().ok()) {
                prefs.thumb_loop_secs = v.clamp(1, 60);
            }
            if let Some(v) = st.get_string("chapter_gap_ms").and_then(|v| v.parse::<u64>().ok()) {
                prefs.chapter_gap_ms = v.clamp(discslim::engine::plan::CHAPTER_GAP_MIN_MS, discslim::engine::plan::CHAPTER_GAP_MAX_MS);
            }
            if let Some(v) = st.get_string("custom_mb").and_then(|v| v.parse().ok()) {
                prefs.custom_mb = v;
            }
            let flag = |k: &str| st.get_string(k).map(|v| v == "1");
            if let Some(v) = st.get_string("backup_kind") {
                prefs.backup_kind = match v.as_str() {
                    "folder" => OutputKind::Folder,
                    "vob" => OutputKind::Vob,
                    "mpeg" => OutputKind::Mpeg,
                    "mkv" => OutputKind::Mkv,
                    "burn" => OutputKind::Burn,
                    _ => OutputKind::Iso,
                };
            }
            if let Some(v) = st.get_string("jump_secs").and_then(|v| v.parse().ok()) {
                prefs.jump_secs = v;
            }
            if let Some(v) = st.get_string("chapter_every_min").and_then(|v| v.parse().ok()) {
                prefs.chapter_every_min = v;
            }
            if let Some(v) = st.get_string("batch_kind") {
                prefs.batch_kind = if v == "folder" { OutputKind::Folder } else { OutputKind::Iso };
            }
            if let Some(v) = st.get_string("load_dir") {
                prefs.load_dir = v;
            }
            if let Some(v) = st.get_string("project_dir") {
                prefs.project_dir = v;
            }
            if let Some(v) = st.get_string("save_dir") {
                prefs.save_dir = v;
            }
            if let Some(v) = st.get_string("folder_dir") {
                prefs.folder_dir = v;
            }
            if let Some(v) = st.get_string("file_dir") {
                prefs.file_dir = v;
            }
            if let Some(v) = st.get_string("file_suffix") {
                prefs.file_suffix = v;
            }
            if let Some(v) = st.get_string("file_template") {
                prefs.file_template = v;
            }
            for (key, slot) in [
                ("no_split", &mut prefs.no_split),
                ("remove_puo", &mut prefs.remove_puo),
                ("region_free", &mut prefs.region_free),
                ("vob_keep_target", &mut prefs.vob_keep_target),
                ("file_suffix_on", &mut prefs.file_suffix_on),
                ("compressed", &mut prefs.compressed),
                ("cut_view", &mut prefs.cut_view),
                ("cut_exact", &mut prefs.cut_exact),
                ("declick", &mut prefs.declick),
                ("verify", &mut prefs.verify),
                ("sheet", &mut prefs.sheet),
            ] {
                if let Some(v) = flag(key) {
                    *slot = v;
                }
            }
            if let Some(v) = st.get_string("sheet_secs").and_then(|v| v.parse().ok()) {
                prefs.sheet_secs = v;
            }
            if let Some(v) = st.get_string("target") {
                prefs.target_kind = match v.as_str() {
                    "9" => TargetKind::Dvd9,
                    "c" => TargetKind::Custom,
                    "u" => TargetKind::Unlimited,
                    _ => TargetKind::Dvd5,
                };
            }
        }
        // Sprache der Oberfläche: gespeichert, sonst wie Windows
        let ui_lang = cc
            .storage
            .and_then(|st| st.get_string("ui_lang"))
            .and_then(|v| discslim::i18n::Lang::from_code(&v))
            .unwrap_or_else(discslim::i18n::system_lang);
        discslim::i18n::set_lang(ui_lang);
        // Für die Prüfbilder immer das Standard-Design, Sprache nach DISCSLIM_LANG (sonst Deutsch)
        if screenshot.is_some() {
            prefs = Prefs::default();
            let lang = std::env::var("DISCSLIM_LANG").ok().and_then(|v| discslim::i18n::Lang::from_code(&v));
            discslim::i18n::set_lang(lang.unwrap_or(discslim::i18n::Lang::De));
        }
        discslim::engine::plan::set_min_chapter_gap_ms(prefs.chapter_gap_ms);
        style::install_fonts(&cc.egui_ctx);
        let pal = if prefs.dark { style::DARK } else { style::LIGHT };
        style::apply(&cc.egui_ctx, &pal);
        let target = target_sectors(&prefs);
        // Sicherungen neben den Einstellungen; für Prüfbilder nur im eigens genannten Ordner
        let recovery_dir = if screenshot.is_some() {
            std::env::var_os("DISCSLIM_RECOVERY").map(PathBuf::from)
        } else {
            eframe::storage_dir("DiscSlim").map(|d| d.join("sicherung"))
        };
        let recent = match cc.storage.filter(|_| screenshot.is_none()).and_then(|st| st.get_string("recent_projects")) {
            Some(t) => recover::Recent::from_text(&t),
            None => recover::Recent::from_text(&std::env::var("DISCSLIM_RECENT").unwrap_or_default().replace('|', "\n")),
        };
        let mut app = Self {
            pal,
            prefs,
            frames: 0,
            screenshot,
            shot_taken: Arc::new(AtomicBool::new(false)),
            shot_requested: false,
            disc: None,
            plan: Plan::new(target),
            sel: Selection::None,
            loader: None,
            error: None,
            preview: PreviewState::default(),
            backup_dlg: None,
            job: None,
            result: None,
            settings_open: false,
            about_open: false,
            anim_loops: Default::default(),
            optical: None,
            drives: Vec::new(),
            drives_at: None,
            keep_plan_on_load: false,
            marked: Default::default(),
            mark_anchor: None,
            history: Default::default(),
            recovery: recover::Recovery::new(recovery_dir),
            recent,
            rename: None,
            thumbs: Some(thumbs::Thumbs::new(cc.egui_ctx.clone())),
            hover_loop: None,
            target_before_sample: None,
            pending_project: None,
            project_path: None,
            project_lock: None,
            notice: None,
            last_mark: None,
            mark_conflict: None,
            queue: Queue::default(),
            queue_open: false,
            scene_dlg: None,
            file_check: None,
            cover: None,
            last_load_dir: None,
            last_save_dir: None,
            last_project_dir: None,
            #[cfg(debug_assertions)]
            dev_state: std::env::var("DISCSLIM_DEV_STATE").ok(),
        };
        app.preview.audio = Some(discslim::engine::audio::AudioBus::start());
        app.preview.compressed = app.prefs.compressed;
        app.preview.cut_view = app.prefs.cut_view;
        // Mehrere Videodateien (z. B. „Öffnen mit“): zusammen öffnen, je Datei ein Titel
        if open.len() > 1 && open.iter().all(|p| discslim::engine::import::is_media_path(p)) {
            open.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
            app.open_media_files(&cc.egui_ctx, open);
        } else if let Some(p) = open.into_iter().next() {
            app.open_path(&cc.egui_ctx, p);
        }
        app
    }

    fn set_dark(&mut self, ctx: &egui::Context, dark: bool) {
        self.prefs.dark = dark;
        self.pal = if dark { style::DARK } else { style::LIGHT };
        style::apply(ctx, &self.pal);
    }

    /// Öffnet Ordner, Laufwerk oder ISO im Hintergrund und analysiert den Inhalt.
    /// Eine Projektdatei öffnet ihre DVD und stellt danach alles wieder her.
    fn open_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        if Project::is_project_path(&path) {
            self.open_project(ctx, &path);
            return;
        }
        self.pending_project = None;
        self.project_path = None;
        self.start_loader(ctx, false, move |tx, cancel| {
            let source = open_any(&path, tx, cancel)?;
            load_and_analyse(source, tx, cancel)
        });
    }

    /// Dateidialog für VOB- oder MPEG-Dateien. Mehrere gewählte Dateien werden zusammen
    /// geöffnet: jede als eigener Titel mit ihrem Dateinamen.
    pub(super) fn pick_media(&mut self, ctx: &egui::Context) {
        if let Some(mut files) = self
            .load_dialog(tr!("VOB-, MPEG- oder MKV-Dateien wählen", "Choose VOB, MPEG or MKV files"))
            .add_filter(tr!("Videodatei (MPEG-2)", "Video file (MPEG-2)"), &["vob", "mpg", "mpeg", "m2p", "mkv"])
            .add_filter(tr!("Alle Dateien", "All files"), &["*"])
            .pick_files()
        {
            if files.is_empty() {
                return;
            }
            // Reihenfolge der Titel: nach Dateinamen, wie im Explorer
            files.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
            self.note_load(&files[0]);
            if files.len() == 1 {
                self.open_path(ctx, files.remove(0));
            } else {
                self.open_media_files(ctx, files);
            }
        }
    }

    /// Öffnet mehrere VOB-/MPEG-Dateien zusammen als eine DVD (je Datei ein Titel).
    pub(super) fn open_media_files(&mut self, ctx: &egui::Context, files: Vec<PathBuf>) {
        self.pending_project = None;
        self.project_path = None;
        self.start_loader(ctx, false, move |tx, cancel| {
            let source = open_any_list(&files, tx, cancel)?;
            load_and_analyse(source, tx, cancel)
        });
    }

    /// Ist die geladene Quelle eine einzelne Videodatei (statt einer DVD)?
    pub(super) fn is_single_file(&self) -> bool {
        self.disc.as_ref().is_some_and(|d| discslim::engine::import::is_media_path(&d.source.origin))
    }

    /// Lädt eine Projektdatei und liest die zugehörige DVD neu ein.
    fn open_project(&mut self, ctx: &egui::Context, path: &Path) {
        let proj = match Project::load(path) {
            Ok(p) => p,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        self.load_project(ctx, proj, Some(path.to_path_buf()));
    }

    /// Liest die DVD zu einem Projekt ein; danach gilt sein Plan. `path`: wohin „Speichern“
    /// schreibt. Liefert false, wenn die DVD fehlt.
    fn load_project(&mut self, ctx: &egui::Context, proj: Project, path: Option<PathBuf>) -> bool {
        let sources = proj.sources();
        if let Some(missing) = sources.iter().find(|s| !s.exists()) {
            self.error = Some(trf!(
                "Die DVD zum Projekt „{}“ ist nicht mehr da:\n{}\n\nLege die DVD ein oder stelle den Ordner bzw. die ISO-Datei wieder an diesen Ort.", "The DVD for project \"{}\" is no longer available:\n{}\n\nInsert the DVD or put the folder or ISO file back in this location.",
                proj.label,
                missing.display()
            ));
            return false;
        }
        self.start_loader(ctx, false, move |tx, cancel| {
            let source = open_any_list(&sources, tx, cancel)?;
            load_and_analyse(source, tx, cancel)
        });
        self.pending_project = Some(proj);
        self.project_path = path;
        true
    }

    /// Startort der Dialoge zum Laden: zuletzt gewählt, sonst das Hauptverzeichnis.
    pub(super) fn load_start_dir(&self) -> Option<PathBuf> {
        self.last_load_dir
            .clone()
            .or_else(|| Some(PathBuf::from(self.prefs.load_dir.trim())).filter(|p| !p.as_os_str().is_empty()))
            .filter(|p| p.is_dir())
    }

    /// Startort der Dialoge zum Speichern: zuletzt gewählt, sonst das Hauptverzeichnis,
    /// sonst der beim letzten Backup benutzte Ort, sonst „Videos“.
    pub(super) fn save_start_dir(&self) -> PathBuf {
        let set = |s: &str| Some(PathBuf::from(s.trim())).filter(|p| !p.as_os_str().is_empty() && p.is_dir());
        self.last_save_dir
            .clone()
            .filter(|p| p.is_dir())
            .or_else(|| set(&self.prefs.save_dir))
            .or_else(|| set(&self.prefs.file_dir))
            .or_else(|| set(&self.prefs.folder_dir))
            .unwrap_or_else(|| dialogs::dirs_home().join("Videos"))
    }

    /// Merkt sich den Ort einer geladenen DVD, ISO oder Projektdatei. Bei einem
    /// VIDEO_TS-Ordner ist das der Ordner, in dem die DVD-Ordner liegen.
    pub(super) fn note_load(&mut self, picked: &Path) {
        let mut dir = picked.parent();
        if picked.file_name().is_some_and(|n| n.eq_ignore_ascii_case("VIDEO_TS")) {
            dir = dir.and_then(Path::parent);
        }
        if let Some(d) = dir.filter(|d| !d.as_os_str().is_empty()) {
            self.last_load_dir = Some(d.to_path_buf());
        }
    }

    /// Merkt sich den Ordner, in dem gespeichert wurde.
    pub(super) fn note_save_dir(&mut self, dir: &Path) {
        if !dir.as_os_str().is_empty() {
            self.last_save_dir = Some(dir.to_path_buf());
        }
    }

    /// Dateidialog zum Laden, im zuletzt benutzten Ordner.
    pub(super) fn load_dialog(&self, title: &str) -> rfd::FileDialog {
        let d = rfd::FileDialog::new().set_title(title);
        match self.load_start_dir() {
            Some(dir) => d.set_directory(dir),
            None => d,
        }
    }

    /// Dateidialog zum Speichern, im zuletzt benutzten Ordner.
    pub(super) fn save_dialog(&self, title: &str) -> rfd::FileDialog {
        rfd::FileDialog::new().set_title(title).set_directory(self.save_start_dir())
    }

    /// Startort für Projektdialoge: in dieser Sitzung zuletzt gewählt, sonst der
    /// Projektordner aus den Einstellungen.
    fn project_start_dir(&self) -> Option<PathBuf> {
        self.last_project_dir
            .clone()
            .or_else(|| Some(PathBuf::from(self.prefs.project_dir.trim())).filter(|p| !p.as_os_str().is_empty()))
            .filter(|p| p.is_dir())
    }

    fn note_project_dir(&mut self, file: &Path) {
        if let Some(d) = file.parent().filter(|d| !d.as_os_str().is_empty()) {
            self.last_project_dir = Some(d.to_path_buf());
        }
    }

    pub(super) fn pick_project(&mut self, ctx: &egui::Context) {
        let mut d = self.load_dialog(tr!("Projekt öffnen", "Open project")).add_filter(tr!("DVDmanager-Projekt", "DVDmanager project"), &[project::EXTENSION]);
        if let Some(dir) = self.project_start_dir() {
            d = d.set_directory(dir);
        }
        if let Some(p) = d.pick_file() {
            self.note_project_dir(&p);
            self.open_project(ctx, &p);
        }
    }

    /// Speichert die Einstellungen als Projektdatei. Ohne bekannten Ort oder mit
    /// `ask` wird nach dem Ort gefragt.
    pub(super) fn save_project(&mut self, ask: bool) {
        let Some(disc) = self.disc.clone() else { return };
        let path = match (&self.project_path, ask) {
            (Some(p), false) => p.clone(),
            _ => {
                let name = self
                    .project_path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| format!("{}.{}", dialogs::file_stem(&disc.source.label), project::EXTENSION));
                let mut d = self
                    .save_dialog(tr!("Projekt speichern", "Save project"))
                    .add_filter(tr!("DVDmanager-Projekt", "DVDmanager project"), &[project::EXTENSION])
                    .set_file_name(name);
                // Ein schon gespeichertes Projekt bleibt in seinem Ordner, neue kommen in den Projektordner.
                let dir = self
                    .project_path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .filter(|d| d.is_dir())
                    .map(Path::to_path_buf)
                    .or_else(|| self.project_start_dir());
                if let Some(dir) = dir {
                    d = d.set_directory(dir);
                }
                let Some(mut p) = d.save_file() else { return };
                if !Project::is_project_path(&p) {
                    p.set_extension(project::EXTENSION);
                }
                self.note_project_dir(&p);
                p
            }
        };
        match Project::new(&disc, &self.plan).save(&path) {
            Ok(()) => {
                let time = clock_now();
                self.notice = Some((
                    trf!("Projekt gespeichert: {} ({time})", "Project saved: {} ({time})", path.file_name().unwrap_or_default().to_string_lossy()),
                    Instant::now(),
                ));
                self.recovery.mark_saved(&self.plan);
                self.recent.note(&path);
                self.project_path = Some(path);
            }
            Err(e) => self.error = Some(trf!("Das Projekt konnte nicht gespeichert werden.\n{e}", "The project could not be saved.\n{e}")),
        }
    }

    /// Stellt die Zielgröße in der Oberfläche passend zum Plan ein.
    fn sync_target_kind(&mut self) {
        let s = self.plan.target_sectors;
        self.prefs.target_kind = if s == dvd5_sectors() {
            TargetKind::Dvd5
        } else if s == dvd9_sectors() {
            TargetKind::Dvd9
        } else if s >= NO_TARGET {
            TargetKind::Unlimited
        } else {
            self.prefs.custom_mb = ((s * 2048) / (1024 * 1024)).max(1) as u32;
            TargetKind::Custom
        };
    }

    /// Erzeugt die Beispiel-DVD und öffnet sie.
    fn open_sample(&mut self, ctx: &egui::Context) {
        self.pending_project = None;
        self.project_path = None;
        self.start_loader(ctx, true, move |tx, cancel| {
            let _ = tx.send(LoadMsg::Progress(0.0, tr!("Beispiel-DVD wird erzeugt …", "Creating sample DVD …").into()));
            let tx2 = tx.clone();
            let dir = discslim::demo::build_sample(&discslim::demo::sample_dir(), |f| {
                let _ = tx2.send(LoadMsg::Progress(f * 0.8, tr!("Beispiel-DVD wird erzeugt …", "Creating sample DVD …").into()));
            })?;
            let source = Source::open(&dir)?;
            load_and_analyse(source, tx, cancel)
        });
    }

    fn start_loader(
        &mut self,
        ctx: &egui::Context,
        is_sample: bool,
        job: impl FnOnce(&std::sync::mpsc::Sender<LoadMsg>, &AtomicBool) -> Result<Disc, String> + Send + 'static,
    ) {
        self.preview.stop();
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        let ctx2 = ctx.clone();
        let live = thumbs::LiveView::start(self.prefs.live_preview);
        let frame = live.frame.clone();
        std::thread::spawn(move || {
            discslim::engine::live::bind(Some(frame));
            let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&tx, &c2)));
            discslim::engine::live::bind(None);
            let msg = match res {
                Ok(Ok(d)) => LoadMsg::Done(Box::new(d)),
                Ok(Err(e)) => LoadMsg::Failed(e),
                Err(_) => LoadMsg::Failed(tr!("Die DVD konnte nicht gelesen werden (interner Fehler).", "The DVD could not be read (internal error).").into()),
            };
            let _ = tx.send(msg);
            ctx2.request_repaint();
        });
        self.loader = Some(Loader {
            rx,
            progress: 0.0,
            text: tr!("DVD wird geöffnet …", "Opening DVD …").into(),
            cancel,
            is_sample,
            live,
        });
    }

    fn pump_loader(&mut self, ctx: &egui::Context) {
        let Some(l) = self.loader.as_mut() else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
        l.live.pump(ctx);
        let mut finished = None;
        while let Ok(m) = l.rx.try_recv() {
            match m {
                LoadMsg::Progress(f, t) => {
                    l.progress = f;
                    l.text = t;
                }
                LoadMsg::Done(d) => finished = Some(Ok(d)),
                LoadMsg::Failed(e) => finished = Some(Err(e)),
            }
        }
        let is_sample = l.is_sample;
        match finished {
            Some(Ok(d)) => {
                self.loader = None;
                self.accept_disc(*d, is_sample);
            }
            Some(Err(e)) => {
                self.loader = None;
                self.keep_plan_on_load = false;
                if self.pending_project.take().is_some() {
                    self.project_path = None;
                }
                self.cancel_restore();
                self.preview.dirty = true;
                if e != tr!("Abgebrochen", "Cancelled") {
                    self.error = Some(e);
                }
            }
            None => {}
        }
    }

    fn accept_disc(&mut self, disc: Disc, is_sample: bool) {
        if self.keep_plan_on_load {
            // Nach der Tiefenanalyse bleiben alle Einstellungen, nur die Größen werden genauer.
            self.keep_plan_on_load = false;
            self.disc = Some(Arc::new(disc));
            self.preview.dirty = true;
            return;
        }
        // Neue DVD: Auswahl und Rückgängig gehören zur alten Liste.
        self.marked.clear();
        self.mark_anchor = None;
        self.history.reset();
        self.recovery.reset();
        self.recent.refresh();
        let mut restored = false;
        // Neue DVD: alte Vorschaubilder gelten nicht mehr.
        if let Some(t) = self.thumbs.as_mut() {
            t.clear();
        }
        self.hover_loop = None;
        self.anim_loops.clear();
        // Die kleine Zielgröße der Beispiel-DVD gilt nicht für echte DVDs.
        if let Some((kind, mb)) = self.target_before_sample.take() {
            self.prefs.target_kind = kind;
            self.prefs.custom_mb = mb;
        }
        // Die Zielgröße bleibt auch bei der Beispiel-DVD die gewählte (Bild ist standardmäßig "Original").
        let _ = is_sample;
        let mut plan = Plan::new(target_sectors(&self.prefs));
        plan.remove_puo = self.prefs.remove_puo;
        plan.region_free = self.prefs.region_free;
        if self.prefs.only_lang {
            plan.keep_only_language(&disc, &self.prefs.lang);
        }
        self.plan = plan;
        self.sel = disc
            .titles
            .iter()
            .position(|t| t.category == Category::MainMovie)
            .map(|i| Selection::Item(ItemId::Title(i)))
            .unwrap_or(Selection::None);
        // Videodateien: „Ganze DVD“ ergibt keinen Sinn; jede Datei steht gleich als Eintrag
        // in der Liste, benannt nach ihrem Dateinamen.
        if discslim::engine::import::is_media_path(&disc.source.origin) {
            self.plan.mode = Mode::Reauthor;
            // In der Reihenfolge der Dateien (Titelnummer); intern steht der längste Titel vorn.
            let mut order: Vec<usize> = (0..disc.titles.len()).collect();
            order.sort_by_key(|i| disc.titles[*i].number);
            for i in order {
                let t = &disc.titles[i];
                let settings = self.plan.items.get(&ItemId::Title(i)).cloned().unwrap_or_default();
                let mut e = discslim::engine::plan::ReauthorEntry::new(i, 0, t.chapters.len().saturating_sub(1), settings);
                let total = discslim::engine::plan::entry_duration_ms(&disc, &e);
                e.cut = discslim::engine::plan::Cut::whole(total, self.prefs.cut_exact);
                e.name = disc.title_name(t).map(str::to_string);
                self.plan.reauthor.push(e);
            }
            if !self.plan.reauthor.is_empty() {
                self.sel = Selection::Entry(0);
            }
        }
        // Geladenes Projekt: seine Einstellungen ersetzen die Vorgaben.
        if let Some(proj) = self.pending_project.take() {
            match proj.plan_for(&disc) {
                Ok(plan) => {
                    self.plan = plan;
                    self.sync_target_kind();
                    if self.plan.mode == Mode::Reauthor {
                        self.sel = if self.plan.reauthor.is_empty() { Selection::None } else { Selection::Entry(0) };
                    }
                    self.notice = Some((trf!("Projekt „{}“ geladen", "Project \"{}\" loaded", proj.label), Instant::now()));
                    if let Some(p) = &self.project_path {
                        self.recent.note(p);
                    }
                    restored = true;
                }
                Err(e) => {
                    self.project_path = None;
                    self.error = Some(trf!("{e}\n\nDie DVD wurde mit den Standard-Einstellungen geöffnet.", "{e}\n\nThe DVD was opened with the default settings."));
                }
            }
        }
        self.disc = Some(Arc::new(disc));
        self.preview.dirty = true;
        // War es eine Sicherung? Sie bleibt nicht gespeichert, bis der Nutzer selbst speichert
        if restored {
            if self.finish_restore() {
                self.notice = Some((tr!("Nicht gespeicherte Arbeit wiederhergestellt", "Unsaved work restored").to_string(), Instant::now()));
            }
        } else {
            self.cancel_restore();
        }
    }

    /// Volle Analyse über alle Daten.
    fn deep_analyse(&mut self, ctx: &egui::Context) {
        let Some(disc) = self.disc.clone() else { return };
        self.keep_plan_on_load = true;
        self.start_loader(ctx, false, move |tx, cancel| {
            let mut d = (*disc).clone();
            let tx2 = tx.clone();
            let mut cb = |f: f32, t: &str| -> bool {
                let _ = tx2.send(LoadMsg::Progress(f, t.to_string()));
                !cancel.load(Ordering::Relaxed)
            };
            d.analyse(true, &mut cb)?;
            Ok(d)
        });
    }

    fn pump_job(&mut self, ctx: &egui::Context) {
        let Some(j) = self.job.as_mut() else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        j.live.pump(ctx);
        let mut done = None;
        while let Ok(m) = j.rx.try_recv() {
            match m {
                BackupMsg::Stage(s) => j.stage = s,
                BackupMsg::Progress { fraction, sectors_out, ratio_in, current } => {
                    j.fraction = fraction;
                    j.eta.push(j.started.elapsed().as_secs_f64(), fraction);
                    j.sectors_out = sectors_out;
                    j.ratio = ratio_in;
                    j.current = current;
                }
                BackupMsg::Done(s) => done = Some(JobResult::Ok(s)),
                BackupMsg::Failed(e) => done = Some(JobResult::Failed(e)),
                BackupMsg::Cancelled => done = Some(JobResult::Cancelled),
            }
        }
        if let Some(r) = done {
            self.job = None;
            self.result = Some(r);
        }
    }

    fn drives(&mut self) -> &[(String, PathBuf, bool)] {
        let stale = self.drives_at.map(|t| t.elapsed().as_secs() >= 3).unwrap_or(true);
        if stale {
            self.drives = discslim::dvd::source::optical_drives_with_video();
            self.drives_at = Some(Instant::now());
        }
        &self.drives
    }

    fn pick_folder(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.load_dialog(tr!("DVD-Ordner wählen (VIDEO_TS)", "Choose DVD folder (VIDEO_TS)")).pick_folder() {
            self.note_load(&p);
            self.open_path(ctx, p);
        }
    }

    fn pick_iso(&mut self, ctx: &egui::Context) {
        if let Some(p) = self
            .load_dialog(tr!("ISO-Abbild wählen", "Choose ISO image"))
            .add_filter(tr!("DVD-Abbild", "DVD image"), &["iso", "img"])
            .add_filter(tr!("Alle Dateien", "All files"), &["*"])
            .pick_file()
        {
            self.note_load(&p);
            self.open_path(ctx, p);
        }
    }

    fn handle_dropped(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if dropped.is_empty() {
            return;
        }
        // Bei offener Warteschlange landen alle gezogenen DVDs und Projekte dort.
        if self.queue_open {
            self.queue_add_paths(&dropped);
            return;
        }
        if self.job.is_none() && self.loader.is_none() {
            self.note_load(&dropped[0]);
            // Mehrere Videodateien: zusammen öffnen, je Datei ein Titel
            if dropped.len() > 1 && dropped.iter().all(|p| discslim::engine::import::is_media_path(p)) {
                let mut files = dropped;
                files.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default());
                self.open_media_files(ctx, files);
            } else {
                self.open_path(ctx, dropped[0].clone());
            }
        }
    }

    /// Tastenkürzel: Strg+S speichert das Projekt, Strg+Umschalt+S fragt nach dem Ort.
    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.disc.is_none() || self.loader.is_some() || self.job.is_some() {
            return;
        }
        let (save, save_as) = ctx.input_mut(|i| {
            let as_ = i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::S);
            let plain = i.consume_key(egui::Modifiers::COMMAND, egui::Key::S);
            (plain, as_)
        });
        if save || save_as {
            self.save_project(save_as);
        }
        // Entf löscht die gewählten Einträge. Nicht, solange ein Textfeld schreibt oder ein
        // Dialog offen ist.
        let dialog_open = self.backup_dlg.is_some() || self.settings_open || self.about_open || self.scene_dlg.is_some() || self.queue_open || self.result.is_some() || self.error.is_some() || self.cover.is_some() || self.file_check.is_some() || self.mark_conflict.is_some();
        // Strg+Z nimmt Änderungen zurück, Strg+Y (oder Strg+Umschalt+Z) stellt sie wieder her
        if !dialog_open && !ctx.egui_wants_keyboard_input() {
            let (redo, undo) = ctx.input_mut(|i| {
                let redo = i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z) || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
                (redo, i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z))
            });
            if undo || redo {
                self.undo_step(redo);
            }
        }
        if self.plan.mode == Mode::Reauthor && !dialog_open && !ctx.egui_wants_keyboard_input() {
            let (del, f2) = ctx.input_mut(|i| {
                (
                    i.consume_key(egui::Modifiers::NONE, egui::Key::Delete),
                    i.consume_key(egui::Modifiers::NONE, egui::Key::F2),
                )
            });
            // F2 benennt den gewählten Eintrag um
            if f2 {
                if let Selection::Entry(i) = self.sel {
                    self.start_rename(i);
                }
            }
            if del {
                let chosen = self.chosen_entries();
                if !chosen.is_empty() {
                    self.remove_entries(chosen);
                }
            }
        }
    }

    fn logic_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        ctx.request_repaint();
        if self.shot_taken.load(Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        // Mit dem Zählen warten, bis eine Ladeaktion fertig ist (außer beim Prüfbild des Ladedialogs).
        #[cfg(debug_assertions)]
        let show_loading = self.dev_state.as_deref() == Some("loading");
        #[cfg(not(debug_assertions))]
        let show_loading = false;
        if self.loader.is_some() && !show_loading {
            return;
        }
        self.frames += 1;
        // Nur für Prüfbilder: Fenstergröße vorgeben (DISCSLIM_SIZE=BreitexHöhe)
        #[cfg(debug_assertions)]
        if self.frames == 1 {
            if let Some((w, h)) = std::env::var("DISCSLIM_SIZE").ok().and_then(|s| {
                let (w, h) = s.split_once('x')?;
                Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
            }) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
            }
            // DISCSLIM_STRIP=1: zoombare Zeitleiste samt Tonspur zeigen
            if std::env::var("DISCSLIM_STRIP").as_deref() == Ok("1") {
                self.prefs.timeline_open = true;
                self.prefs.timeline_wave = true;
            }
        }
        #[cfg(debug_assertions)]
        self.apply_dev_state(ctx);
        // Bei der Zeitleiste länger warten, bis die Standbilder da sind
        #[cfg(debug_assertions)]
        let wait = if self.dev_state.as_deref().is_some_and(|s| s.starts_with("timeline") || s == "seekclick") {
            400
        } else if matches!(self.dev_state.as_deref(), Some("holdfwd" | "coverbatch" | "undokeys" | "restore")) {
            std::env::var("DISCSLIM_WAIT").ok().and_then(|v| v.parse().ok()).unwrap_or(1500)
        } else { 120 };
        #[cfg(not(debug_assertions))]
        let wait = 120;
        if self.frames >= wait && !self.shot_requested {
            self.shot_requested = true;
            let flag = self.shot_taken.clone();
            let ctx2 = ctx.clone();
            ctx.request_screenshot(move |img| {
                save_png(&path, &img);
                flag.store(true, Ordering::SeqCst);
                ctx2.request_repaint();
            });
        }
    }
}

#[cfg(debug_assertions)]
impl App {
    /// Zeigt für Prüfbilder einen bestimmten Zustand, gesteuert von außen.
    fn apply_dev_state(&mut self, ctx: &egui::Context) {
        let Some(state) = self.dev_state.clone() else { return };
        match (state.as_str(), self.frames) {
            ("save", _) if self.disc.is_some() && self.loader.is_none() => {
                // Projekt laden, speichern, beenden (prüft, ob wirklich geschrieben wird)
                let before = format!("{:?}", self.project_path);
                self.save_project(false);
                let _ = std::fs::write(
                    std::env::var("DISCSLIM_DEV_LOG").unwrap_or_else(|_| "devlog.txt".into()),
                    format!("vorher {before}\nnachher {:?}\nMeldung {:?}\nFehler {:?}\n", self.project_path, self.notice.as_ref().map(|n| n.0.clone()), self.error),
                );
                self.dev_state = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ("backup", 5) => self.open_backup_dialog(),
            ("backupsuffix", 5) => {
                // Export-Dialog mit Zusatz an den Dateinamen (zusammen geöffnete Videodateien)
                self.prefs.backup_kind = OutputKind::Mkv;
                self.open_backup_dialog();
                if let Some(d) = self.backup_dlg.as_mut() {
                    d.suffix_on = true;
                    d.template = "Serie S01E{Nr} - {Name}".into();
                    d.start_nr = 9;
                }
            }
            ("merge", 5) => {
                // Hauptfilm an Kapiteln teilen, alles markieren, zusammenführen, rückgängig, wieder
                // zusammenführen; Stände ins Protokoll
                self.plan.mode = Mode::Reauthor;
                let mut log = String::new();
                if let Some(d) = self.disc.clone() {
                    let ti = (0..d.titles.len()).max_by_key(|k| d.titles[*k].ms).unwrap_or(0);
                    let t = &d.titles[ti];
                    let mut e = discslim::engine::plan::ReauthorEntry::new(ti, 0, t.chapters.len().saturating_sub(1), Default::default());
                    let total = discslim::engine::plan::entry_duration_ms(&d, &e);
                    e.cut = discslim::engine::plan::Cut::whole(total, true);
                    e.name = Some("Film".into());
                    self.plan.reauthor.push(e);
                    let n = self.split_at_chapters(&d, 0);
                    log += &format!("geteilt in {n}: {}\n", self.plan.reauthor.len());
                    let all: Vec<usize> = (0..self.plan.reauthor.len()).collect();
                    self.marked = all.iter().copied().collect();
                    self.commit_history();
                    self.merge_selected(&d, all.clone());
                    log += &format!("zusammengeführt: {} Einträge, Name {:?}, Marken {:?}\n", self.plan.reauthor.len(), self.plan.reauthor[0].name, self.plan.reauthor[0].chapter_marks);
                    self.undo_step(false);
                    log += &format!("rückgängig: {} Einträge\n", self.plan.reauthor.len());
                    self.merge_selected(&d, all);
                    log += &format!("wieder zusammengeführt: {}\n", self.plan.reauthor.len());
                }
                let _ = std::fs::write(std::env::var("DISCSLIM_DEV_LOG").unwrap_or_else(|_| "devlog.txt".into()), log);
            }
            ("mergeproj", 5) if self.disc.is_some() && self.loader.is_none() => {
                // Geladenes Projekt: wie mit der Maus alle markieren (Klick, Umschalt+Klick) und
                // prüfen, was das Rechtsklick-Menü anbieten würde; dann zusammenführen.
                let mut log = String::new();
                if let Some(d) = self.disc.clone() {
                    let n = self.plan.reauthor.len();
                    self.click_entry(0, false, false);
                    self.click_entry(n.saturating_sub(1), false, true);
                    let (chosen, check) = self.merge_check(&d);
                    log += &format!("markiert {:?}, Menü {}\n", chosen, match &check { Ok(_) => "aktiv".to_string(), Err(e) => format!("grau: {e:?}") });
                    if check.is_ok() {
                        self.merge_selected(&d, chosen);
                        let e = &self.plan.reauthor[0];
                        log += &format!("danach {} Einträge, Schnitt {:?}, Kapitel {}..{}\n", self.plan.reauthor.len(), e.cut, e.first_chapter, e.last_chapter);
                    }
                }
                let _ = std::fs::write(std::env::var("DISCSLIM_DEV_LOG").unwrap_or_else(|_| "devlog.txt".into()), log);
                self.dev_state = Some("mergeproj-fertig".into());
            }
            // Klick auf die Zeitleiste während der Wiedergabe nachstellen: Taste 4 Bilder lang
            // gedrückt (Sprung zum Schlüsselbild je Bild), dann loslassen (bildgenauer Sprung)
            ("seekclick", 20) => {
                self.sel = Selection::Source(0);
                self.preview.dirty = true;
            }
            ("seekclick", 60) => self.preview.play(),
            ("seekclick", n) if n == 120 || n == 132 => {
                if let Ok(log) = std::env::var("DISCSLIM_FRAMELOG") {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
                        let _ = writeln!(f, "--- Klick, Bild {n} ---");
                    }
                }
                // Wie die Zeitleiste: Drücken, 12 Bilder (etwa 0,15 s) später Loslassen
                self.preview.strip_click_for_test(9_100.0, n == 132);
            }
            // „Cover-Scan zerlegen“ mit dem Scan aus DISCSLIM_COVER
            ("cover" | "coverbatch" | "coverdbl", 5) => {
                // (mehrere Scans durch | getrennt; DISCSLIM_SPINE=0 lässt den Rücken stehen)
                if let Ok(f) = std::env::var("DISCSLIM_COVER") {
                    let files = f.split('|').filter(|s| !s.is_empty()).map(PathBuf::from).collect();
                    let remove = std::env::var("DISCSLIM_SPINE").map_or(true, |v| v != "0");
                    self.start_cover_split(ctx, files, remove);
                }
            }
            // DISCSLIM_COVERGO="Index[,1]": zu diesem Scan blättern (mit 1: Markierung entfernen)
            ("cover" | "coverbatch" | "coverdbl", 30) => {
                let v: Vec<usize> = std::env::var("DISCSLIM_COVERGO").unwrap_or_default().split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if let Some(i) = v.first() {
                    self.dev_cover_goto(ctx, *i, v.get(1) == Some(&1));
                }
                // DISCSLIM_TONE="Helligkeit,Kontrast,Automatik 0/1[,Farbton,Sättigung]"
                let t: Vec<i16> = std::env::var("DISCSLIM_TONE").unwrap_or_default().split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if t.len() >= 3 {
                    let at = |k: usize| t.get(k).copied().unwrap_or(0);
                    self.dev_cover_tone(discslim::engine::cover::Tone {
                        brightness: at(0) as i8,
                        contrast: at(1) as i8,
                        auto: at(2) != 0,
                        hue: at(3),
                        saturation: at(4) as i8,
                    });
                }
            }
            // „coverbatch“: wie „cover“, dann markierte Scans zerlegen (schreibt neben die Scans!)
            ("coverbatch", 90) => self.dev_cover_batch(ctx),
            ("filecheck", 5) => {
                // „Datei prüfen“ mit den Dateien aus DISCSLIM_CHECK (durch | getrennt)
                let files: Vec<PathBuf> = std::env::var("DISCSLIM_CHECK").unwrap_or_default().split('|').filter(|s| !s.is_empty()).map(PathBuf::from).collect();
                self.start_file_check(ctx, files);
            }
            ("backupfile" | "backupsep" | "backupone", 5) => {
                // Export als Datei mit allen Titeln in der Liste; wahlweise als Einzeldateien.
                // „backupone“: nur ein benannter Eintrag, einzeln gespeichert
                self.plan.mode = Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    let n = if state == "backupone" { 1 } else { d.titles.len() };
                    for (i, t) in d.titles.iter().enumerate().take(n) {
                        let e = discslim::engine::plan::ReauthorEntry::new(i, 0, t.chapters.len().saturating_sub(1), Default::default());
                        self.plan.reauthor.push(e);
                    }
                }
                if state == "backupone" {
                    if let Some(e) = self.plan.reauthor.first_mut() {
                        e.name = Some("Mein Lieblingstitel".into());
                    }
                }
                self.prefs.backup_kind = OutputKind::Mkv;
                self.open_backup_dialog();
                if let Some(dlg) = self.backup_dlg.as_mut() {
                    dlg.separate = state != "backupfile";
                }
            }
            // „coverintro“: MKV-Export mit Titelbild (DISCSLIM_COVER) und Vorspann
            ("coverintro", 5) => {
                self.prefs.backup_kind = OutputKind::Mkv;
                self.plan.mkv_cover = std::env::var_os("DISCSLIM_COVER").map(PathBuf::from);
                self.plan.mkv_intro = Some(Default::default());
                self.open_backup_dialog();
            }
            ("about", 5) => self.about_open = true,
            ("timeline" | "timelinezoom" | "timelineoff", 5) => {
                self.prefs.timeline_open = state != "timelineoff";
                self.dev_state = Some("cut".into());
                self.apply_dev_state(ctx);
                self.dev_state = Some(state.clone());
            }
            ("timeline" | "timelinezoom", 60) => self.preview.seek_time(20_000.0, true),
            ("timelinezoom", 80) => self.preview.dev_zoom(8.0, 18_000.0),
            ("cut" | "cutview", 5) => {
                self.plan.mode = discslim::engine::plan::Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    let t = &d.titles[0];
                    let mut e = discslim::engine::plan::ReauthorEntry::new(0, 0, t.chapters.len().saturating_sub(1), Default::default());
                    e.cut.start_ms = Some(8_000);
                    e.cut.end_ms = Some(41_500);
                    e.cut.exact = true;
                    self.plan.reauthor.push(e);
                }
                self.sel = Selection::Entry(0);
                self.preview.dirty = true;
            }
            ("cutview", 60) => self.preview.cut_view = true,
            ("fadeall", 5) => {
                // Zwei Einträge; der erste hat eine Blende, die auf den zweiten übertragen wird
                self.dev_state = Some("fade".into());
                self.apply_dev_state(ctx);
                if let Some(d) = self.disc.clone() {
                    let t = &d.titles[1.min(d.titles.len() - 1)];
                    let e = discslim::engine::plan::ReauthorEntry::new(1.min(d.titles.len() - 1), 0, t.chapters.len().saturating_sub(1), Default::default());
                    self.plan.reauthor.push(e);
                }
                self.dev_state = Some("fadeall".into());
            }
            ("fade", 5) => {
                // Schnitt mit Blenden; die Vorschau steht mitten im Einblenden
                self.plan.mode = Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    let t = &d.titles[0];
                    let mut e = discslim::engine::plan::ReauthorEntry::new(0, 0, t.chapters.len().saturating_sub(1), Default::default());
                    e.cut = discslim::engine::plan::Cut { start_ms: Some(8_000), end_ms: Some(41_500), exact: true, remove: false };
                    e.fade = discslim::engine::plan::Fades {
                        fade_in: discslim::engine::plan::FadeKind::Black,
                        fade_out: discslim::engine::plan::FadeKind::White,
                        ms: 1_500,
                        ms_out: 3_000,
                        audio: false,
                        ..Default::default()
                    };
                    self.plan.reauthor.push(e);
                }
                self.sel = Selection::Entry(0);
                self.preview.dirty = true;
            }
            ("fade", 40) => self.preview.seek_time(8_600.0, true),
            ("scenes", 5) => {
                // Szenendialog mit fertiger Analyse des Hauptfilms
                self.plan.mode = Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    let t = &d.titles[0];
                    let mut e = discslim::engine::plan::ReauthorEntry::new(0, 0, t.chapters.len().saturating_sub(1), Default::default());
                    e.cut = discslim::engine::plan::Cut::whole(t.ms, false);
                    self.plan.reauthor.push(e);
                }
                self.sel = Selection::Entry(0);
                self.preview.dirty = true;
                self.open_scene_dialog(0, ctx);
                if let Some(dlg) = self.scene_dlg.as_mut() {
                    dlg.wait_for_result();
                }
            }
            ("scenes", 30) => {
                if let Some(dlg) = self.scene_dlg.as_mut() {
                    dlg.deselect(1);
                    dlg.scrub_first();
                }
            }
            ("split", 5) => {
                // Titel 1 nach Kapiteln zerlegen und ohne Größengrenze anzeigen
                if let Some(d) = self.disc.clone() {
                    let last = d.titles[0].chapters.len().saturating_sub(1);
                    let s = self.plan.settings(ItemId::Title(0));
                    self.split_chapters(&d, 0, 0, last, s, 0);
                }
                self.prefs.target_kind = TargetKind::Unlimited;
                self.plan.target_sectors = target_sectors(&self.prefs);
            }
            ("allshort", 5) => {
                // Sehr kurze Schnitte, um das Weiterschalten zu prüfen
                self.plan.mode = discslim::engine::plan::Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    for (i, t) in d.titles.iter().enumerate() {
                        let mut e = discslim::engine::plan::ReauthorEntry::new(i, 0, t.chapters.len().saturating_sub(1), Default::default());
                        e.cut = discslim::engine::plan::Cut { start_ms: Some(1_000), end_ms: Some(1_600), exact: true, remove: false };
                        self.plan.reauthor.push(e);
                    }
                }
                self.sel = Selection::Entry(0);
                self.preview.dirty = true;
            }
            ("allend", 5) => {
                // Kurze Schnitte, die genau am Titelende aufhören
                self.plan.mode = discslim::engine::plan::Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    for (i, t) in d.titles.iter().enumerate() {
                        let mut e = discslim::engine::plan::ReauthorEntry::new(i, 0, t.chapters.len().saturating_sub(1), Default::default());
                        let total = discslim::engine::plan::entry_duration_ms(&d, &e);
                        e.cut = discslim::engine::plan::Cut { start_ms: Some(total.saturating_sub(600)), end_ms: Some(total), exact: true, remove: false };
                        self.plan.reauthor.push(e);
                    }
                }
                self.sel = Selection::Entry(0);
                self.preview.dirty = true;
            }
            ("revprog", 5) => {
                // Lange Schnitte, Rückwärtsfahrt vom Anfang des zweiten Eintrags in den ersten hinein
                self.plan.mode = discslim::engine::plan::Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    for (i, t) in d.titles.iter().enumerate().take(2) {
                        let mut e = discslim::engine::plan::ReauthorEntry::new(i, 0, t.chapters.len().saturating_sub(1), Default::default());
                        e.cut = discslim::engine::plan::Cut { start_ms: Some(2_000), end_ms: Some(6_000), exact: true, remove: false };
                        self.plan.reauthor.push(e);
                    }
                }
                self.sel = Selection::Entry(0);
                self.preview.dirty = true;
            }
            ("revprog", 30) => {
                self.update_program();
                self.preview.program = true;
                self.preview.prog_cur = 1;
                self.preview.prog_seek = Some(2_000.0);
                self.preview.prog_play = Some(false);
            }
            ("revprog", 60) => self.preview.dev_hold_reverse(),
            ("allshort" | "allend", 30) => {
                self.update_program();
                self.preview.program = true;
                self.preview.prog_cur = 0;
                self.preview.prog_seek = self.preview.prog.first().map(|c| c.1);
                self.preview.prog_play = Some(true);
            }
            // Übergang anhören: Eintrag 1 = Titel 1 ab 10 s, Eintrag 2 = Titel 3 ab 5 s.
            // Protokolliert die Wiedergabe und wartet mit dem Prüfbild, bis sie angehalten hat.
            ("listen", 5) => {
                self.plan.mode = discslim::engine::plan::Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    // DISCSLIM_LISTEN=same|samekey: zwei aneinanderliegende Szenen desselben Titels
                    let variant = std::env::var("DISCSLIM_LISTEN").unwrap_or_default();
                    // tour: drei Einträge, "Alle Schnitte abspielen" geht alle Schnitte durch
                    let parts: Vec<(usize, u64, u64)> = if variant.starts_with("same") {
                        vec![(0, 10_000, 20_000), (0, 20_000, 30_000)]
                    } else if variant == "tour" {
                        vec![(0, 10_000, 20_000), (2, 5_000, 15_000), (0, 30_000, 40_000)]
                    } else {
                        vec![(0, 10_000, 20_000), (2, 5_000, 15_000)]
                    };
                    let exact = variant != "samekey";
                    for (t, a, b) in parts {
                        let mut e = discslim::engine::plan::ReauthorEntry::new(t, 0, d.titles[t].chapters.len().saturating_sub(1), Default::default());
                        e.cut = discslim::engine::plan::Cut { start_ms: Some(a), end_ms: Some(b), exact, remove: false };
                        self.plan.reauthor.push(e);
                    }
                }
                self.sel = Selection::Entry(0);
                self.preview.dirty = true;
            }
            // Klickfolge mit Strg/Umschalt; protokolliert die Markierung nach jedem Klick
            ("clicks", 5) => {
                self.plan.mode = Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    for _ in 0..2 {
                        for (i, t) in d.titles.iter().enumerate() {
                            self.plan.reauthor.push(discslim::engine::plan::ReauthorEntry::new(i, 0, t.chapters.len().saturating_sub(1), Default::default()));
                        }
                    }
                }
                self.sel = Selection::Entry(2);
                let steps: [(usize, bool, bool); 7] = [(0, false, false), (3, false, true), (5, false, true), (2, false, true), (4, true, false), (5, false, true), (1, false, false)];
                let mut out = String::new();
                for (i, ctrl, shift) in steps {
                    self.click_entry(i, ctrl, shift);
                    let how = if ctrl { "Strg+" } else if shift { "Umschalt+" } else { "" };
                    out += &format!("{how}Klick auf {}: markiert {:?}, gewählt {:?}\n", i + 1, self.marked.iter().map(|m| m + 1).collect::<Vec<_>>(), self.sel);
                }
                if let Ok(log) = std::env::var("DISCSLIM_DEV_LOG") {
                    let _ = std::fs::write(log, out);
                }
            }
            // An Kapiteln teilen: Titel 1 (geschnitten 5 s bis 60 s) mit eigenen Marken bei
            // 3 s (außerhalb), 20 s und 40 s; DISCSLIM_SPLIT=dvd: mit den Kapiteln der DVD.
            // Bild 5 zeigt den Eintrag vor dem Teilen, Bild 60 teilt und protokolliert.
            ("chsplit", 5) => {
                self.plan.mode = Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    let mut e = discslim::engine::plan::ReauthorEntry::new(0, 0, d.titles[0].chapters.len().saturating_sub(1), Default::default());
                    e.cut = discslim::engine::plan::Cut { start_ms: Some(5_000), end_ms: Some(60_000), exact: true, remove: false };
                    e.name = Some("Film".into());
                    e.fade.fade_in = discslim::engine::plan::FadeKind::Black;
                    e.fade.fade_out = discslim::engine::plan::FadeKind::White;
                    if std::env::var("DISCSLIM_SPLIT").as_deref() != Ok("dvd") {
                        e.chapter_marks = Some(vec![3_000, 20_000, 40_000]);
                    }
                    self.plan.reauthor.push(e);
                }
                self.sel = Selection::Entry(0);
                self.preview.dirty = true;
            }
            ("chsplit", 60) if std::env::var("DISCSLIM_SPLIT").as_deref() != Ok("show") => {
                if let Some(d) = self.disc.clone() {
                    let n = self.split_at_chapters(&d, 0);
                    let line: Vec<String> =
                        self.plan.reauthor.iter().map(|e| format!("{:?}-{:?} {:?} {:?}/{:?}", e.cut.start_ms, e.cut.end_ms, e.name, e.fade.fade_in, e.fade.fade_out)).collect();
                    if let Ok(log) = std::env::var("DISCSLIM_DEV_LOG") {
                        let _ = std::fs::write(log, format!("{n} Teile: {line:#?}\ngewählt {:?}\n", self.sel));
                    }
                }
            }
            // Umbenennen: zwei Einträge, der zweite hat schon einen Namen, der erste wird bearbeitet
            ("rename", 5) => {
                self.plan.mode = Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    for (i, t) in d.titles.iter().enumerate().take(3) {
                        self.plan.reauthor.push(discslim::engine::plan::ReauthorEntry::new(i, 0, t.chapters.len().saturating_sub(1), Default::default()));
                    }
                }
                if let Some(e) = self.plan.reauthor.get_mut(1) {
                    e.name = Some("Szene am Strand mit einem sehr langen Namen, der nicht in die Zeile passt".into());
                }
                self.sel = Selection::Entry(0);
                self.start_rename(0);
                if let Some(r) = self.rename.as_mut() {
                    r.1 = "Mein Titel".into();
                }
                self.preview.dirty = true;
            }
            // Mehrfachauswahl: drei Einträge, 1 und 3 markiert, entfernen, rückgängig
            ("multi", 5) => {
                self.plan.mode = Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    for (i, t) in d.titles.iter().enumerate() {
                        self.plan.reauthor.push(discslim::engine::plan::ReauthorEntry::new(i, 0, t.chapters.len().saturating_sub(1), Default::default()));
                    }
                }
                self.sel = Selection::Entry(2);
                self.marked = [0usize, 2].into_iter().collect();
                self.preview.dirty = true;
            }
            // „restore“: gefundene Sicherung (Ordner DISCSLIM_RECOVERY) wiederherstellen
            ("restore", 30) => self.dev_restore(ctx),
            ("undokeys", 5) => {
                self.plan.mode = Mode::Reauthor;
                for i in 0..2 {
                    self.plan.reauthor.push(discslim::engine::plan::ReauthorEntry::new(i, 0, 0, Default::default()));
                }
                self.sel = Selection::Entry(0);
            }
            ("undokeys", 20) => self.plan.reauthor[0].cut.start_ms = Some(2_000),
            ("undokeys", 30) => self.plan.reauthor[1].name = Some("Neu".into()),
            ("undokeys", 40) => self.plan.reauthor.swap(0, 1),
            ("undokeys", n) if n % 10 == 5 && n > 40 => {
                if let Ok(log) = std::env::var("DISCSLIM_DEV_LOG") {
                    use std::io::Write;
                    let list: Vec<String> = self.plan.reauthor.iter().map(|e| format!("T{} {:?} {:?}", e.title, e.cut.start_ms, e.name)).collect();
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
                        let _ = writeln!(f, "Bild {n}: {list:?} | zurück {:?} | vor {:?}", self.history.label(false), self.history.label(true));
                    }
                }
            }
            ("multi", 30 | 50 | 70) => {
                let titles: Vec<usize> = self.plan.reauthor.iter().map(|e| e.title + 1).collect();
                let line = format!(
                    "Bild {}: Einträge (Titel) {titles:?}, gewählt {:?}, markiert {:?}, betroffen {:?}, rückgängig {}\n",
                    self.frames,
                    self.sel,
                    self.marked,
                    self.chosen_entries(),
                    self.history.label(false).unwrap_or_default()
                );
                if let Ok(log) = std::env::var("DISCSLIM_DEV_LOG") {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
                        let _ = f.write_all(line.as_bytes());
                    }
                }
                match self.frames {
                    30 => {
                        let c = self.chosen_entries();
                        self.remove_entries(c);
                    }
                    50 => self.undo_step(false),
                    _ => {}
                }
            }
            ("listen", 40) if std::env::var("DISCSLIM_LISTEN").as_deref() == Ok("switch") => {
                // Ansicht „Ganzer Titel“: Wechsel zum zweiten Eintrag
                self.sel = Selection::Entry(1);
            }
            ("listen", 40) if std::env::var("DISCSLIM_LISTEN").as_deref() == Ok("tour") => self.play_cut_tour(),
            ("listen", 40) => self.listen_junction(0),
            ("listen", n) if n > 40 => {
                if let Ok(log) = std::env::var("DISCSLIM_DEV_LOG") {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
                        let _ = writeln!(f, "{} {}", clock_now(), self.preview.dev_status());
                    }
                }
                if self.preview.listen_until.is_some() || self.preview.is_playing() {
                    self.frames = 100; // Prüfbild erst nach dem Anhalten
                }
            }
            ("autoplay", 40) => {
                // Einstellung an, Klick auf den zweiten (geschnittenen) Eintrag der neuen DVD
                self.prefs.autoplay = true;
                self.click_entry(1, false, false);
            }
            ("autoplay", n) if n > 40 && n % 10 == 0 => {
                if let Ok(log) = std::env::var("DISCSLIM_DEV_LOG") {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
                        let _ = writeln!(f, "Bild {n}: gewählt {:?} {}", self.sel, self.preview.dev_status());
                    }
                }
            }
            ("live", 5) => {
                // Fortschrittsfenster mit eingeschaltetem Bild: ein Thread liest die Beispiel-DVD
                // VOBU für VOBU wie ein Export und bietet die Daten dem Bild an.
                let Some(disc) = self.disc.clone() else { return };
                let live = thumbs::LiveView::start(true);
                let frame = live.frame.clone();
                std::thread::spawn(move || {
                    discslim::engine::live::bind(Some(frame));
                    if let Ok(r) = disc.source.reader(discslim::dvd::source::Space::title(1)) {
                        let total = r.sectors();
                        let mut vr = discslim::engine::transcode::VobuReader::new(r, 0, total);
                        for _ in 0..40 {
                            if !matches!(vr.next(), Ok(Some(_))) {
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(100));
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_secs(20));
                    discslim::engine::live::bind(None);
                });
                let (_tx, rx) = channel();
                self.job = Some(Job {
                    rx,
                    cancel: Arc::new(AtomicBool::new(false)),
                    started: Instant::now(),
                    stage: "Titelset 1".into(),
                    current: String::new(),
                    fraction: 0.4,
                    sectors_out: 120_000,
                    ratio: 0.8,
                    live,
                    eta: Eta::default(),
                });
            }
            ("separate", 10) => {
                // Export-Dialog: MKV als Einzeldateien, ein Eintrag umbenannt
                if let Some(e) = self.plan.reauthor.get_mut(1) {
                    e.name = Some("Strandszene".into());
                }
                self.open_backup_dialog();
                if let Some(d) = self.backup_dlg.as_mut() {
                    d.kind = OutputKind::Mkv;
                    d.separate = true;
                }
            }
            ("iso", 5) => {
                self.open_backup_dialog();
                if let Some(d) = self.backup_dlg.as_mut() {
                    d.kind = OutputKind::Iso;
                    d.burn = true;
                }
            }
            ("anim", 6) => self.prefs.thumb_anim = true,
            ("anim", n) if n % 20 == 0 => {
                if let Ok(log) = std::env::var("DISCSLIM_DEV_LOG") {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
                        let with_tex = self.anim_loops.values().filter(|l| l.texture().is_some()).count();
                        let _ = writeln!(f, "Bild {n}: {} Schleifen, {with_tex} mit Bild, Maus-Schleife {}", self.anim_loops.len(), self.hover_loop.is_some());
                    }
                }
            }
            // Wechsel von „Nur Schnitt“ zu „Alle Schnitte“ während der Wiedergabe von Eintrag 2:
            // protokolliert die Stelle vor und nach dem Wechsel
            ("toall", 40) => {
                self.preview.cut_view = true;
                self.sel = Selection::Entry(1);
            }
            ("toall", 60) => self.preview.play(),
            ("toall", n) if n >= 80 && n % 5 == 0 && n <= 110 => {
                if n == 90 {
                    self.update_program();
                    self.preview.enter_program(1);
                }
                if let Ok(log) = std::env::var("DISCSLIM_DEV_LOG") {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
                        let _ = writeln!(f, "Bild {n}: {}", self.preview.dev_status());
                    }
                }
            }
            ("allcuts" | "autoplay" | "separate" | "anim" | "toall", 5) => {
                self.plan.mode = discslim::engine::plan::Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    for (i, t) in d.titles.iter().enumerate() {
                        let mut e = discslim::engine::plan::ReauthorEntry::new(i, 0, t.chapters.len().saturating_sub(1), Default::default());
                        let total = discslim::engine::plan::entry_duration_ms(&d, &e);
                        e.cut = discslim::engine::plan::Cut { start_ms: Some(2_000), end_ms: Some(total.saturating_sub(3_000)), exact: false, remove: false };
                        self.plan.reauthor.push(e);
                    }
                }
                self.sel = Selection::Entry(0);
                self.preview.dirty = true;
            }
            ("allcuts", 40) => {
                self.update_program();
                self.preview.program = true;
                self.preview.prog_cur = 0;
                self.preview.prog_seek = self.preview.prog.first().map(|c| c.1);
                self.preview.prog_play = Some(true);
            }
            ("overwrite", 5) => {
                self.open_backup_dialog();
                if let Some(d) = self.backup_dlg.as_mut() {
                    d.kind = OutputKind::Folder;
                    d.overwrite = Some(vec!["VIDEO_TS\\VIDEO_TS.IFO".into(), "VIDEO_TS\\VTS_01_0.IFO".into(), "VIDEO_TS\\VTS_01_1.VOB".into()]);
                }
            }
            ("stereo", 5) => {
                // Titel mit Tonspuren, erste Spur „Links auf beide“ (nur Titel 1)
                let mut s = self.plan.settings(ItemId::Title(0));
                s.stereo[0] = discslim::engine::plan::StereoFix::LeftToBoth;
                s.audio_delay_ms = 120;
                self.plan.items.insert(ItemId::Title(0), s);
                self.sel = Selection::Item(ItemId::Title(0));
                self.preview.dirty = true;
            }
            ("source", 5) => {
                self.plan.mode = discslim::engine::plan::Mode::Reauthor;
                self.sel = Selection::Source(1);
                self.preview.dirty = true;
            }
            ("vob", 5) => {
                self.open_backup_dialog();
                if let Some(d) = self.backup_dlg.as_mut() {
                    d.kind = OutputKind::Vob;
                }
            }
            ("mkv", 5) => {
                self.open_backup_dialog();
                if let Some(d) = self.backup_dlg.as_mut() {
                    d.kind = OutputKind::Mkv;
                }
            }
            ("chaptercuts", 5) => {
                // Wie "allcuts", mit Kapitelmarken an den Schnitten
                self.dev_state = Some("allcuts".into());
                self.apply_dev_state(ctx);
                self.plan.chapters_at_cuts = true;
                self.dev_state = Some("chaptercuts".into());
            }
            ("chaptercuts", 40) => {
                self.update_program();
                self.preview.program = true;
                self.preview.prog_cur = 0;
                self.preview.prog_seek = self.preview.prog.first().map(|c| c.1);
            }
            ("nosplit", 5) => {
                self.open_backup_dialog();
                if let Some(d) = self.backup_dlg.as_mut() {
                    d.kind = OutputKind::Folder;
                    d.no_split = true;
                }
            }
            ("loading", 2) => {
                // Ladedialog mit Live-Bild: die DVD neu einlesen und das Fenster offen halten
                if let Some(d) = self.disc.take() {
                    let origin = d.source.origin.clone();
                    self.prefs.live_preview = true;
                    self.start_loader(ctx, false, move |tx, cancel| {
                        let disc = load_and_analyse(Source::open(&origin)?, tx, cancel)?;
                        let _ = tx.send(LoadMsg::Progress(0.86, tr!("DVD wird analysiert …", "Analysing DVD …").into()));
                        std::thread::sleep(std::time::Duration::from_secs(30));
                        Ok(disc)
                    });
                }
            }
            ("chapters", 5) => {
                // Eintrag mit eigenen Kapitelmarken, eine davon außerhalb des Schnitts
                self.plan.mode = Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    let t = &d.titles[0];
                    let mut e = discslim::engine::plan::ReauthorEntry::new(0, 0, t.chapters.len().saturating_sub(1), Default::default());
                    let total = discslim::engine::plan::entry_duration_ms(&d, &e);
                    e.cut.end_ms = Some(total * 7 / 8);
                    e.chapter_marks = Some(vec![total / 5, total * 2 / 5, total * 3 / 5, total * 9 / 10]);
                    self.plan.reauthor.push(e);
                    // Zweite Marke gilt als gerade gesetzt (Hervorhebung)
                    self.last_mark = Some((0, total * 2 / 5, true));
                }
                self.sel = Selection::Entry(0);
                self.preview.dirty = true;
            }
            ("markconflict", 5) => {
                // Wie „chapters“, dazu die Rückfrage: neue Marke 0,4 s neben der zweiten
                self.dev_state = Some("chapters".into());
                self.apply_dev_state(ctx);
                if let Some(d) = self.disc.clone() {
                    let e = &self.plan.reauthor[0];
                    let total = discslim::engine::plan::entry_duration_ms(&d, e);
                    self.mark_conflict = Some(MarkConflict { entry: 0, new_at: total * 2 / 5 + 400, existing: total * 2 / 5, moved_from: None });
                }
                self.dev_state = Some("markconflict".into());
            }
            // Vorwärts-Knopf gehalten: DISCSLIM_HOLD="Titel,Anfang,Ende,Ab[,bildgenau 0/1]" (ms; Titel ab 0),
            // DISCSLIM_CUTVIEW=1 für „Nur Schnitt“. Mit DISCSLIM_FRAMELOG die Bilder protokollieren.
            ("holdfwd", 5) => {
                let v: Vec<u64> = std::env::var("DISCSLIM_HOLD").unwrap_or_default().split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if let (Some(d), [t, a, b, _, rest @ ..]) = (self.disc.clone(), v.as_slice()) {
                    let exact = rest.first().is_none_or(|x| *x != 0);
                    self.plan.mode = discslim::engine::plan::Mode::Reauthor;
                    let t = *t as usize;
                    let last = d.titles[t].chapters.len().saturating_sub(1);
                    let mut e = discslim::engine::plan::ReauthorEntry::new(t, 0, last, Default::default());
                    e.cut = discslim::engine::plan::Cut { start_ms: Some(*a), end_ms: Some(*b), exact, remove: false };
                    self.plan.reauthor.push(e);
                    self.sel = Selection::Entry(0);
                    self.preview.cut_view = std::env::var("DISCSLIM_CUTVIEW").as_deref() == Ok("1");
                    self.preview.dirty = true;
                }
            }
            ("holdfwd", 60) => {
                let v: Vec<f64> = std::env::var("DISCSLIM_HOLD").unwrap_or_default().split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if let Some(ms) = v.get(3) {
                    self.preview.dev_seek(*ms);
                }
            }
            ("holdfwd", 120) => self.preview.dev_hold_forward(),
            ("cutremove", 5) => {
                // Wie „chapters“, Schnittmodus „Ausschneiden“ mit Blende an der Nahtstelle
                self.dev_state = Some("chapters".into());
                self.apply_dev_state(ctx);
                if let Some(d) = self.disc.clone() {
                    let e = &mut self.plan.reauthor[0];
                    let total = discslim::engine::plan::entry_duration_ms(&d, e);
                    e.cut = discslim::engine::plan::Cut { start_ms: Some(total * 2 / 5), end_ms: Some(total * 3 / 5), exact: true, remove: true };
                    e.fade.fade_in = discslim::engine::plan::FadeKind::Black;
                    e.fade.seam = discslim::engine::plan::FadeKind::Black;
                    e.fade.seam_ms = 1_500;
                    self.last_mark = None;
                    self.preview.dirty = true;
                }
                self.dev_state = Some("cutremove".into());
            }
            ("queue", 5) => {
                use discslim::engine::batch::{AutoSettings, BatchItem, PlanSource, Status};
                let auto = AutoSettings { target_sectors: dvd5_sectors(), only_lang: None, remove_puo: false, region_free: false, split_vob: true };
                let src = self.disc.as_ref().map(|d| d.source.origin.clone()).unwrap_or_default();
                for (label, status, f) in [
                    ("URLAUB_2019", Status::Failed("Diese DVD ist kopiergeschützt (CSS) und wird nicht verarbeitet.".into()), 0.0),
                    ("HOCHZEIT", Status::Running, 0.42),
                    ("KINDERGEBURTSTAG", Status::Waiting, 0.0),
                    ("WEIHNACHTEN", Status::Waiting, 0.0),
                ] {
                    let mut it = BatchItem::new(src.clone(), label.into(), PlanSource::Auto(auto.clone()), discslim::engine::backup::Output::Iso(PathBuf::from(format!("C:\\Videos\\{label}_converted.iso"))), false);
                    it.status = status;
                    it.fraction = f;
                    it.stage = "Titelset 1".into();
                    self.queue.push(it);
                }
                self.queue_open = true;
            }
            ("settings", 5) => {
                self.settings_open = true;
                self.prefs.ext = ExtStyle { upper: [true, true, false], mpeg_long: true };
            }
            ("light", 5) => self.set_dark(ctx, false),
            ("play", 5) => self.preview.play(),
            ("sample", 1) => {
                self.frames = 2;
                self.dev_state = None;
                self.open_sample(ctx);
            }
            ("job", 5) => {
                self.open_backup_dialog();
                if let (Some(d), Ok(p)) = (self.backup_dlg.as_mut(), std::env::var("DISCSLIM_DEV_TARGET")) {
                    d.iso = p;
                }
                self.start_job(ctx);
            }
            ("reauthor", 5) => {
                self.plan.mode = discslim::engine::plan::Mode::Reauthor;
                if let Some(d) = self.disc.clone() {
                    for (i, t) in d.titles.iter().enumerate() {
                        self.plan.reauthor.push(discslim::engine::plan::ReauthorEntry::new(
                            i,
                            0,
                            t.chapters.len().saturating_sub(1),
                            Default::default(),
                        ));
                    }
                }
                self.sel = Selection::Entry(0);
                self.preview.dirty = true;
            }
            // Ergebnisfenster mit Prüfung und Übersichtsbild (sauber bzw. mit Fund)
            ("result" | "resultbad", 5) => {
                let bad = state == "resultbad";
                let check = discslim::engine::inspect::CheckReport {
                    audio_breaks: if bad { vec![83.2, 1245.0] } else { Vec::new() },
                    time_jumps: if bad { vec![1245.0] } else { Vec::new() },
                    seconds: 1830.0,
                    tracks: 1,
                    ..Default::default()
                };
                self.result = Some(JobResult::Ok(BackupSummary {
                    path: PathBuf::from(r"D:\Filme\Szenen.mpg"),
                    sectors: 900_000,
                    target_sectors: u64::MAX,
                    source_sectors: 1_400_000.0,
                    seconds: 95.0,
                    fits: true,
                    burn_started: false,
                    check: Some(check),
                    sheet: Some(PathBuf::from(r"D:\Filme\Szenen.jpg")),
                    extra_error: None,
                    files: 1,
                }));
            }
            _ => {}
        }
    }
}

/// Öffnet DVD, Ordner, ISO oder eine einzelne VOB-/MPEG-Datei (die dafür umgepackt wird).
fn open_any(path: &Path, tx: &std::sync::mpsc::Sender<LoadMsg>, cancel: &AtomicBool) -> Result<Source, String> {
    discslim::engine::import::open_source(path, &mut |f, t| {
        let _ = tx.send(LoadMsg::Progress(f, t.to_string()));
        !cancel.load(Ordering::Relaxed)
    })
}

/// Wie `open_any`, auch für mehrere zusammen geöffnete VOB-/MPEG-Dateien.
fn open_any_list(paths: &[PathBuf], tx: &std::sync::mpsc::Sender<LoadMsg>, cancel: &AtomicBool) -> Result<Source, String> {
    discslim::engine::import::open_sources(paths, &mut |f, t| {
        let _ = tx.send(LoadMsg::Progress(f, t.to_string()));
        !cancel.load(Ordering::Relaxed)
    })
}

/// Aktuelle Ortszeit als „HH:MM:SS“.
fn clock_now() -> String {
    #[cfg(windows)]
    {
        // SAFETY: GetLocalTime füllt nur die zurückgegebene Struktur.
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
    }
    #[cfg(not(windows))]
    {
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) % 86_400;
        format!("{:02}:{:02}:{:02} UTC", s / 3600, s / 60 % 60, s % 60)
    }
}

fn save_png(path: &Path, img: &egui::ColorImage) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut rgba = Vec::with_capacity(img.pixels.len() * 4);
    for px in &img.pixels {
        rgba.extend_from_slice(&px.to_srgba_unmultiplied());
    }
    let [w, h] = img.size;
    if let Err(e) = image::save_buffer(path, &rgba, w as u32, h as u32, image::ExtendedColorType::Rgba8) {
        eprintln!("Bild konnte nicht gespeichert werden: {e}");
    }
}

fn load_and_analyse(
    source: Source,
    tx: &std::sync::mpsc::Sender<LoadMsg>,
    cancel: &AtomicBool,
) -> Result<Disc, String> {
    let mut disc = Disc::open(source)?;
    let _ = tx.send(LoadMsg::Progress(0.8, tr!("DVD wird analysiert …", "Analysing DVD …").into()));
    // Die Analyse erkennt den Kopierschutz selbst; ein eigener Durchgang vorher würde die
    // DVD nur ein zweites Mal abfahren.
    let tx2 = tx.clone();
    let mut cb = |f: f32, t: &str| -> bool {
        let _ = tx2.send(LoadMsg::Progress(0.8 + f * 0.2, t.to_string()));
        !cancel.load(Ordering::Relaxed)
    };
    let scrambled = disc.analyse(false, &mut cb)?;
    if scrambled {
        return Err(copy_protected().into());
    }
    Ok(disc)
}

fn copy_protected() -> &'static str {
    tr!("Diese DVD ist kopiergeschützt (CSS). Das Programm verarbeitet bewusst nur ungeschützte Inhalte, etwa selbst erstellte DVDs oder eigene VIDEO_TS-Ordner.", "This DVD is copy-protected (CSS). The program deliberately processes only unprotected content, such as self-made DVDs or your own VIDEO_TS folders.")
}


impl App {
    /// Dauerhafte Schleifen in den Vorschaubildern: eingeschaltet und die Quelle liegt
    /// nicht auf einer DVD im Laufwerk (dort nur beim Überfahren mit der Maus).
    pub(super) fn thumb_anim_active(&mut self) -> bool {
        if !self.prefs.thumb_anim {
            return false;
        }
        let Some(origin) = self.disc.as_ref().map(|d| d.source.origin.clone()) else { return false };
        if self.optical.as_ref().is_none_or(|(p, _)| *p != origin) {
            let opt = discslim::dvd::source::is_optical(&origin);
            self.optical = Some((origin, opt));
        }
        !self.optical.as_ref().is_some_and(|(_, opt)| *opt)
    }
}

impl eframe::App for App {
    /// Entwicklerzustand „coverdbl“: Doppelklick auf den Knopf des Helligkeitsreglers im
    /// Cover-Dialog (linkes Ende der Schiene; mit DISCSLIM_TONE=-50,… steht der Knopf dort).
    #[cfg(debug_assertions)]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // „undokeys“: Schnitt, Name und Reihenfolge ändern, dann per Tastatur zurück und vor
        if self.dev_state.as_deref() == Some("undokeys") {
            let key = match self.frames {
                60 | 70 | 80 => Some(egui::Key::Z),
                90 | 100 => Some(egui::Key::Y),
                _ => None,
            };
            if let Some(key) = key {
                let modifiers = egui::Modifiers::COMMAND | egui::Modifiers::CTRL;
                raw.events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
            }
            return;
        }
        if self.dev_state.as_deref() != Some("coverdbl") {
            return;
        }
        let _ = ctx;
        let Some(rail) = cover::dev_tone_rail() else { return };
        let pos = egui::pos2(rail.left() + rail.height() / 2.0, rail.center().y);
        let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        match self.frames {
            60 => raw.events.push(egui::Event::PointerMoved(pos)),
            61 | 63 => raw.events.push(button(true)),
            62 | 64 => raw.events.push(button(false)),
            _ => {}
        }
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.pump_loader(ctx);
        self.pump_job(ctx);
        // Die geöffnete Projektdatei gegen Löschen sperren; folgt Laden, Speichern unter, Schließen.
        if self.project_lock.as_ref().map(|l| &l.0) != self.project_path.as_ref() {
            self.project_lock = self.project_path.clone().map(|p| {
                let f = discslim::dvd::source::lock_file(&p);
                (p, f)
            });
        }
        self.handle_dropped(ctx);
        self.handle_shortcuts(ctx);
        if self.queue.is_running() {
            // Fortschritt der Warteschlange sichtbar halten
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if self.notice.as_ref().is_some_and(|n| n.1.elapsed().as_secs() >= 4) {
            self.notice = None;
        }
        self.logic_screenshot(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let p = self.pal;
        let page = egui::Frame::new().fill(p.bg).inner_margin(Margin::same(0));
        if let Some(t) = self.thumbs.as_mut() {
            t.pump(&ctx);
        }
        if let Some(l) = self.hover_loop.as_mut() {
            l.seen_this_frame = false;
        }
        for l in self.anim_loops.values_mut() {
            l.seen_this_frame = false;
        }
        egui::CentralPanel::default().frame(page).show(ui, |ui| {
            self.view_topbar(ui, &ctx);
            if self.disc.is_some() {
                self.view_workspace(ui, &ctx);
            } else {
                self.view_start(ui, &ctx);
            }
        });
        self.view_dialogs(&ctx);
        self.track_history(&ctx);
        self.pump_recovery(&ctx);
        self.pump_preview(&ctx);
        // Schleife nur, solange die Maus über dem Vorschaubild steht
        if self.hover_loop.as_ref().is_some_and(|l| !l.seen_this_frame) {
            self.hover_loop = None;
        }
        if let Some(l) = self.hover_loop.as_mut() {
            l.pump(&ctx);
        }
        // Dauerschleifen nur für sichtbare Einträge; was nicht gezeichnet wurde, endet
        self.anim_loops.retain(|_, l| l.seen_this_frame);
        for l in self.anim_loops.values_mut() {
            l.pump(&ctx);
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.recovery.drop_own();
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.screenshot.is_some() {
            return;
        }
        let flag = |b: bool| if b { "1".to_string() } else { "0".to_string() };
        storage.set_string("dark", flag(self.prefs.dark));
        storage.set_string("lang", self.prefs.lang.clone());
        storage.set_string("only_lang", flag(self.prefs.only_lang));
        storage.set_string("deep", flag(self.prefs.deep_default));
        storage.set_string("autoplay", flag(self.prefs.autoplay));
        storage.set_string("thumb_anim", flag(self.prefs.thumb_anim));
        storage.set_string("live_preview", flag(self.prefs.live_preview));
        storage.set_string("timeline_open", flag(self.prefs.timeline_open));
        storage.set_string("timeline_wave", flag(self.prefs.timeline_wave));
        for (i, key) in ["ext_upper_vob", "ext_upper_mpg", "ext_upper_mkv"].iter().enumerate() {
            storage.set_string(key, flag(self.prefs.ext.upper[i]));
        }
        storage.set_string("ext_mpeg_long", flag(self.prefs.ext.mpeg_long));
        storage.set_string("thumb_loop_secs", self.prefs.thumb_loop_secs.to_string());
        storage.set_string("chapter_gap_ms", self.prefs.chapter_gap_ms.to_string());
        // Die kleine Zielgröße der Beispiel-DVD nicht als Vorgabe behalten
        let (kind, mb) = self.target_before_sample.unwrap_or((self.prefs.target_kind, self.prefs.custom_mb));
        storage.set_string("custom_mb", mb.to_string());
        storage.set_string(
            "backup_kind",
            match self.prefs.backup_kind {
                OutputKind::Folder => "folder",
                OutputKind::Vob => "vob",
                OutputKind::Mpeg => "mpeg",
                OutputKind::Mkv => "mkv",
                OutputKind::Burn => "burn",
                OutputKind::Iso => "iso",
            }
            .into(),
        );
        storage.set_string("folder_dir", self.prefs.folder_dir.clone());
        storage.set_string("jump_secs", self.prefs.jump_secs.to_string());
        storage.set_string("chapter_every_min", self.prefs.chapter_every_min.to_string());
        storage.set_string("batch_kind", if self.prefs.batch_kind == OutputKind::Folder { "folder" } else { "iso" }.into());
        storage.set_string("ui_lang", discslim::i18n::lang().code().into());
        storage.set_string("load_dir", self.prefs.load_dir.clone());
        storage.set_string("save_dir", self.prefs.save_dir.clone());
        storage.set_string("project_dir", self.prefs.project_dir.clone());
        storage.set_string("recent_projects", self.recent.to_text());
        storage.set_string("file_dir", self.prefs.file_dir.clone());
        storage.set_string("file_suffix", self.prefs.file_suffix.clone());
        storage.set_string("file_template", self.prefs.file_template.clone());
        let p = &self.prefs;
        for (key, v) in [
            ("no_split", p.no_split),
            ("remove_puo", self.plan.remove_puo),
            ("region_free", self.plan.region_free),
            ("vob_keep_target", p.vob_keep_target),
            ("file_suffix_on", p.file_suffix_on),
            ("compressed", self.preview.compressed),
            ("cut_view", self.preview.cut_view),
            ("cut_exact", p.cut_exact),
            ("declick", p.declick),
            ("verify", p.verify),
            ("sheet", p.sheet),
        ] {
            storage.set_string(key, flag(v));
        }
        storage.set_string("sheet_secs", p.sheet_secs.to_string());
        storage.set_string(
            "target",
            match kind {
                TargetKind::Dvd5 => "5",
                TargetKind::Dvd9 => "9",
                TargetKind::Custom => "c",
                TargetKind::Unlimited => "u",
            }
            .into(),
        );
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c: Color32 = self.pal.bg;
        egui::Rgba::from(c).to_array()
    }
}

