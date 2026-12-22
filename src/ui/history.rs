//! Rückgängig und Wiederholen: Nach jeder abgeschlossenen Änderung am Plan (Einträge, Schnitte,
//! Marken, Blenden, Einstellungen) wird der Stand davor aufgehoben. Verglichen wird einmal je
//! Bild; solange die Maustaste gedrückt ist oder ein Textfeld schreibt, wird gewartet. Ein
//! gezogener Regler oder ein getippter Name ist so genau ein Schritt.

use std::time::Instant;

use eframe::egui;

use discslim::engine::plan::{Mode, Plan, ReauthorEntry};

use super::{App, Selection};

/// So viele Schritte lassen sich zurücknehmen.
const MAX_STEPS: usize = 100;

#[derive(Clone)]
struct Step {
    plan: Plan,
    sel: Selection,
}

#[derive(Default)]
pub(super) struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    /// Stand nach der letzten erfassten Änderung
    base: Option<Step>,
}

impl History {
    /// Neue DVD oder neues Projekt: Der alte Verlauf gilt nicht mehr.
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Erfasst den aktuellen Stand. Solange `busy` (Ziehen, Tippen) läuft, zählt eine
    /// Änderung noch nicht als abgeschlossen.
    fn track(&mut self, plan: &Plan, sel: Selection, busy: bool) {
        let Some(base) = self.base.as_mut() else {
            self.base = Some(Step { plan: plan.clone(), sel });
            return;
        };
        if base.plan.same_edits(plan) {
            // Ansicht und Auswahl gehören zum Stand, sind aber selbst kein Schritt
            base.sel = sel;
            base.plan.mode = plan.mode;
            return;
        }
        if busy {
            return;
        }
        let before = std::mem::replace(base, Step { plan: plan.clone(), sel });
        self.undo.push(before);
        if self.undo.len() > MAX_STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Geht einen Schritt zurück (oder mit `forward` wieder vor); liefert den neuen Stand
    /// und was sich dabei ändert.
    fn step(&mut self, forward: bool) -> Option<(Step, String)> {
        let now = self.base.clone()?;
        let (from, to) = if forward { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        let next = from.pop()?;
        let what = if forward { describe(&now.plan, &next.plan) } else { describe(&next.plan, &now.plan) };
        to.push(now);
        self.base = Some(next.clone());
        Some((next, what))
    }

    /// Bezeichnung des nächsten Schritts, falls es einen gibt.
    pub(super) fn label(&self, forward: bool) -> Option<String> {
        let now = &self.base.as_ref()?.plan;
        if forward {
            self.redo.last().map(|s| describe(now, &s.plan))
        } else {
            self.undo.last().map(|s| describe(&s.plan, now))
        }
    }
}

/// Kurze Bezeichnung der Änderung von `a` nach `b`.
fn describe(a: &Plan, b: &Plan) -> String {
    let (x, y) = (&a.reauthor, &b.reauthor);
    let text = if y.len() > x.len() {
        if y.len() == x.len() + 1 { tr!("Eintrag hinzufügen", "Add entry") } else { tr!("Einträge hinzufügen oder teilen", "Add or split entries") }
    } else if y.len() < x.len() {
        if y.iter().all(|e| x.contains(e)) { tr!("Einträge entfernen", "Remove entries") } else { tr!("Einträge zusammenführen", "Merge entries") }
    } else if let Some((p, q)) = x.iter().zip(y).find(|(p, q)| p != q) {
        let several = x.iter().zip(y).filter(|(p, q)| p != q).count() > 1;
        if several && x.iter().all(|e| y.contains(e)) {
            tr!("Reihenfolge ändern", "Change order")
        } else {
            describe_entry(p, q)
        }
    } else if a.target_sectors != b.target_sectors {
        tr!("Zielgröße ändern", "Change target size")
    } else {
        tr!("Einstellung ändern", "Change setting")
    };
    text.to_string()
}

fn describe_entry(p: &ReauthorEntry, q: &ReauthorEntry) -> &'static str {
    if p.title != q.title || p.first_chapter != q.first_chapter || p.last_chapter != q.last_chapter {
        tr!("Einträge ändern", "Change entries")
    } else if p.cut != q.cut {
        tr!("Schnitt ändern", "Change cut")
    } else if p.chapter_marks != q.chapter_marks {
        tr!("Kapitelmarken ändern", "Change chapter markers")
    } else if p.fade != q.fade {
        tr!("Blende ändern", "Change fade")
    } else if p.name != q.name {
        tr!("Umbenennen", "Rename")
    } else {
        tr!("Einstellung ändern", "Change setting")
    }
}

impl App {
    /// Einmal je Bild: Änderungen am Plan in den Verlauf übernehmen.
    pub(super) fn track_history(&mut self, ctx: &egui::Context) {
        if self.disc.is_none() {
            self.history.reset();
            return;
        }
        let busy = ctx.input(|i| i.pointer.any_down()) || ctx.egui_wants_keyboard_input();
        self.history.track(&self.plan, self.sel, busy);
    }

