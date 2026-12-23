//! Automatische Sicherung nicht gespeicherter Arbeit und die Liste der zuletzt geöffneten
//! Projekte.
//!
//! Solange es Änderungen gibt, die in keiner Projektdatei stehen, schreibt das Programm sie
//! regelmäßig in eine eigene Datei im Einstellungsordner. Beim Speichern und beim normalen
//! Beenden verschwindet sie. Bleibt eine übrig, wurde das Programm nicht richtig beendet; der
//! nächste Start bietet sie an. Eine Sperrdatei zeigt, ob die Sicherung zu einem noch
//! laufenden Programm gehört.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Align, CornerRadius, Layout, RichText, Sense, Vec2};
use egui_phosphor::regular as ic;

use discslim::engine::plan::Plan;
use discslim::engine::project::{Project, EXTENSION};

use super::dialogs::modal;
use super::style::{self, primary_button, semibold, soft_button};
use super::App;

/// So lange nach der ersten Änderung wird gesichert …
const FIRST_AFTER: Duration = Duration::from_secs(10);
/// … und danach höchstens so oft.
const EVERY: Duration = Duration::from_secs(60);
/// Länge der Liste der letzten Projekte
const RECENT_MAX: usize = 8;

/// Eine übrig gebliebene Sicherung.
#[derive(Debug)]
struct Found {
    file: PathBuf,
    project: Project,
    when: SystemTime,
}

#[derive(Default)]
pub(super) struct Recovery {
    /// Ordner der Sicherungen; None: keine Sicherung (Prüfbilder)
    dir: Option<PathBuf>,
    /// Eigene Sicherung und ihre Sperre (ab dem ersten Schreiben)
    own: Option<(PathBuf, Option<File>)>,
    /// Stand der Projektdatei bzw. direkt nach dem Öffnen
    saved: Option<Plan>,
    /// Zuletzt gesicherter Stand
    written: Option<Plan>,
    written_at: Option<Instant>,
    changed_at: Option<Instant>,
    found: Vec<Found>,
    /// Diese Sicherung wird gerade wiederhergestellt
    restoring: Option<PathBuf>,
}

/// Sicherungen im Ordner, die zu keinem laufenden Programm gehören; neueste zuerst.
fn find_leftovers(dir: &Path) -> Vec<Found> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    // Gehaltene Sperren lassen sich nicht löschen: dann läuft das Programm dazu noch
    for lock in files.iter().filter(|p| p.extension().is_some_and(|e| e == "lock")) {
        let _ = std::fs::remove_file(lock);
    }
    let mut out: Vec<Found> = files
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == EXTENSION) && !p.with_extension("lock").exists())
        .filter_map(|file| {
            let when = std::fs::metadata(&file).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            Some(Found { project: Project::load(&file).ok()?, file, when })
        })
        .collect();
    out.sort_by_key(|f| std::cmp::Reverse(f.when));
    out
}

/// Ungefähr, wie lange etwas her ist.
fn ago(when: SystemTime) -> String {
    let min = when.elapsed().map(|d| d.as_secs() / 60).unwrap_or(0);
    match min {
        0 => tr!("gerade eben", "just now").to_string(),
        1..=59 => trf!("vor {min} Min.", "{min} min ago"),
        60..=1439 => trf!("vor {} Std.", "{} h ago", min / 60),
        _ => {
            let days = min / 1440;
            if days == 1 { tr!("vor einem Tag", "1 day ago").to_string() } else { trf!("vor {days} Tagen", "{days} days ago") }
        }
    }
}

impl Recovery {
    pub(super) fn new(dir: Option<PathBuf>) -> Self {
        let found = dir.as_deref().map(find_leftovers).unwrap_or_default();
        Self { dir, found, ..Default::default() }
    }

    /// Neue DVD geladen: Ihr Stand gilt als gespeichert, bis sich etwas ändert.
    pub(super) fn reset(&mut self) {
        self.saved = None;
        self.changed_at = None;
        self.drop_own();
    }

