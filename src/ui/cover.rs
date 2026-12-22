//! „Cover-Scan zerlegen“: zeigt einen oder mehrere Scans mit je einem Rahmen für Rück- und
//! Vorderseite. Die Rahmen kommen aus der Erkennung (Drehung, Rand, Rücken) und lassen sich
//! an Kanten und Ecken in der Größe ändern oder als Ganzes verschieben. Bei mehreren Scans
//! wird vor- und zurückgeblättert; jeder Scan lässt sich zum Zerlegen markieren. „Speichern“
//! zerlegt alle markierten Scans im Hintergrund – angesehene mit ihren Rahmen, die übrigen
//! mit der automatischen Erkennung – zu „Name_a.jpg“ (vorn) und „Name_b.jpg“ (hinten).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, TextureOptions, Vec2};
use egui_phosphor::regular as ic;

use discslim::engine::cover::{output_paths, save, CoverLayout, CoverRects, CoverScan, Pose, Tone, OUT_WIDTH, TILT_MAX};

use super::dialogs::modal;
use super::style::{check, primary_button, semibold, soft_button};
use super::App;

type Saved = Result<(PathBuf, PathBuf), String>;

/// Kleinste Rahmenseite (Anteil von Breite bzw. Höhe)
const MIN_SIDE: f32 = 0.02;
/// Fangbereich für Kanten und Ecken in Bildschirmpunkten
const GRAB: f32 = 7.0;

/// Was aus einem Scan geworden ist.
enum Outcome {
    Saved,
    Failed(String),
}

/// Ein gewählter Scan.
struct Entry {
    path: PathBuf,
    /// Ergebnis der Erkennung (nach dem ersten Ansehen)
    layout: Option<CoverLayout>,
    /// Von Hand gesetzte Rahmen (gelten für `layout.pose`)
    manual: Option<CoverRects>,
    /// Wird beim Speichern zerlegt
    marked: bool,
    /// Helligkeit und Kontrast (die Automatik gilt für alle Scans)
    tone: Tone,
    outcome: Option<Outcome>,
}

impl Entry {
    fn rects(&self, remove_spine: bool) -> Option<CoverRects> {
        self.manual.or_else(|| self.layout.map(|l| l.rects(remove_spine)))
    }
}

/// Gezogener Rahmen: 0 hinten, 1 vorn; Kanten als Bits (1 links, 2 oben, 4 rechts, 8 unten),
/// 0 = ganzen Rahmen verschieben.
#[derive(Clone, Copy)]
struct Drag {
    which: usize,
    edges: u8,
    start: CoverRects,
    from: Pos2,
}

/// Der angezeigte Scan.
struct View {
    load: Option<Receiver<Result<CoverScan, String>>>,
    scan: Option<Arc<CoverScan>>,
    /// Vorschaubild und wofür es gilt: Drehung, Bildverbesserung, Schwarz-/Weißpunkt
    tex: Option<((Pose, Tone, (u8, u8)), egui::TextureHandle)>,
    /// Schwarz-/Weißpunkt der Automatik und wofür er gilt: Drehung und Rahmen
    levels: Option<(Pose, CoverRects, (u8, u8))>,
    /// Hilfslinien über dem Bild, solange an der Neigung gezogen wird
    grid: bool,
    drag: Option<Drag>,
    error: Option<String>,
}

impl View {
    fn start(ctx: &egui::Context, path: &Path) -> Self {
        let (tx, rx) = channel();
        let (p2, ctx2) = (path.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(CoverScan::load(&p2));
            ctx2.request_repaint();
        });
        Self { load: Some(rx), scan: None, tex: None, levels: None, grid: false, drag: None, error: None }
    }
}

/// Speichern im Hintergrund.
struct Batch {
    rx: Receiver<(usize, Saved)>,
    cancel: Arc<AtomicBool>,
    total: usize,
    got: usize,
    /// Index des Scans, der gerade bearbeitet wird
    now: Option<usize>,
}

