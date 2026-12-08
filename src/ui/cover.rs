//! „Cover-Scan zerlegen“: lädt Scans im Hintergrund, zeigt je Scan den Vorschlag (Drehung,
//! Rand, Rücken) und speichert Vorder- und Rückseite als „Name_a.jpg“ / „Name_b.jpg“.
//! Bei mehreren Scans geht es nach dem Speichern zum nächsten; die übrigen lassen sich
//! auch in einem Rutsch mit der automatischen Erkennung speichern.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke, TextureOptions, Vec2};
use egui_phosphor::regular as ic;

use discslim::engine::cover::{output_paths, save, CoverLayout, CoverScan, OUT_WIDTH};

use super::dialogs::modal;
use super::style::{check, primary_button, semibold, soft_button};
use super::App;

type Saved = Result<(PathBuf, PathBuf), String>;

/// Was aus einem Scan geworden ist.
enum Outcome {
    Saved,
    Skipped,
    Failed(String),
}

/// Der gerade angezeigte Scan.
struct Current {
    load: Option<Receiver<Result<CoverScan, String>>>,
    scan: Option<Arc<CoverScan>>,
    layout: Option<CoverLayout>,
    /// Vorschaubild und die Drehung, für die es gilt
    tex: Option<(u8, egui::TextureHandle)>,
    /// Gezogene Rückenkante: 0 links, 1 rechts
    drag: Option<u8>,
    saving: Option<Receiver<Saved>>,
    result: Option<Saved>,
    error: Option<String>,
}

impl Current {
    fn empty() -> Self {
        Self { load: None, scan: None, layout: None, tex: None, drag: None, saving: None, result: None, error: None }
    }

    fn start(ctx: &egui::Context, path: &Path) -> Self {
        let (tx, rx) = channel();
        let (p2, ctx2) = (path.to_path_buf(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(CoverScan::load(&p2));
            ctx2.request_repaint();
        });
        Self { load: Some(rx), scan: None, layout: None, tex: None, drag: None, saving: None, result: None, error: None }
    }
}

/// Automatisches Speichern der übrigen Scans im Hintergrund.
struct Batch {
    rx: Receiver<(usize, Saved)>,
    cancel: Arc<AtomicBool>,
    /// Anzahl der Scans in diesem Durchlauf
    total: usize,
    got: usize,
}

pub(super) struct CoverDialog {
    files: Vec<PathBuf>,
    /// Index des angezeigten Scans; `files.len()` = alle erledigt
    index: usize,
    cur: Current,
    /// Ergebnis je Scan (gleiche Reihenfolge wie `files`)
    outcome: Vec<Option<Outcome>>,
    remove_spine: bool,
    batch: Option<Batch>,
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

impl CoverDialog {
    fn multi(&self) -> bool {
        self.files.len() > 1
    }

    /// Zum nächsten Scan; nach dem letzten bleibt nur die Übersicht.
    fn advance(&mut self, ctx: &egui::Context) {
        self.index += 1;
        if let Some(path) = self.files.get(self.index) {
            self.cur = Current::start(ctx, path);
        } else {
            self.cur = Current::empty();
        }
    }

