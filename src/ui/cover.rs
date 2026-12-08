//! „Cover-Scan zerlegen“: lädt einen Scan im Hintergrund, zeigt den Vorschlag (Drehung,
//! Rand, Rücken) und speichert Vorder- und Rückseite als „Name_a.jpg“ / „Name_b.jpg“.

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, RichText, Sense, Stroke, TextureOptions, Vec2};
use egui_phosphor::regular as ic;

use discslim::engine::cover::{output_paths, save, CoverLayout, CoverScan, OUT_WIDTH};

use super::dialogs::modal;
use super::style::{primary_button, semibold, soft_button};
use super::App;

type Saved = Result<(PathBuf, PathBuf), String>;

pub(super) struct CoverDialog {
    path: PathBuf,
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

impl App {
    /// Fragt nach einem Scan und öffnet ihn.
    pub(super) fn open_cover_split(&mut self, ctx: &egui::Context) {
        let Some(path) = self
            .load_dialog(tr!("Cover-Scan zerlegen", "Split cover scan"))
            .add_filter(tr!("Bild", "Image"), &["jpg", "jpeg", "png"])
            .pick_file()
        else {
            return;
        };
        self.note_load(&path);
        self.start_cover_split(ctx, path);
    }

    pub(super) fn start_cover_split(&mut self, ctx: &egui::Context, path: PathBuf) {
        let (tx, rx) = channel();
        let (p2, ctx2) = (path.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(CoverScan::load(&p2));
            ctx2.request_repaint();
        });
        self.cover = Some(CoverDialog { path, load: Some(rx), scan: None, layout: None, tex: None, drag: None, saving: None, result: None, error: None });
    }