pub(super) struct CoverDialog {
    files: Vec<Entry>,
    index: usize,
    view: View,
    remove_spine: bool,
    /// Automatische Bildverbesserung für alle Scans
    auto_tone: bool,
    batch: Option<Batch>,
    /// Speichern beendet: Übersicht zeigen
    finished: bool,
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

fn get(r: &CoverRects, which: usize) -> [f32; 4] {
    if which == 0 {
        r.back
    } else {
        r.front
    }
}

fn set(r: &mut CoverRects, which: usize, v: [f32; 4]) {
    if which == 0 {
        r.back = v;
    } else {
        r.front = v;
    }
}

/// Rahmen nach dem Ziehen um (`dx`, `dy`) (Anteile).
fn dragged(r: [f32; 4], edges: u8, dx: f32, dy: f32) -> [f32; 4] {
    let [mut l, mut t, mut rr, mut b] = r;
    if edges == 0 {
        let dx = dx.clamp(-l, 1.0 - rr);
        let dy = dy.clamp(-t, 1.0 - b);
        return [l + dx, t + dy, rr + dx, b + dy];
    }
    if edges & 1 != 0 {
        l = (l + dx).clamp(0.0, rr - MIN_SIDE);
    }
    if edges & 4 != 0 {
        rr = (rr + dx).clamp(l + MIN_SIDE, 1.0);
    }
    if edges & 2 != 0 {
        t = (t + dy).clamp(0.0, b - MIN_SIDE);
    }
    if edges & 8 != 0 {
        b = (b + dy).clamp(t + MIN_SIDE, 1.0);
    }
    [l, t, rr, b]
}

/// Was unter dem Mauszeiger liegt: (Rahmen, Kanten). Kanten gehen vor dem Verschieben,
/// bei gemeinsamen Kanten gewinnt der Rahmen, in dem der Zeiger steht.
fn hit(screen: [Rect; 2], pos: Pos2) -> Option<(usize, u8)> {
    let mut best: Option<(u8, usize, u8)> = None;
    for (i, r) in screen.iter().enumerate() {
        if !r.expand(GRAB).contains(pos) {
            continue;
        }
        let near = |a: f32, b: f32| (a - b).abs() < GRAB;
        let mut e = 0u8;
        if near(pos.x, r.left()) {
            e |= 1;
        }
        if near(pos.y, r.top()) {
            e |= 2;
        }
        if near(pos.x, r.right()) {
            e |= 4;
        }
        if near(pos.y, r.bottom()) {
            e |= 8;
        }
        // Sehr schmale Rahmen: nur die nähere Kante
        if e & 5 == 5 {
            e &= if (pos.x - r.left()).abs() <= (pos.x - r.right()).abs() { !4 } else { !1 };
        }
        if e & 10 == 10 {
            e &= if (pos.y - r.top()).abs() <= (pos.y - r.bottom()).abs() { !8 } else { !2 };
        }
        let inside = r.contains(pos);
        let score = match (e != 0, inside) {
            (true, true) => 3,
            (true, false) => 2,
            (false, true) => 1,
            _ => 0,
        };
        if score > 0 && best.is_none_or(|b| score > b.0) {
            best = Some((score, i, e));
        }
    }
    best.map(|(_, i, e)| (i, e))
}

/// Für den Test: Lage der Schiene des ersten Prozentreglers (Helligkeit) im letzten Bild.
#[cfg(debug_assertions)]
static DEV_TONE_RAIL: std::sync::Mutex<Option<(u64, Rect)>> = std::sync::Mutex::new(None);

#[cfg(debug_assertions)]
pub(super) fn dev_tone_rail() -> Option<Rect> {
    DEV_TONE_RAIL.lock().unwrap().map(|(_, r)| r)
}

/// Regler für die Bildverbesserung; ein Doppelklick auf den Knopf (oder die Schiene) setzt ihn
/// auf 0 zurück (ein Doppelklick ins Zahlenfeld bleibt zum Eintippen). Der Regler von egui
/// meldet selbst keine Klicks, nur Ziehen; deshalb wird der Doppelklick direkt abgefragt.
fn tone_slider<T: egui::emath::Numeric>(ui: &mut egui::Ui, value: &mut T, range: std::ops::RangeInclusive<T>, suffix: &str, decimals: usize) -> egui::Response {
    let slider = egui::Slider::new(value, range)
        .suffix(suffix)
        .fixed_decimals(decimals)
        .custom_formatter(move |v, _| discslim::i18n::decimal(format!("{v:.decimals$}")))
        .custom_parser(|s| s.replace(',', ".").trim().trim_end_matches(['%', '°']).trim().parse().ok());
    let mut resp = ui.add(slider);
    let rail = Rect::from_min_max(resp.rect.min, egui::pos2(resp.rect.left() + ui.spacing().slider_width + 4.0, resp.rect.bottom()));
    // Für den Test: Lage des ersten Reglers (Helligkeit) merken
    #[cfg(debug_assertions)]
    if suffix == " %" {
        let pass = ui.ctx().cumulative_pass_nr();
        let mut g = DEV_TONE_RAIL.lock().unwrap();
        if g.is_none_or(|(p, _)| p != pass) {
            *g = Some((pass, rail));
        }
    }
    let double = ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary) && i.pointer.interact_pos().is_some_and(|p| rail.contains(p)));
    if double {
        *value = T::from_f64(0.0);
        resp.mark_changed();
    }
    resp.on_hover_text(tr!("Doppelklick: zurück auf 0", "Double-click: back to 0"))
}