    /// Den angezeigten Scan (mit den Einstellungen des Nutzers) und alle folgenden
    /// (mit automatischer Erkennung) im Hintergrund speichern.
    fn start_batch(&mut self, ctx: &egui::Context) {
        let first = match (&self.cur.scan, self.cur.layout) {
            (Some(s), Some(l)) => Some((s.clone(), l)),
            _ => None,
        };
        let jobs: Vec<(usize, PathBuf)> = (self.index..self.files.len()).map(|i| (i, self.files[i].clone())).collect();
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (c2, ctx2, spine) = (cancel.clone(), ctx.clone(), self.remove_spine);
        let total = jobs.len();
        std::thread::spawn(move || {
            let mut first = first;
            for (i, path) in jobs {
                if c2.load(Ordering::Relaxed) {
                    break;
                }
                let r = match first.take() {
                    Some((s, l)) => save(&s, &l, &path, spine),
                    None => CoverScan::load(&path).and_then(|s| save(&s, &s.detect(), &path, spine)),
                };
                if tx.send((i, r)).is_err() {
                    break;
                }
                ctx2.request_repaint();
            }
        });
        self.batch = Some(Batch { rx, cancel, total, got: 0 });
    }
}

impl App {
    /// Fragt nach einem oder mehreren Scans und öffnet sie.
    pub(super) fn open_cover_split(&mut self, ctx: &egui::Context) {
        let remove_spine = self.cover.as_ref().is_none_or(|d| d.remove_spine);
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

    /// Entwicklerzustand: „Alle speichern“ auslösen.
    #[cfg(debug_assertions)]
    pub(super) fn dev_cover_batch(&mut self, ctx: &egui::Context) {
        if let Some(d) = &mut self.cover {
            d.start_batch(ctx);
        }
    }

    pub(super) fn start_cover_split(&mut self, ctx: &egui::Context, files: Vec<PathBuf>, remove_spine: bool) {
        let Some(first) = files.first() else { return };
        let cur = Current::start(ctx, first);
        let outcome = files.iter().map(|_| None).collect();
        self.cover = Some(CoverDialog { files, index: 0, cur, outcome, remove_spine, batch: None });
    }

    pub(super) fn dialog_cover(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.cover.take() else { return };
        if let Some(rx) = &dlg.cur.load {
            if let Ok(r) = rx.try_recv() {
                dlg.cur.load = None;
                match r {
                    Ok(scan) => {
                        dlg.cur.layout = Some(scan.detect());
                        dlg.cur.scan = Some(Arc::new(scan));
                    }
                    Err(e) => dlg.cur.error = Some(e),
                }
            }
        }
        if let Some(rx) = &dlg.cur.saving {
            if let Ok(r) = rx.try_recv() {
                dlg.cur.saving = None;
                let ok = r.is_ok();
                if ok {
                    dlg.outcome[dlg.index] = Some(Outcome::Saved);
                }
                dlg.cur.result = Some(r);
                // Mehrere Scans: nach erfolgreichem Speichern gleich zum nächsten
                if ok && dlg.multi() {
                    dlg.advance(ctx);
                }
            }
        }
        if let Some(b) = &mut dlg.batch {
            let mut ended = false;
            loop {
                match b.rx.try_recv() {
                    Ok((i, r)) => {
                        b.got += 1;
                        dlg.outcome[i] = Some(match r {
                            Ok(_) => Outcome::Saved,
                            Err(e) => Outcome::Failed(e),
                        });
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
                dlg.index = dlg.files.len();
                dlg.cur = Current::empty();
            }
        }
        // Vorschaubild zur aktuellen Drehung
        if let (Some(scan), Some(l)) = (&dlg.cur.scan, dlg.cur.layout) {
            if dlg.cur.tex.as_ref().is_none_or(|t| t.0 != l.turn) {
                let img = scan.small_turned(l.turn);
                let ci = egui::ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw());
                dlg.cur.tex = Some((l.turn, ctx.load_texture("cover-scan", ci, TextureOptions::LINEAR)));
            }
        }
        let p = self.pal;
        let mut close = false;
        let mut again = false;
        let mut skip = false;
        let mut batch = false;
        let n = dlg.files.len();
        let multi = dlg.multi();
        modal(ctx, &p, "coverscan", 760.0, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ic::IMAGES).size(24.0).color(p.accent));
                ui.label(RichText::new(tr!("Cover-Scan zerlegen", "Split cover scan")).family(semibold()).size(20.0));
            });