    pub(super) fn dialog_cover(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.cover.take() else { return };
        if let Some(rx) = &dlg.load {
            if let Ok(r) = rx.try_recv() {
                dlg.load = None;
                match r {
                    Ok(scan) => {
                        dlg.layout = Some(scan.detect());
                        dlg.scan = Some(Arc::new(scan));
                    }
                    Err(e) => dlg.error = Some(e),
                }
            }
        }
        if let Some(rx) = &dlg.saving {
            if let Ok(r) = rx.try_recv() {
                dlg.saving = None;
                dlg.result = Some(r);
            }
        }
        // Vorschaubild zur aktuellen Drehung
        if let (Some(scan), Some(l)) = (&dlg.scan, dlg.layout) {
            if dlg.tex.as_ref().is_none_or(|t| t.0 != l.turn) {
                let img = scan.small_turned(l.turn);
                let ci = egui::ColorImage::from_rgb([img.width() as usize, img.height() as usize], img.as_raw());
                dlg.tex = Some((l.turn, ctx.load_texture("cover-scan", ci, TextureOptions::LINEAR)));
            }
        }
        let p = self.pal;
        let mut close = false;
        let mut again = false;
        let name = dlg.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (out_a, out_b) = output_paths(&dlg.path);
        let file = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        modal(ctx, &p, "coverscan", 760.0, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ic::IMAGES).size(24.0).color(p.accent));
                ui.label(RichText::new(tr!("Cover-Scan zerlegen", "Split cover scan")).family(semibold()).size(20.0));
            });
            ui.label(RichText::new(&name).size(13.0).color(p.muted));
            ui.add_space(8.0);
            if let Some(e) = &dlg.error {
                ui.label(RichText::new(format!("{}  {e}", ic::WARNING)).color(p.bad));
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if primary_button(ui, &p, tr!("Schließen", "Close"), true).clicked() {
                        close = true;
                    }
                });
                return;
            }
            let (Some(scan), Some(layout), Some((_, tex))) = (dlg.scan.clone(), dlg.layout.as_mut(), dlg.tex.as_ref()) else {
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
            painter.rect_filled(spine, CornerRadius::ZERO, Color32::from_black_alpha(170));
            for (k, f) in [layout.spine.0, layout.spine.1].into_iter().enumerate() {
                let hot = dlg.drag == Some(k as u8);
                painter.line_segment([egui::pos2(x_of(f), y_of(c[1])), egui::pos2(x_of(f), y_of(c[3]))], Stroke::new(if hot { 3.0 } else { 2.0 }, p.accent));
            }
            let tag = |x0: f32, x1: f32, text: String| {
                let at = egui::pos2((x_of(x0) + x_of(x1)) / 2.0, y_of(c[1]) + 16.0);
                let galley = painter.layout_no_wrap(text, FontId::proportional(13.0), Color32::WHITE);
                let r = Rect::from_center_size(at, galley.size() + Vec2::new(12.0, 6.0));
                painter.rect_filled(r, CornerRadius::same(4), Color32::from_black_alpha(170));
                painter.galley(r.min + Vec2::new(6.0, 3.0), galley, Color32::WHITE);
            };
            tag(c[0], layout.spine.0, trf!("Rückseite → {}", "Back → {}", file(&out_b)));
            tag(layout.spine.1, c[2], trf!("Vorderseite → {}", "Front → {}", file(&out_a)));
            painter.text(
                egui::pos2(spine.center().x, spine.bottom() - 8.0),
                Align2::CENTER_BOTTOM,
                tr!("Rücken", "Spine"),
                FontId::proportional(11.0),
                Color32::from_white_alpha(200),
            );
            // Rückenkanten ziehen
            if let Some(pos) = resp.interact_pointer_pos() {
                let f = ((pos.x - rect.left()) / rect.width()).clamp(c[0], c[2]);
                if resp.drag_started() {
                    let d0 = (x_of(layout.spine.0) - pos.x).abs();
                    let d1 = (x_of(layout.spine.1) - pos.x).abs();
                    dlg.drag = (d0.min(d1) < 14.0).then_some(if d0 <= d1 { 0 } else { 1 });
                }
                match dlg.drag {
                    Some(0) => layout.spine.0 = f.min(layout.spine.1 - 0.002),
                    Some(1) => layout.spine.1 = f.max(layout.spine.0 + 0.002),
                    _ => {}
                }
                if dlg.drag.is_some() {
                    dlg.result = None;
                }
            }
            if resp.drag_stopped() {
                dlg.drag = None;
            }
            let near = resp.hover_pos().is_some_and(|pos| (x_of(layout.spine.0) - pos.x).abs() < 14.0 || (x_of(layout.spine.1) - pos.x).abs() < 14.0);
            if near || dlg.drag.is_some() {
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
            let exists = out_a.exists() || out_b.exists();
            match &dlg.result {
                Some(Ok((a, b))) => {
                    ui.add_space(6.0);
                    ui.label(RichText::new(trf!("{}  Gespeichert: {} und {}", "{}  Saved: {} and {}", ic::CHECK_CIRCLE, file(a), file(b))).color(p.good));
                }
                Some(Err(e)) => {
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("{}  {e}", ic::WARNING)).color(p.bad));
                }
                None if exists => {
                    ui.add_space(6.0);
                    ui.label(RichText::new(trf!("{}  {} / {} gibt es schon und wird überschrieben.", "{}  {} / {} already exists and will be overwritten.", ic::WARNING, file(&out_a), file(&out_b))).size(12.5).color(p.warn));
                }
                None => {}
            }
            ui.add_space(10.0);
            let busy = dlg.saving.is_some();
            ui.horizontal(|ui| {
                if soft_button(ui, &p, &trf!("{}  Um 180° drehen", "{}  Turn by 180°", ic::ARROW_CLOCKWISE)).clicked() && !busy {
                    *layout = scan.detect_turned(layout.turn + 2);
                    dlg.result = None;
                }
                if soft_button(ui, &p, &trf!("{}  Neu erkennen", "{}  Detect again", ic::ARROWS_CLOCKWISE)).clicked() && !busy {
                    *layout = scan.detect_turned(layout.turn);
                    dlg.result = None;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let done = matches!(dlg.result, Some(Ok(_)));
                    if done {
                        if primary_button(ui, &p, tr!("Schließen", "Close"), true).clicked() {
                            close = true;
                        }
                        if soft_button(ui, &p, &trf!("{}  Weiterer Scan …", "{}  Another scan …", ic::IMAGES)).clicked() {
                            close = true;
                            again = true;
                        }
                    } else {
                        let label = if busy { tr!("Wird gespeichert …", "Saving …") } else { tr!("Speichern", "Save") };
                        if primary_button(ui, &p, label, !busy).clicked() && !busy {
                            let (tx, rx) = channel();
                            let (s2, l2, p2, ctx2) = (scan.clone(), *layout, dlg.path.clone(), ui.ctx().clone());
                            std::thread::spawn(move || {
                                let _ = tx.send(save(&s2, &l2, &p2));
                                ctx2.request_repaint();
                            });
                            dlg.saving = Some(rx);
                        }
                        if soft_button(ui, &p, tr!("Abbrechen", "Cancel")).clicked() && !busy {
                            close = true;
                        }
                    }
                });
            });
        });
        if !close {
            self.cover = Some(dlg);
        }
        if again {
            self.open_cover_split(ctx);
        }
    }
}