fn cursor_for(edges: u8) -> CursorIcon {
    match edges {
        0 => CursorIcon::Move,
        1 | 4 => CursorIcon::ResizeHorizontal,
        2 | 8 => CursorIcon::ResizeVertical,
        3 | 12 => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}

impl CoverDialog {
    fn multi(&self) -> bool {
        self.files.len() > 1
    }

    fn go(&mut self, ctx: &egui::Context, index: usize) {
        if index < self.files.len() && index != self.index {
            self.index = index;
            self.view = View::start(ctx, &self.files[index].path);
        }
    }

    /// Alle markierten Scans im Hintergrund zerlegen.
    fn start_batch(&mut self, ctx: &egui::Context) {
        // (Index, Pfad, schon geladener Scan, Drehung und Rahmen – sonst automatisch)
        type Job = (usize, PathBuf, Option<Arc<CoverScan>>, Option<(Pose, CoverRects)>, Tone);
        let jobs: Vec<Job> = self
            .files
            .iter()
            .enumerate()
            .filter(|(_, e)| e.marked)
            .map(|(i, e)| {
                let scan = if i == self.index { self.view.scan.clone() } else { None };
                let preset = e.layout.zip(e.rects(self.remove_spine)).map(|(l, r)| (l.pose, r));
                (i, e.path.clone(), scan, preset, Tone { auto: self.auto_tone, ..e.tone })
            })
            .collect();
        for e in &mut self.files {
            if e.marked {
                e.outcome = None;
            }
        }
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (c2, ctx2, spine) = (cancel.clone(), ctx.clone(), self.remove_spine);
        let total = jobs.len();
        std::thread::spawn(move || {
            for (i, path, scan, preset, tone) in jobs {
                if c2.load(Ordering::Relaxed) {
                    break;
                }
                let scan = match scan {
                    Some(s) => Ok(s),
                    None => CoverScan::load(&path).map(Arc::new),
                };
                let r = scan.and_then(|s| {
                    let (pose, rects) = preset.unwrap_or_else(|| {
                        let l = s.detect();
                        (l.pose, l.rects(spine))
                    });
                    save(&s, pose, &rects, tone, &path)
                });
                if tx.send((i, r)).is_err() {
                    break;
                }
                ctx2.request_repaint();
            }
        });
        let now = self.files.iter().position(|e| e.marked);
        self.batch = Some(Batch { rx, cancel, total, got: 0, now });
    }
}

impl App {
    /// Fragt nach einem oder mehreren Scans und öffnet sie.
    pub(super) fn open_cover_split(&mut self, ctx: &egui::Context, remove_spine: bool) {
        let Some(files) = self
            .load_dialog(tr!("Cover-Scans zerlegen", "Split cover scans"))
            .add_filter(tr!("Bild", "Image"), &["jpg", "jpeg", "png"])
            .pick_files()
            .filter(|f| !f.is_empty())
        else {
            return;
        };
        self.note_load(&files[0]);
        self.start_cover_split(ctx, files, remove_spine);
    }

    /// Entwicklerzustand: markierte Scans speichern.
    #[cfg(debug_assertions)]
    pub(super) fn dev_cover_batch(&mut self, ctx: &egui::Context) {
        if let Some(d) = &mut self.cover {
            d.start_batch(ctx);
        }
    }

    /// Entwicklerzustand: zu einem Scan blättern und optional die Markierung entfernen.
    #[cfg(debug_assertions)]
    pub(super) fn dev_cover_goto(&mut self, ctx: &egui::Context, index: usize, unmark: bool) {
        if let Some(d) = &mut self.cover {
            d.go(ctx, index);
            if let Some(e) = d.files.get_mut(index) {
                e.marked = !unmark;
            }
        }
    }

    /// Entwicklerzustand: Bildverbesserung für den angezeigten Scan (Automatik für alle).
    #[cfg(debug_assertions)]
    pub(super) fn dev_cover_tone(&mut self, tone: Tone) {
        if let Some(d) = &mut self.cover {
            d.files[d.index].tone = Tone { auto: false, ..tone };
            d.auto_tone = tone.auto;
        }
    }

    pub(super) fn start_cover_split(&mut self, ctx: &egui::Context, files: Vec<PathBuf>, remove_spine: bool) {
        let Some(first) = files.first() else { return };
        let view = View::start(ctx, first);
        let files = files.into_iter().map(|path| Entry { path, layout: None, manual: None, marked: true, tone: Tone::default(), outcome: None }).collect();
        self.cover = Some(CoverDialog { files, index: 0, view, remove_spine, auto_tone: false, batch: None, finished: false });
    }

    pub(super) fn dialog_cover(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.cover.take() else { return };
        if let Some(rx) = &dlg.view.load {
            if let Ok(r) = rx.try_recv() {
                dlg.view.load = None;
                match r {
                    Ok(scan) => {
                        let e = &mut dlg.files[dlg.index];
                        if e.layout.is_none() {
                            e.layout = Some(scan.detect());
                        }
                        dlg.view.scan = Some(Arc::new(scan));
                    }
                    Err(e) => dlg.view.error = Some(e),
                }
            }
        }
        if let Some(b) = &mut dlg.batch {
            let mut ended = false;
            loop {
                match b.rx.try_recv() {
                    Ok((i, r)) => {
                        b.got += 1;
                        dlg.files[i].outcome = Some(match r {
                            Ok(_) => Outcome::Saved,
                            Err(e) => Outcome::Failed(e),
                        });
                        b.now = dlg.files.iter().enumerate().skip(i + 1).find(|(_, e)| e.marked).map(|(k, _)| k);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        ended = true;
                        break;
                    }
                }
            }
            if ended || b.got >= b.total {
                dlg.batch = None;
                dlg.finished = true;
            }
        }
        // Vorschaubild zur aktuellen Drehung und Bildverbesserung
        let entry = &dlg.files[dlg.index];
        if let (Some(scan), Some(layout)) = (&dlg.view.scan, entry.layout) {
            let rects = entry.rects(dlg.remove_spine).unwrap_or_else(|| layout.rects(dlg.remove_spine));
            let tone = Tone { auto: dlg.auto_tone, ..entry.tone };
            let levels = if tone.auto {
                match dlg.view.levels {
                    Some((t, r, l)) if t == layout.pose && r == rects => l,
                    _ => {
                        let l = scan.auto_levels(layout.pose, &rects);
                        dlg.view.levels = Some((layout.pose, rects, l));
                        l
                    }
                }
            } else {
                (0, 255)
            };
            let key = (layout.pose, tone, levels);
            if dlg.view.tex.as_ref().is_none_or(|t| t.0 != key) {
                let mut img = scan.small_posed(layout.pose);
                tone.apply(&mut img, levels);
                let ci = egui::ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw());
                dlg.view.tex = Some((key, ctx.load_texture("cover-scan", ci, TextureOptions::LINEAR)));
            }
        }
        let p = self.pal;
        let mut close = false;
        let mut again = false;
        let mut go: Option<usize> = None;
        let mut batch = false;
        let n = dlg.files.len();
        let multi = dlg.multi();
        // Vorschau bis 1080 × 630, auf kleineren Bildschirmen entsprechend kleiner
        let screen = ctx.content_rect().size();
        let area = Vec2::new((screen.x - 120.0).clamp(480.0, 1080.0), (screen.y - 360.0).clamp(280.0, 630.0));
        modal(ctx, &p, "coverscan", area.x + 40.0, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ic::IMAGES).size(24.0).color(p.accent));
                ui.label(RichText::new(tr!("Cover-Scan zerlegen", "Split cover scan")).family(semibold()).size(20.0));
            });

            // Speichern läuft
            if let Some(b) = &dlg.batch {
                ui.label(RichText::new(trf!("{} Scans werden zerlegt …", "Splitting {} scans …", b.total)).size(13.0).color(p.muted));
                ui.add_space(10.0);
                ui.add(egui::ProgressBar::new(b.got as f32 / b.total.max(1) as f32).text(format!("{} / {}", b.got, b.total)));
                if let Some(e) = b.now.and_then(|i| dlg.files.get(i)) {
                    ui.add_space(4.0);
                    ui.label(RichText::new(file_name(&e.path)).size(12.5).color(p.muted));
                }
                ui.add_space(10.0);
                let stopping = b.cancel.load(Ordering::Relaxed);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    let label = if stopping { tr!("Wird angehalten …", "Stopping …") } else { tr!("Anhalten", "Stop") };
                    if soft_button(ui, &p, label).clicked() {
                        b.cancel.store(true, Ordering::Relaxed);
                    }
                });
                return;
            }

            // Übersicht nach dem Speichern
            if dlg.finished {
                let saved = dlg.files.iter().filter(|e| matches!(e.outcome, Some(Outcome::Saved))).count();
                let marked = dlg.files.iter().filter(|e| e.marked).count();
                ui.label(RichText::new(trf!("{} von {} markierten Scans zerlegt", "{} of {} marked scans split", saved, marked)).size(13.0).color(p.muted));
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for e in &dlg.files {
                        let (icon, color, note) = match &e.outcome {
                            Some(Outcome::Saved) => {
                                let (a, b) = output_paths(&e.path);
                                (ic::CHECK_CIRCLE, p.good, format!("→ {}, {}", file_name(&a), file_name(&b)))
                            }
                            Some(Outcome::Failed(err)) => {
                                let short = err.strip_prefix(&format!("{}: ", e.path.display())).unwrap_or(err);
                                (ic::WARNING, p.bad, short.to_string())
                            }
                            None if e.marked => (ic::MINUS_CIRCLE, p.muted, tr!("angehalten", "stopped").to_string()),
                            None => (ic::MINUS_CIRCLE, p.muted, tr!("nicht markiert", "not marked").to_string()),
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icon).color(color));
                            ui.label(RichText::new(file_name(&e.path)).size(13.0));
                            ui.add(egui::Label::new(RichText::new(note).size(12.5).color(p.muted)).truncate());
                        });
                    }
                });
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if primary_button(ui, &p, tr!("Schließen", "Close"), true).clicked() {
                        close = true;
                    }
                    if soft_button(ui, &p, &trf!("{}  Weitere Scans …", "{}  More scans …", ic::IMAGES)).clicked() {
                        close = true;
                        again = true;
                    }
                });
                return;
            }

            let index = dlg.index;
            let path = dlg.files[index].path.clone();
            let (out_a, out_b) = output_paths(&path);
            ui.label(RichText::new(file_name(&path)).size(13.0).color(p.muted));
            ui.add_space(8.0);

            // Vorschau (oder Laden / Fehler) in fester Höhe, damit die Knöpfe beim Blättern stehen bleiben
            let scan = dlg.view.scan.clone();
            let entry = &mut dlg.files[index];
            match (&dlg.view.error, &scan, entry.layout, &dlg.view.tex) {
                (Some(err), ..) => {
                    let (rect, _) = ui.allocate_exact_size(area, Sense::hover());
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, format!("{}  {}", ic::WARNING, err), FontId::proportional(13.0), p.bad);
                }
                (None, Some(scan), Some(layout), Some((_, tex))) => {
                    let size = tex.size_vec2();
                    let scale = (area.x / size.x).min(area.y / size.y);
                    let (outer, _) = ui.allocate_exact_size(Vec2::new(area.x, size.y * scale), Sense::hover());
                    let rect = Rect::from_center_size(outer.center(), size * scale);
                    // Etwas größer als das Bild, damit Kanten am Bildrand auch von außen zu fassen sind
                    let resp = ui.interact(rect.expand(GRAB), ui.scope_id().with("cover-frames"), Sense::click_and_drag());
                    let painter = ui.painter_at(outer);
                    let mut rects = entry.rects(dlg.remove_spine).unwrap_or_else(|| layout.rects(dlg.remove_spine));
                    let to_screen = |r: [f32; 4]| Rect::from_min_max(rect.lerp_inside(Vec2::new(r[0], r[1])), rect.lerp_inside(Vec2::new(r[2], r[3])));

                    // Rahmen ziehen
                    let screen = [to_screen(rects.back), to_screen(rects.front)];
                    let under = resp.hover_pos().and_then(|pos| hit(screen, pos));
                    if resp.drag_started() {
                        // Maßgeblich ist, wo die Taste gedrückt wurde: egui meldet das Ziehen erst
                        // nach ein paar Pixeln Bewegung, dann wäre der Zeiger schon von der Kante weg.
                        let origin = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos());
                        if let Some((pos, (which, edges))) = origin.and_then(|pos| hit(screen, pos).map(|h| (pos, h))) {
                            dlg.view.drag = Some(Drag { which, edges, start: rects, from: pos });
                        }
                    }
                    if let (Some(d), Some(pos)) = (dlg.view.drag, resp.interact_pointer_pos()) {
                        let delta = pos - d.from;
                        let mut r = d.start;
                        set(&mut r, d.which, dragged(get(&d.start, d.which), d.edges, delta.x / rect.width(), delta.y / rect.height()));
                        if r != rects {
                            rects = r;
                            entry.manual = Some(r);
                        }
                    }
                    if resp.drag_stopped() {
                        dlg.view.drag = None;
                    }
                    let active = dlg.view.drag.map(|d| (d.which, d.edges)).or(under);
                    if let Some((_, edges)) = active {
                        ui.ctx().set_cursor_icon(cursor_for(edges));
                    }

                    // Bild abgedunkelt, die Rahmen hell
                    let uv = |r: [f32; 4]| Rect::from_min_max(egui::pos2(r[0], r[1]), egui::pos2(r[2], r[3]));
                    painter.image(tex.id(), rect, uv([0.0, 0.0, 1.0, 1.0]), Color32::WHITE);
                    painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(160));
                    let (fw, fh) = scan.turned_size(layout.pose.turn);
                    let grid = dlg.view.grid;
                    for (which, r, out) in [(0usize, rects.back, &out_b), (1, rects.front, &out_a)] {
                        let s = to_screen(r);
                        painter.image(tex.id(), s, uv(r), Color32::WHITE);
                        let hot = active.is_some_and(|a| a.0 == which);
                        let color = if which == 1 { p.accent } else { p.good };
                        painter.rect_stroke(s, CornerRadius::ZERO, Stroke::new(if hot { 2.5 } else { 1.5 }, color), egui::StrokeKind::Inside);
                        for c in [s.left_top(), s.right_top(), s.left_bottom(), s.right_bottom(), s.center_top(), s.center_bottom(), s.left_center(), s.right_center()] {
                            painter.rect_filled(Rect::from_center_size(c, Vec2::splat(7.0)), CornerRadius::same(1), color);
                        }
                        let (rw, rh) = ((r[2] - r[0]) * fw as f32, (r[3] - r[1]) * fh as f32);
                        let out_h = (OUT_WIDTH as f32 * rh / rw.max(1.0)).round();
                        let label = if which == 1 { tr!("Vorderseite", "Front") } else { tr!("Rückseite", "Back") };
                        let text = format!("{label} → {}  ·  {OUT_WIDTH} × {out_h}", file_name(out));
                        let galley = painter.layout_no_wrap(text, FontId::proportional(12.5), Color32::WHITE);
                        let at = egui::pos2(s.center().x, s.top() + 18.0);
                        let tr_ = Rect::from_center_size(at, galley.size() + Vec2::new(12.0, 6.0));
                        painter.rect_filled(tr_, CornerRadius::same(4), Color32::from_black_alpha(180));
                        painter.galley(tr_.min + Vec2::new(6.0, 3.0), galley, Color32::WHITE);
                    }
                    if grid {
                        let line = Stroke::new(1.0, Color32::from_white_alpha(110));
                        for k in 1..12 {
                            painter.vline(rect.left() + rect.width() * k as f32 / 12.0, rect.y_range(), line);
                        }
                        for k in 1..8 {
                            painter.hline(rect.x_range(), rect.top() + rect.height() * k as f32 / 8.0, line);
                        }
                    }
                }
                _ => {
                    let (rect, _) = ui.allocate_exact_size(area, Sense::hover());
                    ui.painter().text(rect.center(), Align2::CENTER_CENTER, tr!("Scan wird geladen …", "Loading scan …"), FontId::proportional(13.0), p.muted);
                }
            }

            // Blättern, Markieren, Rücken
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if multi {
                    if soft_button(ui, &p, ic::CARET_LEFT).on_hover_text(tr!("Vorheriger Scan", "Previous scan")).clicked() && index > 0 {
                        go = Some(index - 1);
                    }
                    ui.label(RichText::new(format!("{} / {}", index + 1, n)).size(13.0));
                    if soft_button(ui, &p, ic::CARET_RIGHT).on_hover_text(tr!("Nächster Scan", "Next scan")).clicked() && index + 1 < n {
                        go = Some(index + 1);
                    }
                    ui.add_space(12.0);
                    let mut on = dlg.files[index].marked;
                    if check(ui, &p, &mut on, tr!("Diesen Scan zerlegen", "Split this scan")) {
                        dlg.files[index].marked = on;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut on = dlg.remove_spine;
                    if check(ui, &p, &mut on, tr!("Rücken entfernen", "Remove spine")) {
                        dlg.remove_spine = on;
                        // Die Rahmen des angezeigten Scans folgen der Einstellung
                        dlg.files[index].manual = None;
                    }
                });
            });

            // Helligkeit, Kontrast, Automatik; Farbton, Sättigung
            ui.add_space(6.0);
            let before = (dlg.files[index].tone, dlg.auto_tone);
            let label = |ui: &mut egui::Ui, icon: &str, text: &str| {
                ui.add_sized([112.0, 22.0], egui::Label::new(RichText::new(format!("{icon}  {text}")).size(13.0)));
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().slider_width = 150.0;
                // Feste Breite der Zahlenfelder, damit nichts rechts daneben beim Ziehen wandert
                ui.spacing_mut().interact_size.x = 64.0;
                let tone = &mut dlg.files[index].tone;
                label(ui, ic::SUN, tr!("Helligkeit", "Brightness"));
                tone_slider(ui, &mut tone.brightness, -50..=50, " %", 0);
                ui.add_space(12.0);
                label(ui, ic::CIRCLE_HALF, tr!("Kontrast", "Contrast"));
                tone_slider(ui, &mut tone.contrast, -50..=50, " %", 0);
                ui.add_space(12.0);
                let mut on = dlg.auto_tone;
                if check(ui, &p, &mut on, tr!("Automatisch verbessern", "Auto enhance")) {
                    dlg.auto_tone = on;
                }
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().slider_width = 150.0;
                // Feste Breite der Zahlenfelder, damit nichts rechts daneben beim Ziehen wandert
                ui.spacing_mut().interact_size.x = 64.0;
                let tone = &mut dlg.files[index].tone;
                label(ui, ic::PALETTE, tr!("Farbton", "Hue"));
                tone_slider(ui, &mut tone.hue, -180..=180, "°", 0);
                ui.add_space(12.0);
                label(ui, ic::DROP, tr!("Sättigung", "Saturation"));
                tone_slider(ui, &mut tone.saturation, -100..=100, " %", 0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let tone = dlg.files[index].tone;
                    let plain = tone == Tone::default();
                    if multi && !plain && soft_button(ui, &p, tr!("Für alle", "Apply to all")).on_hover_text(tr!("Helligkeit, Kontrast, Farbton und Sättigung für alle Scans übernehmen", "Use brightness, contrast, hue and saturation for all scans")).clicked() {
                        for e in &mut dlg.files {
                            e.tone = tone;
                        }
                    }
                    if !plain && soft_button(ui, &p, tr!("Zurücksetzen", "Reset")).clicked() {
                        dlg.files[index].tone = Tone::default();
                    }
                });
            });
            // Schief aufgelegte Scans gerade rücken
            if let (Some(s), Some(l)) = (dlg.view.scan.clone(), dlg.files[index].layout) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().slider_width = 150.0;
                    ui.spacing_mut().interact_size.x = 64.0;
                    label(ui, ic::ANGLE, tr!("Neigung", "Tilt"));
                    let max = f32::from(TILT_MAX) / 100.0;
                    let mut deg = f32::from(l.pose.tilt) / 100.0;
                    let resp = tone_slider(ui, &mut deg, -max..=max, "°", 2);
                    let grid = resp.dragged() || resp.is_pointer_button_down_on();
                    if grid != dlg.view.grid {
                        dlg.view.grid = grid;
                        ui.ctx().request_repaint();
                    }
                    let tilt = (deg * 100.0).round() as i16;
                    if tilt != l.pose.tilt {
                        let pose = Pose { tilt, ..l.pose };
                        // Von Hand gesetzte Rahmen bleiben, sonst folgen sie der neuen Lage
                        let e = &mut dlg.files[index];
                        e.layout = Some(if e.manual.is_some() { CoverLayout { pose, ..l } } else { s.detect_posed(pose) });
                        ui.ctx().request_repaint();
                    }
                    ui.add_space(12.0);
                    ui.label(RichText::new(tr!("Rückt einen schief aufgelegten Scan gerade. Wird automatisch erkannt.", "Straightens a scan that was placed at an angle. Detected automatically.")).size(12.5).color(p.muted));
                });
            }
            if (dlg.files[index].tone, dlg.auto_tone) != before {
                ui.ctx().request_repaint();
            }
            ui.add_space(4.0);
            let hint = if multi {
                tr!(
                    "Rahmen an Kanten und Ecken ziehen, um den Ausschnitt anzupassen, oder in der Mitte fassen und verschieben. Markierte Scans, die du nicht angesehen hast, werden mit der automatischen Erkennung zerlegt.",
                    "Drag a frame's edges or corners to adjust it, or grab its middle to move it. Marked scans you have not looked at are split using automatic detection."
                )
            } else {
                tr!(
                    "Rahmen an Kanten und Ecken ziehen, um den Ausschnitt anzupassen, oder in der Mitte fassen und verschieben.",
                    "Drag a frame's edges or corners to adjust it, or grab its middle to move it."
                )
            };
            ui.label(RichText::new(hint).size(12.5).color(p.muted));
            let marked: Vec<&Entry> = dlg.files.iter().filter(|e| e.marked).collect();
            let existing = marked
                .iter()
                .filter(|e| {
                    let (a, b) = output_paths(&e.path);
                    a.exists() || b.exists()
                })
                .count();
            if existing > 0 {
                ui.add_space(4.0);
                let text = if multi && existing == 1 {
                    trf!("{}  Bei einem markierten Scan gibt es die Zieldateien schon; sie werden überschrieben.", "{}  One marked scan already has target files; they will be overwritten.", ic::WARNING)
                } else if multi {
                    trf!("{}  Bei {} markierten Scans gibt es die Zieldateien schon; sie werden überschrieben.", "{}  {} marked scans already have target files; they will be overwritten.", ic::WARNING, existing)
                } else {
                    trf!("{}  {} / {} gibt es schon und wird überschrieben.", "{}  {} / {} already exists and will be overwritten.", ic::WARNING, file_name(&out_a), file_name(&out_b))
                };
                ui.label(RichText::new(text).size(12.5).color(p.warn));
            }
            let count = marked.len();
            ui.add_space(10.0);
            let ready = dlg.view.scan.is_some();
            ui.horizontal(|ui| {
                if soft_button(ui, &p, &trf!("{}  Um 180° drehen", "{}  Turn by 180°", ic::ARROW_CLOCKWISE)).clicked() && ready {
                    if let (Some(s), Some(l)) = (&dlg.view.scan, dlg.files[index].layout) {
                        dlg.files[index].layout = Some(s.detect_turned(l.pose.turn + 2));
                        dlg.files[index].manual = None;
                    }
                }
                if soft_button(ui, &p, &trf!("{}  Neu erkennen", "{}  Detect again", ic::ARROWS_CLOCKWISE)).clicked() && ready {
                    if let (Some(s), Some(l)) = (&dlg.view.scan, dlg.files[index].layout) {
                        dlg.files[index].layout = Some(s.detect_turned(l.pose.turn));
                        dlg.files[index].manual = None;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if multi { trf!("{} Scans zerlegen", "Split {} scans", count) } else { tr!("Speichern", "Save").to_string() };
                    let can = count > 0 && (multi || ready);
                    if primary_button(ui, &p, &label, can).clicked() && can {
                        batch = true;
                    }
                    if soft_button(ui, &p, tr!("Abbrechen", "Cancel")).clicked() {
                        close = true;
                    }
                });
            });
        });
        if let Some(i) = go {
            dlg.go(ctx, i);
        }
        if batch {
            dlg.start_batch(ctx);
        }
        let remove_spine = dlg.remove_spine;
        if !close {
            self.cover = Some(dlg);
        }
        if again {
            self.open_cover_split(ctx, remove_spine);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_resize_and_middle_moves() {
        let r = [0.1, 0.1, 0.5, 0.9];
        // Rechte Kante nach rechts, untere nach oben
        let d = dragged(r, 4 | 8, 0.2, -0.1);
        assert!(d.iter().zip([0.1, 0.1, 0.7, 0.8]).all(|(a, b)| (a - b).abs() < 1e-6), "{d:?}");
        // Linke Kante nicht über die rechte hinaus
        let l = dragged(r, 1, 0.9, 0.0);
        assert!((l[0] - (0.5 - MIN_SIDE)).abs() < 1e-6, "{l:?}");
        // Verschieben bleibt im Bild und behält die Größe
        let m = dragged(r, 0, 0.8, 0.0);
        assert!((m[2] - 1.0).abs() < 1e-6 && (m[0] - 0.6).abs() < 1e-6, "{m:?}");
    }

    #[test]
    fn hit_prefers_edges_of_the_frame_under_the_pointer() {
        let back = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 200.0));
        let front = Rect::from_min_max(egui::pos2(100.0, 0.0), egui::pos2(200.0, 200.0));
        // Gemeinsame Kante: links davon gehört sie zur Rückseite, rechts zur Vorderseite
        assert_eq!(hit([back, front], egui::pos2(98.0, 100.0)), Some((0, 4)));
        assert_eq!(hit([back, front], egui::pos2(102.0, 100.0)), Some((1, 1)));
        // Ecke
        assert_eq!(hit([back, front], egui::pos2(197.0, 198.0)), Some((1, 4 | 8)));
        // Mitte: verschieben; weit weg: nichts
        assert_eq!(hit([back, front], egui::pos2(50.0, 100.0)), Some((0, 0)));
        assert_eq!(hit([back, front], egui::pos2(300.0, 100.0)), None);
    }
}