            // Stapel läuft
            if let Some(b) = &dlg.batch {
                ui.label(RichText::new(trf!("{} Scans werden gespeichert …", "Saving {} scans …", b.total)).size(13.0).color(p.muted));
                ui.add_space(10.0);
                ui.add(egui::ProgressBar::new(b.got as f32 / b.total.max(1) as f32).text(format!("{} / {}", b.got, b.total)));
                if let Some(path) = dlg.files.get(dlg.index + b.got) {
                    ui.add_space(4.0);
                    ui.label(RichText::new(file_name(path)).size(12.5).color(p.muted));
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

            // Alle erledigt (mehrere Scans): Übersicht
            if dlg.index >= n {
                let saved = dlg.outcome.iter().filter(|o| matches!(o, Some(Outcome::Saved))).count();
                ui.label(RichText::new(trf!("{} von {} Scans gespeichert", "{} of {} scans saved", saved, n)).size(13.0).color(p.muted));
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (path, o) in dlg.files.iter().zip(&dlg.outcome) {
                        let (icon, color, note) = match o {
                            Some(Outcome::Saved) => {
                                let (a, b) = output_paths(path);
                                (ic::CHECK_CIRCLE, p.good, format!("→ {}, {}", file_name(&a), file_name(&b)))
                            }
                            Some(Outcome::Failed(e)) => {
                                let short = e.strip_prefix(&format!("{}: ", path.display())).unwrap_or(e);
                                (ic::WARNING, p.bad, short.to_string())
                            }
                            Some(Outcome::Skipped) => (ic::MINUS_CIRCLE, p.muted, tr!("übersprungen", "skipped").to_string()),
                            None => (ic::MINUS_CIRCLE, p.muted, tr!("nicht bearbeitet", "not processed").to_string()),
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icon).color(color));
                            ui.label(RichText::new(file_name(path)).size(13.0));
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

            let path = dlg.files[dlg.index].clone();
            let (out_a, out_b) = output_paths(&path);
            let sub = if multi { trf!("{}  ·  Scan {} von {}", "{}  ·  scan {} of {}", file_name(&path), dlg.index + 1, n) } else { file_name(&path) };
            ui.label(RichText::new(sub).size(13.0).color(p.muted));
            ui.add_space(8.0);
            let cur = &mut dlg.cur;
            if let Some(e) = &cur.error {
                ui.label(RichText::new(format!("{}  {e}", ic::WARNING)).color(p.bad));
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if multi {
                        if primary_button(ui, &p, tr!("Überspringen", "Skip"), true).clicked() {
                            skip = true;
                        }
                        if soft_button(ui, &p, tr!("Abbrechen", "Cancel")).clicked() {
                            close = true;
                        }
                    } else if primary_button(ui, &p, tr!("Schließen", "Close"), true).clicked() {
                        close = true;
                    }
                });
                return;
            }
            let (Some(scan), Some(layout), Some((_, tex))) = (cur.scan.clone(), cur.layout.as_mut(), cur.tex.as_ref()) else {
                ui.label(RichText::new(tr!("Scan wird geladen …", "Loading scan …")).color(p.muted));
                ui.add_space(6.0);
                ui.spinner();
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if soft_button(ui, &p, tr!("Abbrechen", "Cancel")).clicked() {
                        close = true;
                    }
                });
                return;
            };