    /// Übernimmt eine noch offene Änderung sofort.
    pub(super) fn commit_history(&mut self) {
        self.history.track(&self.plan, self.sel, false);
    }

    /// Nimmt die letzte Änderung zurück bzw. stellt sie mit `forward` wieder her.
    pub(super) fn undo_step(&mut self, forward: bool) {
        self.commit_history();
        let Some((s, what)) = self.history.step(forward) else { return };
        let same_view = same_preview(&self.plan, self.sel, &s.plan, s.sel);
        self.plan.take_edits(s.plan);
        self.sync_target_kind();
        self.sel = match s.sel {
            Selection::Entry(i) if i >= self.plan.reauthor.len() => self.plan.reauthor.len().checked_sub(1).map_or(Selection::None, Selection::Entry),
            // Neu zusammenstellen ohne Auswahl: auf den ersten Eintrag, damit die Änderung zu sehen ist
            Selection::None if self.plan.mode == Mode::Reauthor && !self.plan.reauthor.is_empty() => Selection::Entry(0),
            sel => sel,
        };
        self.marked.clear();
        self.mark_anchor = None;
        self.rename = None;
        self.last_mark = None;
        self.mark_conflict = None;
        if !same_view {
            self.preview.dirty = true;
        }
        // Der gezeigte Stand kann von der gemerkten Auswahl abweichen; das ist kein neuer Schritt
        self.commit_history();
        let text = if forward { trf!("Wiederholt: {what}", "Redone: {what}") } else { trf!("Rückgängig: {what}", "Undone: {what}") };
        self.notice = Some((text, Instant::now()));
    }
}

/// Zeigt die Vorschau nach dem Wechsel dasselbe Material? Dann bleibt sie an ihrer Stelle.
fn same_preview(a: &Plan, sa: Selection, b: &Plan, sb: Selection) -> bool {
    if sa != sb || a.mode != b.mode || a.reauthor.len() != b.reauthor.len() {
        return false;
    }
    match sa {
        Selection::Entry(i) => match (a.reauthor.get(i), b.reauthor.get(i)) {
            (Some(x), Some(y)) => (x.title, x.first_chapter, x.last_chapter, x.settings.angle) == (y.title, y.first_chapter, y.last_chapter, y.settings.angle),
            _ => false,
        },
        Selection::Item(id) => a.settings(id).angle == b.settings(id).angle,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use discslim::engine::plan::{ItemId, ItemSettings};

    fn plan(n: usize) -> Plan {
        let mut p = Plan::new(1000);
        p.mode = Mode::Reauthor;
        for t in 0..n {
            p.reauthor.push(ReauthorEntry::new(t, 0, 0, ItemSettings::default()));
        }
        p
    }

    #[test]
    fn a_drag_is_one_step_and_can_be_redone() {
        let mut h = History::default();
        let mut p = plan(2);
        let sel = Selection::Entry(1);
        h.track(&p, sel, false);
        for ms in [100, 200, 300] {
            p.reauthor[1].cut.start_ms = Some(ms);
            h.track(&p, sel, true);
        }
        h.track(&p, sel, false);
        p.reauthor.remove(0);
        h.track(&p, Selection::Entry(0), false);
        assert_eq!(h.undo.len(), 2);

        assert_eq!(h.label(false).unwrap(), tr!("Einträge entfernen", "Remove entries"));
        let (s, _) = h.step(false).unwrap();
        assert_eq!((s.plan.reauthor.len(), s.sel), (2, Selection::Entry(1)));
        assert_eq!(h.label(false).unwrap(), tr!("Schnitt ändern", "Change cut"));
        let (s, _) = h.step(false).unwrap();
        assert_eq!(s.plan.reauthor[1].cut.start_ms, None);
        assert!(h.step(false).is_none());

        let (s, _) = h.step(true).unwrap();
        assert_eq!(s.plan.reauthor[1].cut.start_ms, Some(300));
        // Eine neue Änderung verwirft, was sich noch wiederholen ließe
        let mut p = s.plan;
        p.reauthor[0].name = Some("Neu".into());
        h.track(&p, sel, false);
        assert!(h.step(true).is_none());
        assert_eq!(h.label(false).unwrap(), tr!("Umbenennen", "Rename"));
    }

    #[test]
    fn view_and_export_options_are_no_steps() {
        let mut h = History::default();
        let mut p = plan(1);
        h.track(&p, Selection::None, false);
        p.mode = Mode::FullDisc;
        p.remove_puo = true;
        p.mkv_cover = Some("bild.jpg".into());
        // Eingetragen, aber gleich der Vorgabe: keine Änderung
        p.items.insert(ItemId::Title(0), p.settings(ItemId::Title(0)));
        h.track(&p, Selection::Entry(0), false);
        assert!(h.undo.is_empty());
    }

    #[test]
    fn swapping_entries_is_a_change_of_order() {
        let a = plan(3);
        let mut b = a.clone();
        b.reauthor.swap(0, 1);
        assert_eq!(describe(&a, &b), tr!("Reihenfolge ändern", "Change order"));
    }
}
