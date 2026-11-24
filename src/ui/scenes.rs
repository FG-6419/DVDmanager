//! Dialog "Szenen erkennen": analysiert einen Eintrag im Hintergrund, zeigt die
//! gefundenen Szenen als Vorschaubilder und übernimmt die gewählten als einzelne Einträge.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, RichText, Stroke, StrokeKind, Vec2};
use egui_phosphor::regular as ic;

use discslim::dvd::model::fmt_time;
use discslim::engine::preview::title_segments_at;
use discslim::engine::scenes::{scan, split_entry, SceneScan};

use super::dialogs::{modal, progress_bar};
use super::style::{self, primary_button, semibold, soft_button};
use super::thumbs::Scrubber;
use super::{App, Selection};

pub(super) struct SceneDialog {
    entry: usize,
    progress: Arc<Mutex<f32>>,
    cancel: Arc<AtomicBool>,
    rx: Receiver<Result<SceneScan, String>>,
    result: Option<Result<SceneScan, String>>,
    sensitivity: f32,
    min_secs: f32,
    exact: bool,
    /// Auswahl je Szene, gültig für die Szenenanfänge in `chosen_for`
    chosen: Vec<bool>,
    chosen_for: Vec<u64>,
    /// Stelle des Schiebers je Szene (ms im Eintrag); None: Standardbild
    pos: Vec<Option<u64>>,
    /// Bilder für die Schieber, sobald die Analyse fertig ist
    scrub: Option<Scrubber>,
}

/// Wie weit ein Mausrad-Schritt in der Szene fährt: etwa ein Vierzigstel der Szene, mindestens
/// ein Bild, höchstens zwei Sekunden. Mit Umschalt genau ein Bild.
fn wheel_step_ms(len: u64, fine: bool) -> u64 {
    if fine {
        40
    } else {
        (len / 40).clamp(40, 2_000)
    }
}

impl SceneDialog {
    /// Nur für Prüfbilder: wartet, bis die Analyse fertig ist.
    #[cfg(debug_assertions)]
    pub(super) fn wait_for_result(&mut self) {
        if let Ok(r) = self.rx.recv() {
            self.result = Some(r);
        }
    }

    /// Nur für Prüfbilder: setzt den Schieber der ersten Szene auf 3 Sekunden.
    #[cfg(debug_assertions)]
    pub(super) fn scrub_first(&mut self) {
        if let Some(Ok(scan)) = &self.result {
            if let Some(p) = self.pos.first_mut() {
                *p = Some(scan.start_ms + 3_000);
            }
        }
    }

    /// Nur für Prüfbilder: wählt eine Szene ab.
    #[cfg(debug_assertions)]
    pub(super) fn deselect(&mut self, k: usize) {
        if let Some(c) = self.chosen.get_mut(k) {
            *c = false;
        }
    }
}