    /// Alles steht in der Projektdatei: Die Sicherung ist überflüssig.
    pub(super) fn mark_saved(&mut self, plan: &Plan) {
        self.saved = Some(plan.clone());
        self.changed_at = None;
        self.drop_own();
    }

    /// Löscht die eigene Sicherung (auch beim normalen Beenden).
    pub(super) fn drop_own(&mut self) {
        self.written = None;
        self.written_at = None;
        if let Some((file, lock)) = self.own.take() {
            let _ = std::fs::remove_file(&file);
            drop(lock);
            let _ = std::fs::remove_file(file.with_extension("lock"));
        }
    }

    /// Zeit bis zur nächsten fälligen Sicherung; None, wenn nichts zu sichern ist.
    fn due_in(&mut self, plan: &Plan) -> Option<Duration> {
        self.dir.as_ref()?;
        let saved = self.saved.get_or_insert_with(|| plan.clone());
        let same = |a: &Plan| a.same_edits(plan) && a.mkv_cover == plan.mkv_cover && a.mkv_intro == plan.mkv_intro;
        if same(saved) {
            self.changed_at = None;
            if self.own.is_some() {
                self.drop_own();
            }
            return None;
        }
        if self.written.as_ref().is_some_and(same) {
            return None;
        }
        // Für den Test im laufenden Programm: sofort sichern
        #[cfg(debug_assertions)]
        if std::env::var_os("DISCSLIM_SAVE_NOW").is_some() {
            return Some(Duration::ZERO);
        }
        let first = FIRST_AFTER.saturating_sub(self.changed_at.get_or_insert_with(Instant::now).elapsed());
        let next = self.written_at.map_or(Duration::ZERO, |t| EVERY.saturating_sub(t.elapsed()));
        Some(first.max(next))
    }

    /// Schreibt die Sicherung. Erst daneben, dann umbenannt: Eine halb geschriebene Datei
    /// ersetzt so nie eine gute.
    fn write(&mut self, project: &Project, plan: &Plan) -> bool {
        // Auch bei einem Fehler erst nach der üblichen Pause wieder versuchen
        self.written_at = Some(Instant::now());
        let Some(dir) = self.dir.as_ref() else { return false };
        if self.own.is_none() {
            let _ = std::fs::create_dir_all(dir);
            let ms = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis());
            let file = dir.join(format!("sicherung-{}-{ms}.{EXTENSION}", std::process::id()));
            let lock = file.with_extension("lock");
            let _ = std::fs::write(&lock, b"");
            self.own = Some((file, discslim::dvd::source::lock_file(&lock)));
        }
        let Some((file, _)) = self.own.as_ref() else { return false };
        let part = file.with_extension("neu");
        let ok = project.save(&part).is_ok() && std::fs::rename(&part, file).is_ok();
        if ok {
            self.written = Some(plan.clone());
        }
        ok
    }
}

/// Zeile der Liste „Zuletzt geöffnete Projekte“.
struct RecentRow {
    file: PathBuf,
    name: String,
    /// Name der DVD
    label: String,
    /// Die DVD bzw. Datei zum Projekt ist noch da
    source_there: bool,
}

/// Liste der letzten Projekte. Ob Dateien noch da sind, wird im Hintergrund nachgesehen
/// (ein leeres DVD-Laufwerk kann mit der Antwort Sekunden brauchen).
#[derive(Default)]
pub(super) struct Recent {
    pub(super) files: Vec<PathBuf>,
    rows: Option<Vec<RecentRow>>,
    loading: Option<Receiver<Vec<RecentRow>>>,
}