            // Vorschau: Rand abgedunkelt, Rücken schraffiert, Kanten zum Ziehen
            let size = tex.size_vec2();
            let scale = (720.0 / size.x).min(420.0 / size.y);
            let (rect, resp) = ui.allocate_exact_size(size * scale, Sense::click_and_drag());
            let painter = ui.painter_at(rect);
            painter.image(tex.id(), rect, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            let x_of = |f: f32| rect.left() + f * rect.width();
            let y_of = |f: f32| rect.top() + f * rect.height();
            let shade = Color32::from_black_alpha(150);
            let c = layout.crop;
            for r in [
                Rect::from_min_max(rect.min, egui::pos2(rect.right(), y_of(c[1]))),
                Rect::from_min_max(egui::pos2(rect.left(), y_of(c[3])), rect.max),
                Rect::from_min_max(egui::pos2(rect.left(), y_of(c[1])), egui::pos2(x_of(c[0]), y_of(c[3]))),
                Rect::from_min_max(egui::pos2(x_of(c[2]), y_of(c[1])), egui::pos2(rect.right(), y_of(c[3]))),
            ] {
                painter.rect_filled(r, CornerRadius::ZERO, shade);
            }
            let spine = Rect::from_min_max(egui::pos2(x_of(layout.spine.0), y_of(c[1])), egui::pos2(x_of(layout.spine.1), y_of(c[3])));
            if dlg.remove_spine {
                painter.rect_filled(spine, CornerRadius::ZERO, Color32::from_black_alpha(170));
            } else {
                // Rücken bleibt: geteilt wird in seiner Mitte
                let mx = spine.center().x;
                painter.line_segment([egui::pos2(mx, spine.top()), egui::pos2(mx, spine.bottom())], Stroke::new(1.5, Color32::WHITE));
            }
            for (k, f) in [layout.spine.0, layout.spine.1].into_iter().enumerate() {
                let hot = cur.drag == Some(k as u8);
                painter.line_segment([egui::pos2(x_of(f), y_of(c[1])), egui::pos2(x_of(f), y_of(c[3]))], Stroke::new(if hot { 3.0 } else { 2.0 }, p.accent));
            }
            let tag = |x0: f32, x1: f32, text: String| {
                let at = egui::pos2((x_of(x0) + x_of(x1)) / 2.0, y_of(c[1]) + 16.0);
                let galley = painter.layout_no_wrap(text, FontId::proportional(13.0), Color32::WHITE);
                let r = Rect::from_center_size(at, galley.size() + Vec2::new(12.0, 6.0));
                painter.rect_filled(r, CornerRadius::same(4), Color32::from_black_alpha(170));
                painter.galley(r.min + Vec2::new(6.0, 3.0), galley, Color32::WHITE);
            };
            tag(c[0], layout.spine.0, trf!("Rückseite → {}", "Back → {}", file_name(&out_b)));
            tag(layout.spine.1, c[2], trf!("Vorderseite → {}", "Front → {}", file_name(&out_a)));
            if dlg.remove_spine {
                painter.text(
                    egui::pos2(spine.center().x, spine.bottom() - 8.0),
                    Align2::CENTER_BOTTOM,
                    tr!("Rücken", "Spine"),
                    FontId::proportional(11.0),
                    Color32::from_white_alpha(200),
                );
            }
            // Rückenkanten ziehen
            if let Some(pos) = resp.interact_pointer_pos() {
                let f = ((pos.x - rect.left()) / rect.width()).clamp(c[0], c[2]);
                if resp.drag_started() {
                    let d0 = (x_of(layout.spine.0) - pos.x).abs();
                    let d1 = (x_of(layout.spine.1) - pos.x).abs();
                    cur.drag = (d0.min(d1) < 14.0).then_some(if d0 <= d1 { 0 } else { 1 });
                }
                match cur.drag {
                    Some(0) => layout.spine.0 = f.min(layout.spine.1 - 0.002),
                    Some(1) => layout.spine.1 = f.max(layout.spine.0 + 0.002),
                    _ => {}
                }
                if cur.drag.is_some() {
                    cur.result = None;
                }
            }
            if resp.drag_stopped() {
                cur.drag = None;
            }
            let near = resp.hover_pos().is_some_and(|pos| (x_of(layout.spine.0) - pos.x).abs() < 14.0 || (x_of(layout.spine.1) - pos.x).abs() < 14.0);
            if near || cur.drag.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }

            ui.add_space(8.0);
            ui.label(
                RichText::new(trf!(
                    "Rückseite links, Vorderseite rechts. Steht das Cover auf dem Kopf, um 180° drehen. Die Rückenkanten lassen sich mit der Maus verschieben. Beide Seiten werden {} Pixel breit gespeichert.",
                    "Back on the left, front on the right. If the cover is upside down, turn it by 180°. Drag the spine edges with the mouse. Both sides are saved {} pixels wide.",
                    OUT_WIDTH
                ))
                .size(12.5)
                .color(p.muted),
            );
            let busy = cur.saving.is_some();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let mut on = dlg.remove_spine;
                if check(ui, &p, &mut on, tr!("Rücken entfernen", "Remove spine")) && !busy {
                    dlg.remove_spine = on;
                    cur.result = None;
                }
            });
            let exists = out_a.exists() || out_b.exists();
            match &cur.result {
                Some(Ok((a, b))) => {
                    ui.add_space(6.0);
                    ui.label(RichText::new(trf!("{}  Gespeichert: {} und {}", "{}  Saved: {} and {}", ic::CHECK_CIRCLE, file_name(a), file_name(b))).color(p.good));
                }
                Some(Err(e)) => {
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("{}  {e}", ic::WARNING)).color(p.bad));
                }
                None if exists => {
                    ui.add_space(6.0);
                    ui.label(RichText::new(trf!("{}  {} / {} gibt es schon und wird überschrieben.", "{}  {} / {} already exists and will be overwritten.", ic::WARNING, file_name(&out_a), file_name(&out_b))).size(12.5).color(p.warn));
                }
                None => {}
            }
            let rest = n - dlg.index;
            if multi && rest > 1 {
                let existing = dlg.files[dlg.index..].iter().filter(|f| {
                    let (a, b) = output_paths(f);
                    a.exists() || b.exists()
                });
                let existing = existing.count();
                ui.add_space(6.0);
                let mut text = trf!(
                    "„Alle {} speichern“ nimmt für diesen Scan die Einstellungen oben, für die übrigen die automatische Erkennung.",
                    "“Save all {}” uses the settings above for this scan and automatic detection for the rest.",
                    rest
                );
                if existing > 0 {
                    text += &trf!(" Bei {} davon gibt es die Zieldateien schon; sie werden überschrieben.", " {} of them already have target files; they will be overwritten.", existing);
                }
                ui.label(RichText::new(text).size(12.5).color(p.muted));
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if soft_button(ui, &p, &trf!("{}  Um 180° drehen", "{}  Turn by 180°", ic::ARROW_CLOCKWISE)).clicked() && !busy {
                    *layout = scan.detect_turned(layout.turn + 2);
                    cur.result = None;
                }
                if soft_button(ui, &p, &trf!("{}  Neu erkennen", "{}  Detect again", ic::ARROWS_CLOCKWISE)).clicked() && !busy {
                    *layout = scan.detect_turned(layout.turn);
                    cur.result = None;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let done = !multi && matches!(cur.result, Some(Ok(_)));
                    if done {
                        if primary_button(ui, &p, tr!("Schließen", "Close"), true).clicked() {
                            close = true;
                        }
                        if soft_button(ui, &p, &trf!("{}  Weitere Scans …", "{}  More scans …", ic::IMAGES)).clicked() {
                            close = true;
                            again = true;
                        }
                    } else {
                        let label = if busy { tr!("Wird gespeichert …", "Saving …") } else { tr!("Speichern", "Save") };
                        if primary_button(ui, &p, label, !busy).clicked() && !busy {
                            let (tx, rx) = channel();
                            let (s2, l2, p2, ctx2, spine) = (scan.clone(), *layout, path.clone(), ui.ctx().clone(), dlg.remove_spine);
                            std::thread::spawn(move || {
                                let _ = tx.send(save(&s2, &l2, &p2, spine));
                                ctx2.request_repaint();
                            });
                            cur.saving = Some(rx);
                        }
                        if multi && rest > 1 && soft_button(ui, &p, &trf!("Alle {} speichern", "Save all {}", rest)).clicked() && !busy {
                            batch = true;
                        }
                        if multi && soft_button(ui, &p, tr!("Überspringen", "Skip")).clicked() && !busy {
                            skip = true;
                        }
                        if soft_button(ui, &p, tr!("Abbrechen", "Cancel")).clicked() && !busy {
                            close = true;
                        }
                    }
                });
            });
        });
        if skip {
            if dlg.outcome[dlg.index].is_none() {
                dlg.outcome[dlg.index] = Some(match dlg.cur.error.take() {
                    Some(e) => Outcome::Failed(e),
                    None => Outcome::Skipped,
                });
            }
            dlg.advance(ctx);
        }
        if batch {
            dlg.start_batch(ctx);
        }
        // Abbrechen mitten in einer Reihe: erst die Übersicht zeigen, wenn schon etwas gespeichert ist
        if close && !again && multi && dlg.index < n && dlg.outcome.iter().any(|o| matches!(o, Some(Outcome::Saved))) {
            close = false;
            dlg.index = n;
            dlg.cur = Current::empty();
        }
        let remove_spine = dlg.remove_spine;
        if !close {
            self.cover = Some(dlg);
        }
        if again {
            self.open_cover_split(ctx);
            if let Some(d) = &mut self.cover {
                d.remove_spine = remove_spine;
            }
        }
    }
}