impl App {
    /// Startet die Analyse des Eintrags `i`.
    pub(super) fn open_scene_dialog(&mut self, i: usize, ctx: &egui::Context) {
        let (Some(disc), Some(entry)) = (self.disc.clone(), self.plan.reauthor.get(i).cloned()) else { return };
        let progress = Arc::new(Mutex::new(0f32));
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let (p2, c2, ctx2) = (progress.clone(), cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            let mut last = Instant::now();
            let res = scan(&disc, &entry, &c2, &mut |f| {
                if let Ok(mut g) = p2.lock() {
                    *g = f;
                }
                if last.elapsed().as_millis() > 100 {
                    last = Instant::now();
                    ctx2.request_repaint();
                }
            });
            let _ = tx.send(res.map_err(|e| e.to_string()));
            ctx2.request_repaint();
        });
        let exact = self.plan.reauthor[i].cut.exact;
        self.scene_dlg = Some(SceneDialog {
            entry: i,
            progress,
            cancel,
            rx,
            result: None,
            sensitivity: 0.5,
            min_secs: 2.0,
            exact,
            chosen: Vec::new(),
            chosen_for: Vec::new(),
            pos: Vec::new(),
            scrub: None,
        });
    }

    pub(super) fn dialog_scenes(&mut self, ctx: &egui::Context) {
        let Some(mut dlg) = self.scene_dlg.take() else { return };
        if dlg.result.is_none() {
            if let Ok(r) = dlg.rx.try_recv() {
                dlg.result = Some(r);
            }
        }
        let (Some(disc), Some(entry)) = (self.disc.clone(), self.plan.reauthor.get(dlg.entry).cloned()) else { return };
        let p = self.pal;
        let mut close = false;
        let mut apply: Option<Vec<usize>> = None;
        let progress = dlg.progress.lock().map(|g| *g).unwrap_or(0.0);
        let width = if matches!(dlg.result, Some(Ok(_))) { 780.0 } else { 520.0 };

        modal(ctx, &p, "szenen", width, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ic::FILM_STRIP).size(24.0).color(p.accent));
                ui.label(RichText::new(tr!("Szenen erkennen", "Detect scenes")).family(semibold()).size(20.0));
            });
            ui.label(
                RichText::new(tr!(
                    "Sucht Szenenwechsel im gewählten Bereich. Die ausgewählten Szenen werden einzelne Einträge.",
                    "Finds scene changes in the selected range. The selected scenes become separate entries."
                ))
                .size(13.0)
                .color(p.muted),
            );
            ui.add_space(10.0);
            match &dlg.result {
                None => {
                    ui.label(RichText::new(tr!("Bilder werden verglichen …", "Comparing frames …")).family(semibold()));
                    ui.add_space(6.0);
                    progress_bar(ui, &p, progress);
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if soft_button(ui, &p, tr!("Abbrechen", "Cancel")).clicked() {
                            dlg.cancel.store(true, Ordering::Relaxed);
                            close = true;
                        }
                    });
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(e).color(p.warn));
                    ui.add_space(12.0);
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        if primary_button(ui, &p, tr!("Schließen", "Close"), true).clicked() {
                            close = true;
                        }
                    });
                }
                Some(Ok(scan)) => {
                    // Einstellungen in einer Zeile
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(RichText::new(tr!("Empfindlichkeit", "Sensitivity")).color(p.muted));
                        ui.label(RichText::new(tr!("gering", "low")).size(12.0).color(p.faint));
                        ui.add(egui::Slider::new(&mut dlg.sensitivity, 0.0..=1.0).show_value(false));
                        ui.label(RichText::new(tr!("hoch", "high")).size(12.0).color(p.faint));
                        ui.add_space(16.0);
                        ui.label(RichText::new(tr!("Mindestlänge", "Minimum length")).color(p.muted));
                        let dv = egui::DragValue::new(&mut dlg.min_secs)
                            .range(0.5..=600.0)
                            .speed(0.1)
                            .custom_formatter(|v, _| format!("{} s", discslim::i18n::decimal(format!("{v:.1}"))))
                            .custom_parser(|s| s.trim().trim_end_matches('s').trim().replace(',', ".").parse().ok());
                        ui.add(dv).on_hover_text(tr!("Kürzere Szenen werden mit der Nachbarszene zusammengefasst", "Shorter scenes are merged with the neighbouring scene"));
                    });
                    ui.add_space(4.0);
                    style::check(ui, &p, &mut dlg.exact, tr!("Bildgenau schneiden", "Frame-accurate cut"));
                    ui.label(
                        RichText::new(if dlg.exact {
                            tr!("Geschnitten wird genau am ersten Bild der neuen Szene; die Bildgruppen dort werden neu kodiert.", "Cuts exactly at the first frame of the new scene; the frame groups there are re-encoded.")
                        } else {
                            tr!("Geschnitten wird am Anfang der Bildgruppe mit dem Wechsel, ohne Neukodierung. Am Ende einer Szene können wenige Bilder der nächsten zu sehen sein.", "Cuts at the start of the frame group containing the change, without re-encoding. A few frames of the next scene may show at the end of a scene.")
                        })
                        .size(12.5)
                        .color(p.muted),
                    );
                    ui.add_space(10.0);

                    let cuts = scan.cuts(dlg.sensitivity, (dlg.min_secs * 1000.0) as u64, dlg.exact);
                    let mut bounds = vec![scan.start_ms];
                    bounds.extend(&cuts);
                    bounds.push(scan.end_ms);
                    let scenes: Vec<(u64, u64)> = bounds.windows(2).map(|w| (w[0], w[1])).collect();
                    // Neue Einteilung: wieder alles ausgewählt
                    if dlg.chosen_for != cuts || dlg.chosen.len() != scenes.len() {
                        dlg.chosen = vec![true; scenes.len()];
                        dlg.chosen_for = cuts.clone();
                        dlg.pos = vec![None; scenes.len()];
                        if let Some(s) = dlg.scrub.as_mut() {
                            s.clear();
                        }
                    }
                    let scrub = dlg.scrub.get_or_insert_with(|| {
                        Scrubber::new(
                            ui.ctx().clone(),
                            disc.source.clone(),
                            title_segments_at(&disc, entry.title, entry.first_chapter, entry.last_chapter, entry.settings.angle),
                        )
                    });
                    scrub.pump(ui.ctx());
                    let n_sel = dlg.chosen.iter().filter(|c| **c).count();

                    ui.horizontal(|ui| {
                        let text = trf!(
                            "{} von {} ausgewählt",
                            "{} of {} selected",
                            n_sel,
                            discslim::i18n::count(scenes.len(), "Szene", "Szenen", "scene", "scenes")
                        );
                        ui.label(RichText::new(text).family(semibold()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if soft_button(ui, &p, tr!("Keine", "None")).clicked() {
                                dlg.chosen.iter_mut().for_each(|c| *c = false);
                            }
                            if soft_button(ui, &p, tr!("Alle", "All")).clicked() {
                                dlg.chosen.iter_mut().for_each(|c| *c = true);
                            }
                        });
                    });
                    ui.add_space(6.0);

                    // Kacheln: Vorschaubild, darunter ein Schieber, um durch die Szene zu
                    // fahren (auch mit dem Mausrad über dem Bild); Klick aufs Bild wählt.
                    let seg = || title_segments_at(&disc, entry.title, entry.first_chapter, entry.last_chapter, entry.settings.angle);
                    let cols = 4usize;
                    let gap = 10.0;
                    let slider_h = 20.0;
                    egui::ScrollArea::vertical().id_salt("szenen-kacheln").max_height(420.0).auto_shrink([false, true]).show(ui, |ui| {
                        let w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor();
                        let img_h = (w * 9.0 / 16.0).round();
                        for (row_i, row) in scenes.chunks(cols).enumerate() {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for (c, &(a, b)) in row.iter().enumerate() {
                                    let k = row_i * cols + c;
                                    let on = dlg.chosen[k];
                                    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, img_h + slider_h + 40.0), egui::Sense::hover());
                                    let img = Rect::from_min_size(rect.min, Vec2::new(w, img_h));
                                    let resp = ui.interact(img, ui.scope_id().with(("szene", k)), egui::Sense::click());
                                    let default_at = a + ((b - a) / 2).min(1_500);
                                    let last_ms = b.saturating_sub(40).max(a);
                                    let mut at = dlg.pos[k].unwrap_or(default_at);
                                    let slider_rect = Rect::from_min_size(egui::pos2(rect.left(), img.bottom() + 2.0), Vec2::new(w, slider_h));
                                    if resp.hovered() {
                                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                                    }
                                    // Mausrad über Bild oder Schieber: durch die Szene fahren (statt die Liste zu rollen)
                                    if ui.rect_contains_pointer(img.union(slider_rect)) {
                                        // Rastungen aus den rohen Rad-Ereignissen (Umschalt dreht bei egui auf waagerecht)
                                        let (notches, fine) = ui.input(|i| {
                                            let mut n = 0.0f32;
                                            for e in &i.raw.events {
                                                if let egui::Event::MouseWheel { unit, delta, .. } = e {
                                                    let d = delta.y + delta.x;
                                                    n += match unit {
                                                        egui::MouseWheelUnit::Point => d / 50.0,
                                                        egui::MouseWheelUnit::Line => d,
                                                        egui::MouseWheelUnit::Page => d * 10.0,
                                                    };
                                                }
                                            }
                                            (n, i.modifiers.shift)
                                        });
                                        // Die Liste rollt unter dem Bild nicht mit
                                        ui.ctx().input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
                                        if notches != 0.0 {
                                            let notches = if notches.abs() < 1.0 { notches.signum() } else { notches.round().clamp(-10.0, 10.0) };
                                            let step = wheel_step_ms(b - a, fine) as f64;
                                            // Rad nach unten: weiter in der Szene
                                            let t = (at as f64 - notches as f64 * step).clamp(a as f64, last_ms as f64);
                                            at = t as u64;
                                            dlg.pos[k] = Some(at);
                                        }
                                    }
                                    // Schieber unter dem Bild
                                    let mut v = at as f64;
                                    // Eigener Bereich, der die Anordnung der Kacheln nicht verschiebt
                                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(slider_rect).layout(Layout::left_to_right(Align::Center)));
                                    child.spacing_mut().slider_width = w - 2.0;
                                    let sresp = child.add(
                                        egui::Slider::new(&mut v, a as f64..=last_ms.max(a + 1) as f64).show_value(false).trailing_fill(true),
                                    );
                                    if sresp.changed() {
                                        at = v as u64;
                                        dlg.pos[k] = Some(at);
                                    }
                                    let mut tex = None;
                                    if dlg.pos[k].is_some() {
                                        scrub.request(k, at as f64);
                                        tex = scrub.texture(k);
                                    }
                                    if tex.is_none() {
                                        if let Some(th) = self.thumbs.as_mut() {
                                            tex = th.get((entry.title, entry.first_chapter, entry.last_chapter, default_at), &disc.source, seg);
                                        }
                                    }
                                    let painter = ui.painter_at(rect);
                                    painter.rect_filled(img, CornerRadius::same(6), p.screen);
                                    if let Some(t) = tex {
                                        let tint = if on { Color32::WHITE } else { Color32::from_gray(170) };
                                        painter.image(t, img, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
                                    }
                                    // Auswahl
                                    let stroke = if on { Stroke::new(2.5, p.accent) } else { Stroke::new(1.0, p.line) };
                                    painter.rect_stroke(img, CornerRadius::same(6), stroke, StrokeKind::Inside);
                                    let mark = Rect::from_min_size(img.min + Vec2::new(6.0, 6.0), Vec2::new(24.0, 24.0));
                                    painter.rect_filled(mark, CornerRadius::same(5), if on { p.accent } else { Color32::from_black_alpha(140) });
                                    painter.text(
                                        mark.center(),
                                        Align2::CENTER_CENTER,
                                        if on { ic::CHECK } else { "" },
                                        FontId::proportional(16.0),
                                        Color32::WHITE,
                                    );
                                    let text_col = if on { p.text } else { p.faint };
                                    let text_top = img.bottom() + slider_h + 4.0;
                                    painter.text(
                                        egui::pos2(rect.left() + 2.0, text_top + 8.0),
                                        Align2::LEFT_CENTER,
                                        trf!("Szene {}", "Scene {}", k + 1),
                                        FontId::new(13.5, semibold()),
                                        text_col,
                                    );
                                    // Rechts daneben: Stelle des Schiebers in der Szene
                                    if dlg.pos[k].is_some() {
                                        painter.text(
                                            egui::pos2(rect.right() - 2.0, text_top + 8.0),
                                            Align2::RIGHT_CENTER,
                                            discslim::i18n::decimal(format!("{:.1} s", (at - a) as f64 / 1000.0)),
                                            FontId::proportional(12.0),
                                            p.accent,
                                        );
                                    }
                                    painter.text(
                                        egui::pos2(rect.left() + 2.0, text_top + 26.0),
                                        Align2::LEFT_CENTER,
                                        format!("{} · {}", fmt_time(a), discslim::i18n::decimal(format!("{:.1} s", (b - a) as f64 / 1000.0))),
                                        FontId::proportional(12.0),
                                        p.muted,
                                    );
                                    if resp.clicked() {
                                        dlg.chosen[k] = !on;
                                    }
                                }
                            });
                            ui.add_space(8.0);
                        }
                    });
                    ui.add_space(10.0);
                    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                        let label = match n_sel {
                            1 => tr!("1 Szene übernehmen", "Keep 1 scene").to_string(),
                            n => trf!("{} Szenen übernehmen", "Keep {} scenes", n),
                        };
                        if primary_button(ui, &p, &label, n_sel > 0).clicked() {
                            apply = Some(dlg.chosen.iter().enumerate().filter(|(_, c)| **c).map(|(k, _)| k).collect());
                        }
                        if soft_button(ui, &p, tr!("Abbrechen", "Cancel")).clicked() {
                            close = true;
                        }
                    });
                }
            }
        });

        if let Some(keep) = apply {
            let cuts = dlg.chosen_for.clone();
            let parts: Vec<_> =
                split_entry(&disc, &entry, &cuts, dlg.exact).into_iter().enumerate().filter(|(k, _)| keep.contains(k)).map(|(_, e)| e).collect();
            let n = parts.len();
            let i = dlg.entry;
            self.plan.reauthor.splice(i..=i, parts);
            self.sel = Selection::Entry(i);
            self.preview.dirty = true;
            self.notice = Some((
                match n {
                    1 => tr!("1 Szene übernommen", "1 scene kept").to_string(),
                    n => trf!("{n} Szenen übernommen", "{n} scenes kept"),
                },
                Instant::now(),
            ));
            close = true;
        }
        if !close {
            self.scene_dlg = Some(dlg);
        }
    }
}