impl Recent {
    pub(super) fn from_text(text: &str) -> Self {
        Self { files: text.lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).take(RECENT_MAX).collect(), ..Default::default() }
    }

    pub(super) fn to_text(&self) -> String {
        self.files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n")
    }

    /// Setzt ein Projekt an den Anfang der Liste.
    pub(super) fn note(&mut self, file: &Path) {
        self.forget(file);
        self.files.insert(0, file.to_path_buf());
        self.files.truncate(RECENT_MAX);
    }

    pub(super) fn forget(&mut self, file: &Path) {
        let key = |p: &Path| p.to_string_lossy().to_lowercase();
        self.files.retain(|p| key(p) != key(file));
        self.refresh();
    }

    /// Beim nächsten Anzeigen neu nachsehen.
    pub(super) fn refresh(&mut self) {
        self.rows = None;
        self.loading = None;
    }

    fn pump(&mut self, ctx: &egui::Context) {
        if self.rows.is_some() {
            return;
        }
        if self.files.is_empty() {
            self.rows = Some(Vec::new());
            return;
        }
        let rx = self.loading.get_or_insert_with(|| {
            let (tx, rx) = channel();
            let (files, ctx) = (self.files.clone(), ctx.clone());
            std::thread::spawn(move || {
                let rows = files
                    .into_iter()
                    .filter_map(|file| {
                        let p = Project::load(&file).ok()?;
                        Some(RecentRow {
                            name: file.file_stem()?.to_string_lossy().to_string(),
                            label: p.source.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or(p.label.clone()),
                            source_there: p.sources().iter().all(|s| s.exists()),
                            file,
                        })
                    })
                    .collect();
                let _ = tx.send(rows);
                ctx.request_repaint();
            });
            rx
        });
        if let Ok(rows) = rx.try_recv() {
            self.rows = Some(rows);
            self.loading = None;
        }
    }
}

impl App {
    /// Einmal je Bild: nicht gespeicherte Änderungen sichern, wenn es Zeit ist.
    pub(super) fn pump_recovery(&mut self, ctx: &egui::Context) {
        if self.loader.is_some() {
            return;
        }
        let Some(disc) = self.disc.clone() else { return };
        match self.recovery.due_in(&self.plan) {
            Some(d) if d.is_zero() => {
                let mut p = Project::new(&disc, &self.plan);
                p.autosave_of = self.project_path.clone();
                self.recovery.write(&p, &self.plan);
            }
            Some(d) => ctx.request_repaint_after(d),
            None => {}
        }
    }

    /// Das Laden einer Sicherung ist fertig: Sie gilt weiter als nicht gespeichert. Erst wenn
    /// die eigene neue Sicherung steht, wird die alte gelöscht.
    pub(super) fn finish_restore(&mut self) -> bool {
        let Some(old) = self.recovery.restoring.take() else { return false };
        let Some(disc) = self.disc.clone() else { return false };
        // Als „gespeichert“ gilt ein leerer Plan, damit alles als Änderung zählt
        self.recovery.saved = Some(Plan::new(0));
        let mut p = Project::new(&disc, &self.plan);
        p.autosave_of = self.project_path.clone();
        if self.recovery.write(&p, &self.plan) {
            let _ = std::fs::remove_file(&old);
            self.recovery.found.retain(|f| f.file != old);
        }
        true
    }

    pub(super) fn cancel_restore(&mut self) {
        self.recovery.restoring = None;
    }

    /// Angebot nach einem Absturz.
    pub(super) fn dialog_recovery(&mut self, ctx: &egui::Context) {
        if self.disc.is_some() || self.loader.is_some() || self.error.is_some() {
            return;
        }
        let Some(f) = self.recovery.found.first() else { return };
        let p = self.pal;
        let (mut restore, mut discard, mut later) = (false, false, false);
        let more = self.recovery.found.len() - 1;
        modal(ctx, &p, "sicherung", 500.0, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(ic::LIFEBUOY).size(26.0).color(p.accent));
                ui.label(RichText::new(tr!("Nicht gespeicherte Arbeit gefunden", "Unsaved work found")).family(semibold()).size(18.0));
            });
            ui.add_space(4.0);
            ui.label(RichText::new(tr!("DVDmanager wurde beim letzten Mal nicht richtig beendet. Diese Änderungen wurden automatisch gesichert:", "DVDmanager did not close properly last time. These changes were backed up automatically:")).color(p.muted));
            ui.add_space(6.0);
            let name = match &f.project.autosave_of {
                Some(a) => trf!("Projekt „{}“", "Project \"{}\"", a.file_stem().unwrap_or_default().to_string_lossy()),
                None => f.project.label.clone(),
            };
            ui.label(RichText::new(name).family(semibold()).size(15.0));
            let n = f.project.plan.reauthor.len();
            let what = if n > 0 { format!("{} · ", discslim::i18n::count(n, "Eintrag", "Einträge", "entry", "entries")) } else { String::new() };
            ui.label(RichText::new(format!("{what}{}", ago(f.when))).size(13.0).color(p.muted));
            ui.add(egui::Label::new(RichText::new(f.project.source.display().to_string()).size(12.5).color(p.faint)).truncate());
            if more > 0 {
                ui.label(RichText::new(trf!("Danach: {} weitere", "Then: {} more", more)).size(12.5).color(p.faint));
            }
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                restore = primary_button(ui, &p, tr!("Wiederherstellen", "Restore"), true).clicked();
                later = soft_button(ui, &p, tr!("Später", "Later")).on_hover_text(tr!("Beim nächsten Start wieder fragen", "Ask again at the next start")).clicked();
                discard = soft_button(ui, &p, tr!("Verwerfen", "Discard")).on_hover_text(tr!("Diese Sicherung endgültig löschen", "Delete this backup permanently")).clicked();
            });
        });
        if restore {
            let (file, proj) = (f.file.clone(), f.project.clone());
            self.restore_project(ctx, file, proj);
        } else if discard {
            let f = self.recovery.found.remove(0);
            let _ = std::fs::remove_file(f.file);
        } else if later {
            self.recovery.found.clear();
        }
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_restore(&mut self, ctx: &egui::Context) {
        if let Some(f) = self.recovery.found.first() {
            let (file, proj) = (f.file.clone(), f.project.clone());
            self.restore_project(ctx, file, proj);
        }
    }

    fn restore_project(&mut self, ctx: &egui::Context, file: PathBuf, proj: Project) {
        let target = proj.autosave_of.clone();
        if self.load_project(ctx, proj, target) {
            self.recovery.restoring = Some(file);
        }
    }

    /// Startseite: die zuletzt geöffneten Projekte, so viele wie Platz haben.
    pub(super) fn view_recent(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        self.recent.pump(ctx);
        let Some(rows) = self.recent.rows.as_ref().filter(|r| !r.is_empty()) else { return };
        const ROW: f32 = 30.0;
        let fit = ((ui.available_height() - 60.0) / ROW).floor().max(0.0) as usize;
        if fit == 0 {
            return;
        }
        let p = self.pal;
        let (mut open, mut forget) = (None, None);
        ui.add_space(20.0);
        let width = 620.0f32.min(ui.available_width());
        ui.allocate_ui_with_layout(Vec2::new(width, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(RichText::new(tr!("Zuletzt geöffnete Projekte", "Recent projects")).family(semibold()).size(13.0).color(p.muted));
            ui.add_space(4.0);
            for r in rows.iter().take(fit) {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, ROW), Sense::hover());
                let resp = ui.interact(rect, ui.scope_id().with(&r.file), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(8), p.hover);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let y = rect.center().y;
                let painter = ui.painter_at(rect);
                let color = if r.source_there { p.text } else { p.faint };
                painter.text(egui::pos2(rect.left() + 10.0, y), egui::Align2::LEFT_CENTER, ic::FLOPPY_DISK, egui::FontId::proportional(15.0), if r.source_there { p.accent } else { p.faint });
                style::text_elided(&painter, egui::pos2(rect.left() + 34.0, y), &r.name, egui::FontId::new(13.5, semibold()), color, 250.0);
                let info = if r.source_there { r.label.clone() } else { trf!("{}  Quelle fehlt: {}", "{}  Source missing: {}", ic::WARNING, r.label) };
                style::text_elided(&painter, egui::pos2(rect.left() + 296.0, y), &info, egui::FontId::proportional(12.5), if r.source_there { p.muted } else { p.warn }, width - 296.0 - 12.0);
                let resp = resp.on_hover_text(trf!("{}\nRechtsklick: aus der Liste nehmen", "{}\nRight-click: remove from the list", r.file.display()));
                if resp.clicked() {
                    open = Some(r.file.clone());
                }
                resp.context_menu(|ui| {
                    if ui.button(trf!("{}  Aus der Liste nehmen", "{}  Remove from the list", ic::X)).clicked() {
                        forget = Some(r.file.clone());
                        ui.close();
                    }
                });
            }
        });
        if let Some(f) = forget {
            self.recent.forget(&f);
        }
        if let Some(f) = open.filter(|_| self.loader.is_none()) {
            self.note_project_dir(&f);
            self.open_project(ctx, &f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use discslim::engine::plan::{ItemSettings, ReauthorEntry};

    fn project(plan: &Plan) -> Project {
        let json = serde_json::json!({
            "format": "dvdmanager-projekt", "version": 1, "source": "C:/DVD/Film.iso", "label": "FILM",
            "fingerprint": { "titles": [] },
            "plan": discslim::engine::project::PlanData::from(plan),
        });
        serde_json::from_value(json).unwrap()
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dvdmanager-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn unsaved_work_survives_a_crash_only() {
        let dir = folder("sicherung");
        let mut plan = Plan::new(5);
        let mut r = Recovery::new(Some(dir.clone()));
        // Frisch geöffnet: nichts zu sichern
        assert!(r.due_in(&plan).is_none());
        plan.reauthor.push(ReauthorEntry::new(0, 0, 0, ItemSettings::default()));
        assert!(r.due_in(&plan).is_some_and(|d| d <= FIRST_AFTER && !d.is_zero()));
        assert!(r.write(&project(&plan), &plan));
        assert!(r.due_in(&plan).is_none(), "schon gesichert");

        // Das Programm läuft noch: Ein zweites darf die Sicherung nicht anbieten
        #[cfg(windows)]
        assert!(find_leftovers(&dir).is_empty());

        // Absturz: Der Griff auf die Sperre ist weg, die Dateien bleiben
        let (file, lock) = r.own.take().unwrap();
        drop(lock);
        let found = find_leftovers(&dir);
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].file.clone(), found[0].project.plan.reauthor.len()), (file.clone(), 1));
        std::fs::remove_file(file).unwrap();

        // Gespeichert: keine Sicherung mehr, der Ordner ist leer
        assert!(r.write(&project(&plan), &plan));
        r.mark_saved(&plan);
        assert!(r.due_in(&plan).is_none());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn undoing_everything_drops_the_backup() {
        let dir = folder("zurueck");
        let start = Plan::new(5);
        let mut r = Recovery::new(Some(dir.clone()));
        r.due_in(&start);
        let mut plan = start.clone();
        plan.target_sectors = 6;
        assert!(r.write(&project(&plan), &plan));
        assert!(r.due_in(&start).is_none());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_projects_are_unique_and_newest_first() {
        let mut r = Recent::from_text("C:/a.dvdproj\n\nC:/b.dvdproj\n");
        r.note(Path::new("C:/B.dvdproj"));
        for k in 0..10 {
            r.note(Path::new(&format!("C:/{k}.dvdproj")));
        }
        assert_eq!(r.files.len(), RECENT_MAX);
        assert_eq!(r.files[0], Path::new("C:/9.dvdproj"));
        let mut r = Recent::from_text("C:/a.dvdproj\nC:/b.dvdproj");
        r.note(Path::new("C:/B.dvdproj"));
        assert_eq!(r.to_text(), "C:/B.dvdproj\nC:/a.dvdproj");
    }
}
