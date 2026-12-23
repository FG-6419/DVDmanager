//! Tests für Kapitelmarken, Projektdateien und Stapelverarbeitung mit der Beispiel-DVD.
//! Sie brauchen kein ffmpeg.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;
use std::sync::Arc;

use discslim::demo;
use discslim::dvd::model::Disc;
use discslim::dvd::source::{Source, Space};
use discslim::dvd::vob::*;
use discslim::dvd::{be32, SECTOR};
use discslim::engine::backup::{run, BackupMsg, BackupRequest, Output};
use discslim::engine::batch::{AutoSettings, BatchItem, PlanSource, Queue, Status};
use discslim::engine::plan::*;
use discslim::engine::project::{Fingerprint, Project};

fn work(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("testwork").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn open_analysed(path: &Path) -> Disc {
    let mut d = Disc::open(Source::open(path).unwrap()).unwrap();
    d.analyse(true, &mut |_, _| true).unwrap();
    d
}

fn run_backup(disc: Disc, plan: Plan, output: Output) -> discslim::engine::backup::BackupSummary {
    let (tx, rx) = channel();
    run(BackupRequest { disc: Arc::new(disc), plan, output, deep_analysis: false }, tx, Arc::new(AtomicBool::new(false)));
    for m in rx.iter() {
        match m {
            BackupMsg::Done(s) => return s,
            BackupMsg::Failed(e) => panic!("Backup fehlgeschlagen: {e}"),
            BackupMsg::Cancelled => panic!("abgebrochen"),
            _ => {}
        }
    }
    panic!("keine Rückmeldung");
}

/// VOBU-Tabelle, Zellen und Sprungverweise im Titelbereich müssen zusammenpassen.
fn check_cells(path: &Path) {
    let disc = Disc::open(Source::open(path).unwrap()).unwrap();
    for (n, v) in &disc.vts {
        let mut r = disc.source.reader(Space::title(*n)).unwrap();
        let total = r.sectors() as u32;
        let mut buf = Vec::new();
        let mut set = HashSet::new();
        for (i, a) in v.admap.iter().enumerate() {
            r.read(u64::from(*a), 1, &mut buf).unwrap();
            assert!(is_nav(&buf), "VOBU-Tabelle zeigt nicht auf ein NAV-Paket: {a}");
            let ea = Nav::vobu_ea(&buf);
            let next = v.admap.get(i + 1).copied().unwrap_or(total);
            assert_eq!(*a + ea + 1, next, "VOBU-Ende bei {a}");
            let nv = be32(&buf, DSI_OFF + DSI_SRI + 80) & 0x3FFF_FFFF;
            if nv != SRI_END && nv != 0 {
                assert_eq!(*a + nv, next, "Sprung zur nächsten VOBU");
            }
            set.insert(*a);
        }
        let mut last_end = None;
        for c in v.cells.iter() {
            assert!(set.contains(&c.start), "Zellstart ist keine VOBU");
            if let Some(e) = last_end {
                assert_eq!(c.start, e + 1, "Lücke zwischen Zellen");
            }
            last_end = Some(c.last);
        }
        assert_eq!(last_end.map(|e| e + 1), Some(total), "Zellen decken den Titel nicht ab");
        for p in &v.pgcs {
            for c in &p.cells {
                assert!(v.cells.iter().any(|a| a.start == c.first_sector && a.last == c.last_sector), "Zelle unbekannt");
                assert!(v.admap.contains(&c.last_vobu_start), "letzte VOBU ist keine VOBU");
            }
        }
    }
}

fn longest_title(disc: &Disc) -> usize {
    (0..disc.titles.len()).max_by_key(|i| disc.titles[*i].ms).unwrap()
}

/// Mitlaufendes Vorschaubild: Die Analyse bietet Daten an, und daraus wird ein Bild, auch
/// aus einem Stück, das mitten in einem Paket beginnt (wie beim Lesen einer Datei).
#[test]
fn live_picture() {
    use discslim::engine::live;
    let w = work("livebild");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let frame = live::LiveFrame::new(true);
    live::bind(Some(frame.clone()));
    let _disc = open_analysed(&src);
    live::bind(None);
    let offered = frame.take().expect("Analyse hat nichts angeboten");
    let (_, pw, ph) = live::decode(&offered).expect("kein Bild aus der Analyse");
    assert_eq!(pw, live::LIVE_W);
    assert!(ph > 8);

    let vob = std::fs::read(src.join("VTS_01_1.VOB")).unwrap();
    let chunk = &vob[1000..vob.len().min(1000 + 1536 * 1024)];
    assert!(live::decode(chunk).is_some(), "kein Bild aus einem Datei-Stück");
    let _ = std::fs::remove_dir_all(&w);
}

#[test]
fn timeline_stills() {
    use discslim::engine::preview::{still, title_segments};
    let w = work("zeitleiste");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let t = &disc.titles[ti];
    let segs = title_segments(&disc, ti, 0, t.chapters.len() - 1);
    let mid = t.ms as f64 / 2.0;
    // Schlüsselbild: liegt an oder vor der Zielzeit, höchstens eine Bildgruppe davor
    let key = still(&disc.source, &segs, mid, false).expect("kein Schlüsselbild");
    assert!(key.width > 0 && key.height > 0);
    assert!(key.time_ms <= mid + 1.0 && key.time_ms > mid - 1_500.0, "Schlüsselbild bei {} statt um {mid}", key.time_ms);
    // Bildgenau: genau das Bild an der Zielzeit
    let exact = still(&disc.source, &segs, mid, true).expect("kein bildgenaues Bild");
    assert!((exact.time_ms - mid).abs() <= exact.frame_ms, "Bild bei {} statt {mid}", exact.time_ms);
    // Anfang und Ende des Titels liefern ebenfalls ein Bild
    assert!(still(&disc.source, &segs, 0.0, true).is_some());
    assert!(still(&disc.source, &segs, t.ms as f64 - 100.0, false).is_some());
    let _ = std::fs::remove_dir_all(&w);
}

/// „Ein Schlüsselbild weiter“ kommt immer voran: jeder Schritt landet am Anfang der nächsten
/// VOBU, auch wenn deren Zeit nicht genau am Ende der vorigen beginnt (umgepackte Dateien).
#[test]
fn next_keyframe_steps() {
    use discslim::engine::preview::{spawn, title_segments, PreviewCmd};
    let w = work("schluesselbilder");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let t = &disc.titles[ti];
    let segs = title_segments(&disc, ti, 0, t.chapters.len() - 1);
    let vobus: usize = segs.iter().map(|s| s.vobus.len()).sum();
    let h = spawn(disc.source.clone(), segs, 0.0, None, 0, None);
    let next = |id: u64| loop {
        let f = h.frames.recv_timeout(std::time::Duration::from_secs(20)).expect("kein Bild");
        if f.seek_id == id {
            return f;
        }
    };
    h.cmd.send(PreviewCmd::SeekTime { ms: 0.0, exact: false, id: 1 }).unwrap();
    let mut f = next(1);
    let mut seen = vec![f.key_t0];
    for id in 2..(vobus as u64 + 1) {
        h.cmd.send(PreviewCmd::NextKey { after: f.key_t0, id }).unwrap();
        f = next(id);
        assert!(f.key_t0 > seen[seen.len() - 1], "Schritt {id}: {} nach {}", f.key_t0, seen[seen.len() - 1]);
        assert!((f.time_ms - f.key_t0).abs() < 1.0, "nicht am Schlüsselbild: {} / {}", f.time_ms, f.key_t0);
        seen.push(f.key_t0);
    }
    assert_eq!(seen.len(), vobus, "nicht jede VOBU erreicht");
    // Am Ende bleibt es bei der letzten
    h.cmd.send(PreviewCmd::NextKey { after: f.key_t0, id: 99_999 }).unwrap();
    assert_eq!(next(99_999).key_t0, f.key_t0);
    drop(h);
    let _ = std::fs::remove_dir_all(&w);
}

#[test]
fn timeline_audio_peaks() {
    use discslim::engine::audio::{Codec, TrackChoice};
    use discslim::engine::preview::{audio_peaks, title_segments, PEAK_MS};
    let w = work("tonspur");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let t = &disc.titles[ti];
    let a = t.audio.iter().find(|a| Codec::of(&a.attr).is_some()).expect("keine Tonspur");
    let track = TrackChoice { phys: a.phys, codec: Codec::of(&a.attr).unwrap(), channels: a.attr.channels };
    let segs = title_segments(&disc, ti, 0, t.chapters.len() - 1);
    let mut calls = 0;
    let levels = audio_peaks(&disc.source, &segs, &track, &mut |_, _| {
        calls += 1;
        true
    })
    .expect("kein Lautstärkeverlauf");
    assert!(calls >= 1);
    let peaks = &levels.peak;
    let expect = (t.ms as f64 / PEAK_MS) as usize;
    assert!(peaks.len() >= expect && peaks.len() <= expect + 2, "{} Werte statt etwa {expect}", peaks.len());
    assert_eq!(levels.rms.len(), peaks.len());
    let loud = peaks.iter().filter(|p| **p > 100).count();
    assert!(loud > 0, "nur Stille im Verlauf");
    // Der mittlere Pegel liegt nie über dem Spitzenpegel und ist bei Ton nicht null
    assert!(levels.rms.iter().zip(peaks).all(|(r, p)| r <= p));
    assert!(levels.rms.iter().any(|r| *r > 50));
    // Abbrechen liefert kein Ergebnis
    assert!(audio_peaks(&disc.source, &segs, &track, &mut |_, _| false).is_none());
    let _ = std::fs::remove_dir_all(&w);
}

#[test]
fn custom_chapter_marks() {
    let w = work("kapitel");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let t = &disc.titles[ti];
    let last = t.chapters.len() - 1;
    let total = t.ms;
    assert!(total > 6_000, "Beispieltitel zu kurz: {total}");

    // 1) Eigene Marken ohne Schnitt
    let marks = vec![total / 4, total / 2, total * 3 / 4];
    let mut e = ReauthorEntry::new(ti, 0, last, ItemSettings::default());
    e.chapter_marks = Some(marks.clone());
    assert_eq!(e.chapter_count(&disc), 4);
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    plan.reauthor.push(e.clone());
    let out = w.join("marken");
    run_backup(open_analysed(&src), plan, Output::Folder(out.clone()));
    let vdir = out.join("VIDEO_TS");
    check_cells(&vdir);
    let re = open_analysed(&vdir);
    let ch = &re.titles[0].chapters;
    println!("Kapitel: {:?}, gewünscht 0 + {marks:?}", ch.iter().map(|c| c.start_ms).collect::<Vec<_>>());
    assert_eq!(ch.len(), 4, "drei Marken ergeben vier Kapitel");
    for (c, m) in ch.iter().skip(1).zip(&marks) {
        assert!(c.start_ms.abs_diff(*m) <= 1_100, "Kapitel bei {} statt {m}", c.start_ms);
    }
    assert!(re.titles[0].ms.abs_diff(total) <= 1_000, "Länge {} statt {total}", re.titles[0].ms);

    // 2) Marken mit Schnitt: Zeiten verschieben sich um den Anfang, Marken außerhalb entfallen.
    let cut_in = total / 8;
    let cut_out = total * 5 / 8;
    e.cut = Cut { start_ms: Some(cut_in), end_ms: Some(cut_out), exact: false, remove: false };
    e.chapter_marks = Some(vec![total / 16, total / 4, total / 2, total * 3 / 4]);
    let want = e.output_marks(&disc).unwrap();
    assert_eq!(want.len(), 2, "nur die Marken im Schnitt bleiben");
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    plan.reauthor.push(e);
    let out = w.join("marken_schnitt");
    run_backup(open_analysed(&src), plan, Output::Folder(out.clone()));
    let vdir = out.join("VIDEO_TS");
    check_cells(&vdir);
    let re = open_analysed(&vdir);
    assert_eq!(re.titles[0].chapters.len(), 3);

    // 3) Ohne eigene Marken bleiben die Kapitel der DVD.
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    plan.reauthor.push(ReauthorEntry::new(ti, 0, last, ItemSettings::default()));
    let out = w.join("original");
    run_backup(open_analysed(&src), plan, Output::Folder(out.clone()));
    let re = open_analysed(&out.join("VIDEO_TS"));
    assert_eq!(re.titles[0].chapters.len(), t.chapters.len());
}

/// "An Schnitten Kapitelmarken einfügen": alle Einträge in einem Titel, jeder beginnt ein Kapitel.
#[test]
fn chapters_at_cuts() {
    let w = work("kapitel_schnitte");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let t = &disc.titles[ti];
    let last = t.chapters.len() - 1;
    let total = t.ms;
    // Drei Ausschnitte in anderer Reihenfolge, einer bildgenau, einer mit eigener Marke
    let parts = [(total / 2, total * 3 / 4, false), (500, total / 4, true), (total * 3 / 4, total, false)];
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    plan.chapters_at_cuts = true;
    let mut lens = Vec::new();
    for (k, (a, b, exact)) in parts.iter().enumerate() {
        let mut e = ReauthorEntry::new(ti, 0, last, ItemSettings::default());
        e.cut = Cut { start_ms: Some(*a), end_ms: Some(*b), exact: *exact, remove: false };
        if k == 2 {
            e.chapter_marks = Some(vec![a + (b - a) / 2]);
        }
        lens.push(b - a);
        plan.reauthor.push(e);
    }
    assert_eq!(plan.title_groups(&disc), vec![vec![0, 1, 2]]);
    let out = w.join("ein_titel");
    let s = run_backup(open_analysed(&src), plan, Output::Folder(out.clone()));
    let vdir = out.join("VIDEO_TS");
    check_cells(&vdir);
    let re = open_analysed(&vdir);
    assert_eq!(re.titles.len(), 1, "ein Titel");
    let starts: Vec<u64> = re.titles[0].chapters.iter().map(|c| c.start_ms).collect();
    println!("Kapitel: {starts:?}, Längen {lens:?}, Prüfung {:?}", s.check);
    assert_eq!(starts.len(), 4, "drei Schnitte und eine eigene Marke");
    let want = [0, lens[0], lens[0] + lens[1], lens[0] + lens[1] + lens[2] / 2];
    for (c, m) in starts.iter().zip(want) {
        assert!(c.abs_diff(m) <= 1_100, "Kapitel bei {c} statt {m}");
    }
    let sum: u64 = lens.iter().sum();
    assert!(re.titles[0].ms.abs_diff(sum) <= 1_500, "Länge {} statt {sum}", re.titles[0].ms);
    let check = s.check.expect("Prüfung fehlt");
    assert!(check.is_clean(), "{check:?}");

    // Ohne die Option: drei Titel
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    for _ in 0..3 {
        plan.reauthor.push(ReauthorEntry::new(ti, 0, last, ItemSettings::default()));
    }
    assert_eq!(plan.title_groups(&disc).len(), 3);
}

/// Schnittmodus „Ausschneiden“: Das Stück zwischen den Marken entfällt, der Rest davor und
/// danach bleibt ein Titel ohne zusätzliches Kapitel an der Nahtstelle. Blenden: am Anfang
/// und Ende wie gewohnt, dazu eine eigene an der Nahtstelle.
#[test]
fn cut_out_middle_piece() {
    let w = work("ausschneiden");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let t = &disc.titles[ti];
    let last = t.chapters.len() - 1;
    let total = t.ms;
    let (a, b) = (total * 2 / 5, total * 3 / 5);
    let mut e = ReauthorEntry::new(ti, 0, last, ItemSettings::default());
    e.cut = Cut { start_ms: Some(a), end_ms: Some(b), exact: true, remove: true };
    e.fade = Fades { fade_in: FadeKind::White, seam: FadeKind::Black, seam_ms: 1_500, ..Default::default() };
    // Marken davor, im entfernten Stück und danach
    e.chapter_marks = Some(vec![a / 2, (a + b) / 2, b + (total - b) / 2]);
    assert_eq!(e.cut.kept_ranges(total), vec![(0, a), (b, total)]);
    assert_eq!(e.cut.kept_ms(total), a + total - b);
    assert!(e.cut.is_trim(total));
    // Die Marke im entfernten Stück entfällt, die danach rückt um dessen Länge nach vorn
    assert_eq!(e.output_marks(&disc).unwrap(), vec![a / 2, a + (total - b) / 2]);
    assert_eq!(e.chapter_count(&disc), 3);

    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    plan.reauthor.push(e.clone());
    assert_eq!(plan.title_groups(&disc).len(), 1);
    let x = plan.expanded(&disc);
    assert_eq!(x.reauthor.len(), 2);
    assert_eq!((x.reauthor[0].cut.start_ms, x.reauthor[0].cut.end_ms), (Some(0), Some(a)));
    assert_eq!((x.reauthor[1].cut.start_ms, x.reauthor[1].cut.end_ms), (Some(b), Some(total)));
    assert!(x.reauthor.iter().all(|p| !p.cut.remove && p.fade.seam == FadeKind::None));
    // Nahtblende: Ausblenden am Ende des ersten, Einblenden am Anfang des zweiten Teils
    let (f0, f1) = (x.reauthor[0].fade, x.reauthor[1].fade);
    assert_eq!((f0.fade_in, f0.fade_out, f0.out_ms()), (FadeKind::White, FadeKind::Black, 1_500.0));
    assert_eq!((f1.fade_in, f1.fade_out, f1.in_ms()), (FadeKind::Black, FadeKind::None, 1_500.0));
    assert!(x.joins_prev(1));
    assert_eq!(x.title_groups(&disc), vec![vec![0, 1]]);

    let out = w.join("dvd");
    let s = run_backup(open_analysed(&src), plan.clone(), Output::Folder(out.clone()));
    let vdir = out.join("VIDEO_TS");
    check_cells(&vdir);
    let re = open_analysed(&vdir);
    assert_eq!(re.titles.len(), 1, "ein Titel");
    let starts: Vec<u64> = re.titles[0].chapters.iter().map(|c| c.start_ms).collect();
    println!("Kapitel {starts:?}, Länge {} statt {}", re.titles[0].ms, a + total - b);
    assert_eq!(starts.len(), 3, "zwei Marken, keine an der Nahtstelle");
    assert!(re.titles[0].ms.abs_diff(a + total - b) <= 1_000, "Länge {}", re.titles[0].ms);
    assert!(s.check.expect("Prüfung fehlt").is_clean());
    // Bild: an der Nahtstelle schwarz, davor und danach hell
    let rt = longest_title(&re);
    let before = brightness(&re, rt, a as f64 - 3_000.0);
    let seam = brightness(&re, rt, a as f64 - 60.0);
    let after = brightness(&re, rt, a as f64 + 3_000.0);
    println!("Helligkeit vor {before:.0}, Naht {seam:.0}, danach {after:.0}");
    assert!(seam < 25.0 && before > seam + 30.0 && after > seam + 30.0);

    // Stück am Anfang: nur der Teil danach bleibt, mit der Ausblende des Eintrags
    let mut p = plan.clone();
    p.reauthor[0].cut = Cut { start_ms: Some(0), end_ms: Some(a), exact: false, remove: true };
    p.reauthor[0].fade.fade_out = FadeKind::White;
    let x = p.expanded(&disc);
    assert_eq!(x.reauthor.len(), 1);
    assert_eq!((x.reauthor[0].cut.start_ms, x.reauthor[0].fade.fade_in, x.reauthor[0].fade.fade_out), (Some(a), FadeKind::White, FadeKind::White));
    // Vorbelegte Marken am Rand (neuer Eintrag) und Umschalten auf „Ausschneiden“: nichts
    // wird entfernt, die Größe bleibt; nur eine Marke: ebenso
    p.reauthor[0].cut = Cut { remove: true, ..Cut::whole(total, false) };
    assert!(!p.reauthor[0].cut.is_trim(total));
    assert_eq!(entry_kept_fraction(&disc, &p.reauthor[0]), 1.0);
    let x = p.expanded(&disc);
    assert_eq!(x.reauthor.len(), 1);
    assert_eq!(x.reauthor[0].cut.kept_ms(total), total);
    p.reauthor[0].cut = Cut { start_ms: Some(a), end_ms: None, exact: false, remove: true };
    assert_eq!(p.reauthor[0].cut.kept_ranges(total), vec![(0, total)]);
    // Ohne den Modus bleiben Projektdateien wie bisher
    let json = serde_json::to_string(&ReauthorEntry::new(ti, 0, last, ItemSettings::default())).unwrap();
    assert!(!json.contains("remove") && !json.contains("seam") && !json.contains("joined"));
    let _ = std::fs::remove_dir_all(&w);
}

/// Liest ein EBML-Element: (ID, Länge des Kopfes, Länge des Inhalts).
fn ebml_el(d: &[u8], at: usize) -> (u32, usize, usize) {
    let read = |at: usize, keep_marker: bool| -> (u64, usize) {
        let first = d[at];
        let len = first.leading_zeros() as usize + 1;
        let mut v = if keep_marker { u64::from(first) } else { u64::from(first & (0xFFu16 >> len) as u8) };
        for k in 1..len {
            v = (v << 8) | u64::from(d[at + k]);
        }
        (v, len)
    };
    let (id, il) = read(at, true);
    let (size, sl) = read(at + il, false);
    (id as u32, il + sl, size as usize)
}

/// Kinder eines Elements: (ID, Lage des Elements, Lage des Inhalts, Länge des Inhalts).
fn ebml_children(d: &[u8], from: usize, to: usize) -> Vec<(u32, usize, usize, usize)> {
    let mut out = Vec::new();
    let mut at = from;
    while at < to {
        let (id, hl, len) = ebml_el(d, at);
        out.push((id, at, at + hl, len));
        at += hl + len;
    }
    assert_eq!(at, to, "Elemente laufen über das Ende hinaus");
    out
}

fn ebml_uint(d: &[u8], at: usize, len: usize) -> u64 {
    d[at..at + len].iter().fold(0, |v, b| (v << 8) | u64::from(*b))
}

/// Prüft den Aufbau einer MKV-Datei; liefert Kapitelzeiten (ms), Videoblöcke, Tonblöcke und Dauer (ms).
fn check_mkv(path: &Path) -> (Vec<u64>, usize, usize, f64) {
    let d = std::fs::read(path).unwrap();
    let top = ebml_children(&d, 0, d.len());
    assert_eq!(top[0].0, 0x1A45_DFA3, "EBML-Kopf");
    let seg = top.iter().find(|e| e.0 == 0x1853_8067).expect("Segment");
    assert_eq!(seg.2 + seg.3, d.len(), "Segmentlänge");
    let seg_start = seg.2;
    let kids = ebml_children(&d, seg.2, seg.2 + seg.3);
    // Wegweiser zeigt auf die richtigen Elemente
    let head = kids.iter().find(|e| e.0 == 0x114D_9B74).expect("SeekHead");
    for s in ebml_children(&d, head.2, head.2 + head.3) {
        let parts = ebml_children(&d, s.2, s.2 + s.3);
        let id = ebml_uint(&d, parts[0].2, parts[0].3) as u32;
        let pos = ebml_uint(&d, parts[1].2, parts[1].3) as usize;
        assert_eq!(ebml_el(&d, seg_start + pos).0, id, "Wegweiser für {id:X}");
    }
    let info = kids.iter().find(|e| e.0 == 0x1549_A966).expect("Info");
    let dur = ebml_children(&d, info.2, info.2 + info.3).into_iter().find(|e| e.0 == 0x4489).expect("Dauer");
    let duration = f64::from_be_bytes(d[dur.2..dur.2 + 8].try_into().unwrap());
    let mut chapters = Vec::new();
    if let Some(ch) = kids.iter().find(|e| e.0 == 0x1043_A770) {
        for ed in ebml_children(&d, ch.2, ch.2 + ch.3) {
            for atom in ebml_children(&d, ed.2, ed.2 + ed.3).into_iter().filter(|e| e.0 == 0xB6) {
                let start = ebml_children(&d, atom.2, atom.2 + atom.3).into_iter().find(|e| e.0 == 0x91).unwrap();
                chapters.push(ebml_uint(&d, start.2, start.3) / 1_000_000);
            }
        }
    }
    let (mut video, mut audio) = (0, 0);
    let mut times: Vec<i64> = Vec::new();
    let mut last_cluster = None;
    let clusters: Vec<_> = kids.iter().filter(|e| e.0 == 0x1F43_B675).collect();
    for c in &clusters {
        for b in ebml_children(&d, c.2, c.2 + c.3) {
            match b.0 {
                0xE7 => {
                    let t = ebml_uint(&d, b.2, b.3);
                    assert!(last_cluster.is_none_or(|l| t >= l), "Cluster-Zeiten laufen rückwärts");
                    last_cluster = Some(t);
                }
                0xA3 => match d[b.2] {
                    0x81 => {
                        video += 1;
                        let rel = i16::from_be_bytes([d[b.2 + 1], d[b.2 + 2]]);
                        times.push(last_cluster.unwrap_or(0) as i64 + i64::from(rel));
                    }
                    // Ton: alle weiteren Spuren mit einfachen Blöcken (Untertitel stehen in Blockgruppen)
                    0x82..=0x89 => audio += 1,
                    x => panic!("unbekannte Spur {x:X}"),
                },
                _ => {}
            }
        }
    }
    // Bildzeiten: sortiert ein gleichmäßiges Raster (40 ms bei PAL), keine doppelten
    times.sort_unstable();
    // Üblicher Abstand (Median): 40 ms bei PAL, 33/34 ms bei NTSC
    let mut steps: Vec<i64> = times.windows(2).map(|w| w[1] - w[0]).collect();
    steps.sort_unstable();
    let step = steps.get(steps.len() / 2).copied().unwrap_or(40);
    let ok = (step - 1)..=(step + 1);
    let odd: Vec<(i64, i64)> = times.windows(2).filter(|w| !ok.contains(&(w[1] - w[0]))).map(|w| (w[0], w[1] - w[0])).collect();
    println!("Bildabstände außerhalb {ok:?} ms: {odd:?}");
    assert!(odd.len() <= 20, "Bildzeiten unregelmäßig: {odd:?}");
    // Cues zeigen auf Cluster
    let cues = kids.iter().find(|e| e.0 == 0x1C53_BB6B).expect("Cues");
    for cp in ebml_children(&d, cues.2, cues.2 + cues.3) {
        let tp = ebml_children(&d, cp.2, cp.2 + cp.3).into_iter().find(|e| e.0 == 0xB7).unwrap();
        let pos = ebml_children(&d, tp.2, tp.2 + tp.3).into_iter().find(|e| e.0 == 0xF1).unwrap();
        assert_eq!(ebml_el(&d, seg_start + ebml_uint(&d, pos.2, pos.3) as usize).0, 0x1F43_B675, "Cue zeigt nicht auf einen Cluster");
    }
    (chapters, video, audio, duration)
}

/// Export als Einzeldateien: je Eintrag eine Datei, Fortschritt steigt bis zum Ende.
#[test]
fn separate_files() {
    let w = work("einzeln");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = Arc::new(open_analysed(&src));
    let ti = longest_title(&disc);
    let last = disc.titles[ti].chapters.len() - 1;
    let total = disc.titles[ti].ms;
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    for (a, b) in [(0, total / 3), (total / 3, total * 2 / 3)] {
        let mut e = ReauthorEntry::new(ti, 0, last, ItemSettings::default());
        e.cut = Cut { start_ms: Some(a), end_ms: Some(b), exact: false, remove: false };
        plan.reauthor.push(e);
    }
    let names = ["Teil eins", "Teil zwei"];
    let reqs: Vec<BackupRequest> = (0..2)
        .map(|i| {
            let only: Vec<bool> = (0..2).map(|k| k == i).collect();
            let p = plan.for_single_file(&disc, &only, false);
            let path = w.join(format!("{}.mkv", names[i]));
            BackupRequest { disc: disc.clone(), plan: p, output: Output::Mkv { path }, deep_analysis: i == 0 }
        })
        .collect();
    let (tx, rx) = channel();
    discslim::engine::backup::run_many(reqs, tx, Arc::new(AtomicBool::new(false)));
    let mut second = false;
    let mut summary = None;
    for m in rx.iter() {
        match m {
            BackupMsg::Progress { fraction, .. } => assert!(fraction <= 1.0001, "Fortschritt {fraction}"),
            BackupMsg::Stage(t) => second |= t.starts_with("Datei 2 von 2") || t.starts_with("File 2 of 2"),
            BackupMsg::Done(s) => summary = Some(s),
            BackupMsg::Failed(e) => panic!("fehlgeschlagen: {e}"),
            BackupMsg::Cancelled => panic!("abgebrochen"),
        }
    }
    let s = summary.expect("keine Rückmeldung");
    assert_eq!(s.files, 2);
    assert_eq!(s.path, w);
    assert!(second, "keine Stufe für die zweite Datei");
    for n in names {
        let (_, video, _, duration) = check_mkv(&w.join(format!("{n}.mkv")));
        assert!(video > 0 && duration > (total / 3) as f64 * 0.8, "{n}: {video} Bilder, {duration} ms");
    }
}

/// MKV-Ausgabe: Kapitel an den Schnitten und an eigenen Marken.
#[test]
fn mkv_with_chapters() {
    let w = work("mkv");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let t = &disc.titles[ti];
    let last = t.chapters.len() - 1;
    let total = t.ms;
    let parts = [(total / 2, total * 3 / 4, false), (500, total / 4, true), (total * 3 / 4, total, false)];
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    plan.chapters_at_cuts = true;
    // Inhalt mit PNG-Kennung genügt: eingebettet wird unverändert
    let cover = w.join("bild.png");
    let cover_data = [&[0x89u8, b'P', b'N', b'G', 13, 10, 26, 10][..], &[7u8; 300][..]].concat();
    std::fs::write(&cover, &cover_data).unwrap();
    plan.mkv_cover = Some(cover);
    let mut lens = Vec::new();
    for (k, (a, b, exact)) in parts.iter().enumerate() {
        let mut e = ReauthorEntry::new(ti, 0, last, ItemSettings::default());
        e.cut = Cut { start_ms: Some(*a), end_ms: Some(*b), exact: *exact, remove: false };
        e.name = (k > 0).then(|| format!("Szene {k} ä"));
        if k == 2 {
            e.chapter_marks = Some(vec![a + (b - a) / 2]);
        }
        lens.push(b - a);
        plan.reauthor.push(e);
    }
    let out = w.join("film.mkv");
    let s = run_backup(open_analysed(&src), plan.clone(), Output::Mkv { path: out.clone() });
    assert!(!w.join("film.mkv-arbeitsdatei.vob").exists(), "Arbeitsdatei bleibt liegen");
    let (chapters, video, audio, duration) = check_mkv(&out);
    println!("Kapitel {chapters:?}, {video} Bilder, {audio} Tonblöcke, {duration} ms, Prüfung {:?}", s.check);
    let want = [0, lens[0], lens[0] + lens[1], lens[0] + lens[1] + lens[2] / 2];
    assert_eq!(chapters.len(), 4, "drei Schnitte und eine eigene Marke");
    for (c, m) in chapters.iter().zip(want) {
        assert!(c.abs_diff(m) <= 600, "Kapitel bei {c} statt {m}");
    }
    // Benannte Einträge geben ihrem Kapitel den Namen, die übrigen zählen durch
    let d = std::fs::read(&out).unwrap();
    let has = |t: &[u8]| d.windows(t.len()).any(|x| x == t);
    for n in ["Kapitel 1", "Szene 1 ä", "Szene 2 ä", "Kapitel 4"] {
        assert!(has(n.as_bytes()), "Kapitelname {n} fehlt");
    }
    assert!(!has(b"Kapitel 2") && !has(b"Kapitel 3"));
    assert!(has(b"cover.png") && has(b"image/png") && has(&cover_data), "Titelbild fehlt");
    let sum: u64 = lens.iter().sum();
    assert!((duration - sum as f64).abs() < 1_000.0, "Dauer {duration} statt {sum}");
    // 25 Bilder je Sekunde (PAL)
    assert!((video as f64 - sum as f64 / 40.0).abs() < 30.0, "{video} Bilder");

    // Ohne die Option: Jeder Eintrag beginnt trotzdem ein Kapitel (wie jeder Eintrag beim
    // DVD-Ordner ein eigener Titel wird), dazu die eigene Marke.
    plan.chapters_at_cuts = false;
    let out = w.join("ohne.mkv");
    run_backup(open_analysed(&src), plan, Output::Mkv { path: out.clone() });
    let (chapters, ..) = check_mkv(&out);
    assert_eq!(chapters.len(), 4, "{chapters:?}");
    for (c, m) in chapters.iter().zip(want) {
        assert!(c.abs_diff(m) <= 600, "Kapitel bei {c} statt {m}");
    }

    // Ausgeschnittenes Stück: Die beiden Teile laufen nahtlos weiter, ohne Kapitel an der
    // Nahtstelle; mit „An Schnitten“ beginnt dort eines.
    let mut e = ReauthorEntry::new(ti, 0, last, ItemSettings::default());
    e.cut = Cut { start_ms: Some(total / 3), end_ms: Some(total * 2 / 3), exact: false, remove: true };
    e.chapter_marks = Some(Vec::new());
    for (at_cuts, want_n) in [(false, 1), (true, 2)] {
        let mut plan = Plan::new(NO_TARGET);
        plan.mode = Mode::Reauthor;
        plan.chapters_at_cuts = at_cuts;
        plan.reauthor.push(e.clone());
        let out = w.join(format!("ausgeschnitten_{at_cuts}.mkv"));
        run_backup(open_analysed(&src), plan, Output::Mkv { path: out.clone() });
        let (chapters, ..) = check_mkv(&out);
        assert_eq!(chapters.len(), want_n, "An Schnitten {at_cuts}: {chapters:?}");
    }
}

/// Spuren einer MKV-Datei: (Nummer, Art, Codec, Sprache) und Blöcke je Spur.
fn mkv_tracks(path: &Path) -> (Vec<(u64, u64, String, String)>, std::collections::BTreeMap<u8, usize>) {
    let d = std::fs::read(path).unwrap();
    let top = ebml_children(&d, 0, d.len());
    let seg = top.iter().find(|e| e.0 == 0x1853_8067).unwrap();
    let kids = ebml_children(&d, seg.2, seg.2 + seg.3);
    let tracks = kids.iter().find(|e| e.0 == 0x1654_AE6B).unwrap();
    let mut out = Vec::new();
    for t in ebml_children(&d, tracks.2, tracks.2 + tracks.3) {
        let f = ebml_children(&d, t.2, t.2 + t.3);
        let num = f.iter().find(|e| e.0 == 0xD7).map(|e| ebml_uint(&d, e.2, e.3)).unwrap();
        let kind = f.iter().find(|e| e.0 == 0x83).map(|e| ebml_uint(&d, e.2, e.3)).unwrap();
        let s = |id: u32| f.iter().find(|e| e.0 == id).map(|e| String::from_utf8_lossy(&d[e.2..e.2 + e.3]).to_string()).unwrap_or_default();
        out.push((num, kind, s(0x86), s(0x22_B59C)));
    }
    let mut blocks = std::collections::BTreeMap::new();
    for c in kids.iter().filter(|e| e.0 == 0x1F43_B675) {
        for b in ebml_children(&d, c.2, c.2 + c.3) {
            let at = match b.0 {
                0xA3 => b.2,
                0xA0 => ebml_children(&d, b.2, b.2 + b.3).into_iter().find(|e| e.0 == 0xA1).unwrap().2,
                _ => continue,
            };
            *blocks.entry(d[at] & 0x7F).or_insert(0) += 1;
        }
    }
    (out, blocks)
}

/// MKV-Ausgabe mit allen Tonspuren und Untertiteln, samt Sprachen.
#[test]
fn mkv_with_all_tracks() {
    let w = work("mkv-spuren");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let t = &disc.titles[ti];
    assert!(t.audio.len() >= 2 && !t.subs.is_empty(), "Beispiel-DVD sollte zwei Tonspuren und Untertitel haben");
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    plan.reauthor.push(ReauthorEntry::new(ti, 0, t.chapters.len() - 1, ItemSettings::default()));
    let out = w.join("alle.mkv");
    run_backup(open_analysed(&src), plan.clone(), Output::Mkv { path: out.clone() });
    assert!(!w.join("alle.mkv-arbeitsdatei.vob").exists(), "Arbeitsdatei bleibt liegen");
    let (tracks, blocks) = mkv_tracks(&out);
    println!("Spuren {tracks:?}, Blöcke {blocks:?}");
    let audio: Vec<_> = tracks.iter().filter(|t| t.1 == 2).collect();
    let subs: Vec<_> = tracks.iter().filter(|t| t.1 == 0x11).collect();
    assert_eq!(audio.len(), t.audio.len(), "alle Tonspuren");
    assert_eq!(audio.iter().map(|t| t.3.as_str()).collect::<Vec<_>>(), vec!["ger", "eng"]);
    assert_eq!(subs.len(), t.subs.len(), "alle Untertitel");
    assert!(subs.iter().all(|s| s.2 == "S_VOBSUB"));
    assert_eq!(subs[0].3, "ger");
    for tr in &tracks {
        assert!(blocks.get(&(tr.0 as u8)).copied().unwrap_or(0) > 0, "Spur {} ({}) ohne Daten", tr.0, tr.2);
    }
    // Abgewählte zweite Tonspur und Untertitel fehlen dann
    let mut p2 = plan;
    let second = t.audio[1].phys as usize;
    p2.reauthor[0].settings.audio[second] = false;
    p2.reauthor[0].settings.subs = [false; 32];
    let out2 = w.join("eine.mkv");
    run_backup(open_analysed(&src), p2, Output::Mkv { path: out2.clone() });
    let (tracks, _) = mkv_tracks(&out2);
    assert_eq!(tracks.iter().filter(|t| t.1 == 2).count(), 1, "{tracks:?}");
    assert_eq!(tracks.iter().filter(|t| t.1 == 0x11).count(), 0, "{tracks:?}");
}

/// Mittlere Farbe (R, G, B) des Bildes an einer Stelle eines Titels.
fn frame_rgb(disc: &Disc, title: usize, ms: f64) -> [f64; 3] {
    use discslim::engine::preview::{self, PreviewCmd};
    let last = disc.titles[title].chapters.len() - 1;
    let seg = preview::title_segments(disc, title, 0, last);
    let h = preview::spawn(disc.source.clone(), seg, 0.0, None, 0, None);
    h.cmd.send(PreviewCmd::SeekTime { ms, exact: true, id: 1 }).unwrap();
    loop {
        let f = h.frames.recv_timeout(std::time::Duration::from_secs(10)).expect("kein Bild");
        if f.seek_id == 1 && !f.eos {
            let mut acc = [0f64; 3];
            let mut n = 0.0;
            for c in f.rgba.chunks_exact(4) {
                for k in 0..3 {
                    acc[k] += f64::from(c[k]);
                }
                n += 1.0;
            }
            return acc.map(|v| v / n);
        }
    }
}

/// Mittlere Helligkeit (0..255) des Bildes an einer Stelle eines Titels.
fn brightness(disc: &Disc, title: usize, ms: f64) -> f64 {
    use discslim::engine::preview::{self, PreviewCmd};
    let last = disc.titles[title].chapters.len() - 1;
    let seg = preview::title_segments(disc, title, 0, last);
    let h = preview::spawn(disc.source.clone(), seg, 0.0, None, 0, None);
    h.cmd.send(PreviewCmd::SeekTime { ms, exact: true, id: 1 }).unwrap();
    loop {
        let f = h.frames.recv_timeout(std::time::Duration::from_secs(10)).expect("kein Bild");
        if f.seek_id == 1 && !f.eos {
            let px = f.rgba.chunks_exact(4);
            let n = px.len() as f64;
            return px.map(|c| (u32::from(c[0]) + u32::from(c[1]) + u32::from(c[2])) as f64 / 3.0).sum::<f64>() / n;
        }
    }
}

/// Pegel (Effektivwert, 16 Bit) der ersten LPCM-Spur je Paket, mit Zeit ab Titelbeginn (ms).
fn audio_levels(vdir: &Path) -> Vec<(f64, f64)> {
    use discslim::engine::audio::{audio_pes, Codec, TrackChoice};
    let track = TrackChoice { phys: 0, codec: Codec::Lpcm, channels: 2 };
    let mut files: Vec<PathBuf> = std::fs::read_dir(vdir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let n = p.file_name().unwrap().to_string_lossy().to_uppercase();
            n.starts_with("VTS_01_") && n.ends_with(".VOB") && !n.ends_with("_0.VOB")
        })
        .collect();
    files.sort();
    let mut base: Option<u64> = None;
    let mut next = 0.0;
    let mut out = Vec::new();
    for f in files {
        let data = std::fs::read(f).unwrap();
        for s in data.chunks_exact(SECTOR) {
            if base.is_none() && classify(s) == Stream::Nav {
                base = Some(u64::from(be32(s, PCI_OFF + 12)));
            }
            let Some(p) = audio_pes(s, &track) else { continue };
            let t = match (p.pts, base) {
                (Some(pts), Some(b)) => (pts as f64 - b as f64) / 90.0,
                _ => next,
            };
            let vals: Vec<f64> = p.data.chunks_exact(2).map(|c| f64::from(i16::from_be_bytes([c[0], c[1]]))).collect();
            let n = vals.len() / 2;
            next = t + n as f64 / 48.0;
            if n > 0 {
                let rms = (vals.iter().map(|v| v * v).sum::<f64>() / vals.len() as f64).sqrt();
                out.push((t + n as f64 / 96.0, rms));
            }
        }
    }
    out
}

#[test]
fn fades_at_cut_points() {
    let w = work("blende");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let last = disc.titles[ti].chapters.len() - 1;
    let (cut_in, cut_out) = (4_000u64, 20_000u64);

    // (bildgenau, Ton mitblenden)
    for (exact, audio) in [(true, true), (false, true), (true, false)] {
        let mut e = ReauthorEntry::new(ti, 0, last, ItemSettings::default());
        e.cut = Cut { start_ms: Some(cut_in), end_ms: Some(cut_out), exact, remove: false };
        // Einblende 1,5 s, Ausblende 3 s
        e.fade = Fades { fade_in: FadeKind::Black, fade_out: FadeKind::White, ms: 1_500, ms_out: 3_000, audio, ..Default::default() };
        let mut plan = Plan::new(NO_TARGET);
        plan.mode = Mode::Reauthor;
        plan.reauthor.push(e);
        let out = w.join(format!("blende_{exact}_{audio}"));
        run_backup(open_analysed(&src), plan, Output::Folder(out.clone()));
        let vdir = out.join("VIDEO_TS");
        check_cells(&vdir);
        let re = open_analysed(&vdir);
        let len = re.titles[0].ms as f64;
        let first = brightness(&re, 0, 0.0);
        let quarter = brightness(&re, 0, 600.0);
        let mid = brightness(&re, 0, len / 2.0);
        let end = brightness(&re, 0, len - 60.0);
        let reference = brightness(&disc, ti, cut_in as f64 + len / 2.0);
        println!("bildgenau={exact}: Anfang {first:.0}, nach 0,6 s {quarter:.0}, Mitte {mid:.0} (Quelle {reference:.0}), Ende {end:.0}");
        assert!((mid - reference).abs() < 12.0, "Mitte verändert: {mid} statt {reference}");
        let lv = audio_levels(&vdir);
        let level = |a: f64, b: f64| {
            let v: Vec<f64> = lv.iter().filter(|(t, _)| *t >= a && *t < b).map(|x| x.1).collect();
            assert!(!v.is_empty(), "kein Ton zwischen {a} und {b} ms");
            (v.iter().map(|x| x * x).sum::<f64>() / v.len() as f64).sqrt()
        };
        let a_first = level(0.0, 100.0);
        let a_ramp = level(600.0, 800.0);
        let a_mid = level(len / 2.0 - 500.0, len / 2.0 + 500.0);
        let a_end = level(len - 100.0, len);
        println!("Ton: Anfang {a_first:.0}, 0,6-0,8 s {a_ramp:.0}, Mitte {a_mid:.0}, Ende {a_end:.0}");
        assert!(a_mid > 2_500.0, "Ton in der Mitte zu leise: {a_mid}");
        // Mini-Blende: Das allererste Tonpaket (etwa 10 ms) beginnt weich, gleich danach volle Lautstärke.
        let a_click = level(-50.0, 12.0);
        let a_after = level(30.0, 100.0);
        println!("Mini-Blende: erstes Paket {a_click:.0}, danach {a_after:.0}");
        assert!(a_click < a_mid * 0.8, "Ton beginnt hart: {a_click}");
        if !exact {
            // Schnitt an Bildgruppen: eingestellte Blenden wirken nicht, nichts wird neu kodiert
            assert!(first > 40.0 && end < 200.0, "Blende trotz Schnitt an Bildgruppen: {first} / {end}");
            assert!(a_first > 2_500.0 && a_end > 2_500.0, "Ton geblendet: {a_first} / {a_end}");
            continue;
        }
        // Bild: aus Schwarz, nach Weiß; Ton: still am Anfang und Ende
        assert!(first < 30.0, "Anfang nicht schwarz: {first}");
        assert!(quarter > first + 10.0 && quarter < mid, "Einblenden fehlt: {quarter}");
        assert!(end > 200.0, "Ende nicht weiß: {end}");
        // 2 s vor dem Ende läuft nur die längere Ausblende schon (1,5 s wäre dort noch nicht)
        let late = brightness(&re, 0, len - 2_000.0);
        let late_ref = brightness(&disc, ti, cut_in as f64 + len - 2_000.0);
        println!("2 s vor Ende: {late:.0} (Quelle {late_ref:.0})");
        assert!(late > late_ref + 10.0, "Ausblende-Dauer nicht getrennt: {late} statt über {late_ref}");
        if !audio {
            // Ton-Blende nicht zugeschaltet: Ton in voller Lautstärke bis zum Rand
            assert!(a_first > 2_500.0 && a_end > 2_500.0, "Ton geblendet, obwohl abgeschaltet: {a_first} / {a_end}");
            continue;
        }
        assert!(a_first < 300.0, "Ton am Anfang nicht still: {a_first}");
        assert!(a_ramp > 600.0 && a_ramp < a_mid * 0.75, "Ton blendet nicht ein: {a_ramp}");
        assert!(a_end < 300.0, "Ton am Ende nicht still: {a_end}");
        {
            // Gleich nach dem Einblenden: wie die Quelle, kein Nachflackern
            for t in [1_560.0, 1_620.0, 1_700.0, 2_100.0] {
                let got = brightness(&re, 0, t);
                let want = brightness(&disc, ti, cut_in as f64 + t);
                assert!((got - want).abs() < 6.0, "nach der Blende bei {t} ms: {got} statt {want}");
            }
        }
    }
}

#[test]
fn scene_detection_splits_title() {
    use discslim::engine::scenes::{scan, split_entry};
    let w = work("szenen");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let last = disc.titles[ti].chapters.len() - 1;
    let mut e = ReauthorEntry::new(ti, 0, last, ItemSettings::default());
    let total = entry_duration_ms(&disc, &e);
    e.cut = Cut::whole(total, false);
    // Im Beispiel wechseln an jedem Kapitelanfang Farbe und Ziffer
    let chapters = e.original_marks(&disc);
    assert_eq!(chapters.len(), 3);

    let cancel = AtomicBool::new(false);
    let mut last_p = 0.0;
    let res = scan(&disc, &e, &cancel, &mut |p| last_p = p).unwrap();
    assert!((last_p - 1.0).abs() < 1e-6);
    for c in res.candidates.iter().filter(|c| c.score > 0.05) {
        println!("Kandidat {} ms (genau {:?}): Stärke {:.3}, Umgebung {:.3}", c.at_ms, c.exact_ms, c.score, c.base);
    }
    for exact in [false, true] {
        let cuts = res.cuts(0.5, 2_000, exact);
        println!("bildgenau={exact}: {cuts:?}, Kapitel {chapters:?}");
        assert_eq!(cuts.len(), chapters.len(), "Szenen {cuts:?} statt {chapters:?}");
        for (c, k) in cuts.iter().zip(&chapters) {
            let tol = if exact { 45 } else { 260 };
            assert!(c.abs_diff(*k) <= tol, "Wechsel bei {c} statt {k}");
        }
    }
    // Hohe Mindestlänge fasst zusammen, geringe Empfindlichkeit findet nichts Kleines
    assert!(res.cuts(0.5, 30_000, false).len() < 3);
    // Abbruch
    cancel.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(scan(&disc, &e, &cancel, &mut |_| {}).is_err());

    // Aufteilen und sichern: vier Einträge, zusammen so lang wie der Titel
    let cuts = res.cuts(0.5, 2_000, true);
    let parts = split_entry(&disc, &e, &cuts, true);
    assert_eq!(parts.len(), 4);
    assert_eq!(parts[0].cut.start_ms, Some(0));
    assert_eq!(parts[3].cut.end_ms, Some(total));
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    plan.reauthor = parts;
    let out = w.join("ausgabe");
    run_backup(open_analysed(&src), plan, Output::Folder(out.clone()));
    let vdir = out.join("VIDEO_TS");
    check_cells(&vdir);
    let re = open_analysed(&vdir);
    assert_eq!(re.titles.len(), 4);
    let sum: u64 = re.titles.iter().map(|t| t.ms).sum();
    println!("Längen {:?}, Summe {sum} von {total}", re.titles.iter().map(|t| t.ms).collect::<Vec<_>>());
    assert!(sum.abs_diff(total) < 400, "Summe {sum} statt {total}");
    // Jeder Teil zeigt nur eine Szene: Anfang und Ende gleich gefärbt
    for k in 0..4 {
        let len = re.titles[k].ms as f64;
        let a = frame_rgb(&re, k, 100.0);
        let b = frame_rgb(&re, k, len - 100.0);
        let d: f64 = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).sum();
        assert!(d < 40.0, "Teil {k} enthält zwei Szenen: {a:?} / {b:?}");
    }
}

/// Zeitstempel einer MPEG-Datei: (SCR je Paket, PTS je Paket mit Stream-ID), in 90 kHz.
fn mpeg_times(path: &Path) -> (Vec<u64>, Vec<(u8, u64)>) {
    let data = std::fs::read(path).unwrap();
    let mut scr = Vec::new();
    let mut pts = Vec::new();
    for s in data.chunks_exact(SECTOR) {
        if !is_pack(s) {
            continue;
        }
        scr.push(get_scr(s) / 300);
        let h = pack_header_len(s);
        if h + 14 > s.len() || s[h] != 0 || s[h + 1] != 0 || s[h + 2] != 1 {
            continue;
        }
        let id = s[h + 3];
        if matches!(id, 0xE0 | 0xBD | 0xC0..=0xC7) && s[h + 7] & 0x80 != 0 {
            pts.push((id, read_ts(&s[h + 9..])));
        }
    }
    (scr, pts)
}

#[test]
fn mpeg_timestamps_continuous() {
    let w = work("mpeg_zeit");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let whole = |t: usize| {
        let mut e = ReauthorEntry::new(t, 0, disc.titles[t].chapters.len() - 1, ItemSettings::default());
        e.cut = Cut::whole(entry_duration_ms(&disc, &e), false);
        e
    };
    let part = |t: usize, a: u64, b: u64, exact: bool| {
        let mut e = whole(t);
        e.cut = Cut { start_ms: Some(a), end_ms: Some(b), exact, remove: false };
        e
    };
    // Wie „In Einzeltitel zerlegen“: ein Kapitel je Eintrag, ohne Schnitt
    let chapter = |t: usize, c: usize| {
        let mut e = ReauthorEntry::new(t, c, c, ItemSettings::default());
        e.cut = Cut::whole(entry_duration_ms(&disc, &e), false);
        e
    };
    let cases: Vec<(&str, Vec<ReauthorEntry>)> = vec![
        ("drei Titel", vec![whole(0), whole(1), whole(2)]),
        ("Titel rückwärts", vec![whole(2), whole(1), whole(0)]),
        ("Ausschnitte", vec![part(0, 40_000, 50_000, false), part(0, 5_000, 15_000, true), part(1, 3_000, 9_000, false)]),
        ("später Anfang", vec![part(0, 30_000, 60_000, false), whole(2)]),
        ("Einzelkapitel", vec![chapter(0, 2), chapter(0, 1)]),
    ];
    for (name, entries) in cases {
        let total: u64 = entries
            .iter()
            .map(|e| {
                let t = entry_duration_ms(&disc, e);
                let (a, b) = e.cut.effective(t);
                b.min(t) - a
            })
            .sum();
        let mut plan = Plan::new(NO_TARGET);
        plan.mode = Mode::Reauthor;
        plan.reauthor = entries;
        let out = w.join(format!("{name}.mpg"));
        run_backup(open_analysed(&src), plan, Output::Mpeg { path: out.clone(), audio: None });
        let (scr, pts) = mpeg_times(&out);
        let video: Vec<u64> = pts.iter().filter(|p| p.0 == 0xE0).map(|p| p.1).collect();
        let (first, last) = (video[0], *video.iter().max().unwrap());
        let span_ms = (last - first) / 90;
        let max_any = pts.iter().map(|p| p.1).max().unwrap();
        let min_any = pts.iter().map(|p| p.1).min().unwrap();
        // Was ein Player am Anfang und am Ende der Datei findet
        let tail_ms = video[video.len().saturating_sub(5)..].iter().max().unwrap().saturating_sub(first) / 90;
        let scr_back = scr.windows(2).filter(|w| w[1] < w[0]).count();
        println!(
            "{name}: Soll {total} ms, Video {first}..{last} ({span_ms} ms, Ende {tail_ms} ms), alle PTS {min_any}..{max_any}, SCR rückwärts {scr_back}x"
        );
        assert!(max_any < 90_000 * 3600 * 4, "{name}: Zeitstempel übergelaufen ({max_any})");
        assert!(first < 90_000 * 10, "{name}: Datei beginnt nicht bei null ({first})");
        assert!(min_any + 90_000 > first, "{name}: Ton liegt weit vor dem ersten Bild ({min_any} < {first})");
        assert_eq!(scr_back, 0, "{name}: Systemuhr läuft rückwärts");
        assert!(tail_ms.abs_diff(total) < 1_500, "{name}: Länge am Dateiende {tail_ms} statt {total} ms");
        // VLC sucht das Ende nur in den letzten 200 000 Bytes; das Abschlusspaket trägt die Endzeit.
        let data = std::fs::read(&out).unwrap();
        let last = &data[data.len() - SECTOR..];
        let h = pack_header_len(last);
        assert_eq!(last[h + 3], 0xE0, "{name}: kein Abschlusspaket");
        let end_ms = (read_ts(&last[h + 9..]) - first) / 90;
        assert!(end_ms.abs_diff(total) < 1_500, "{name}: Endzeit {end_ms} statt {total} ms");
    }
}

#[test]
fn open_single_mpeg_and_vob_files() {
    use discslim::engine::import::{is_media_path, open_source};
    let w = work("einzeldatei");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let t = 0;
    let make = |exact: bool| {
        let mut plan = Plan::new(NO_TARGET);
        plan.mode = Mode::Reauthor;
        let mut e = ReauthorEntry::new(t, 0, disc.titles[t].chapters.len() - 1, ItemSettings::default());
        e.cut = Cut { start_ms: Some(3_000), end_ms: Some(23_000), exact, remove: false };
        plan.reauthor.push(e);
        plan.verify = false;
        plan
    };
    let mpg = w.join("film.mpg");
    let vob = w.join("film.vob");
    run_backup(open_analysed(&src), make(true), Output::Mpeg { path: mpg.clone(), audio: None });
    run_backup(open_analysed(&src), make(false), Output::Vob(vob.clone()));
    for (file, tracks) in [(&mpg, 1usize), (&vob, 2)] {
        assert!(is_media_path(file));
        let source = open_source(file, &mut |_, _| true).unwrap();
        assert_eq!(source.origin, *file);
        let mut d = Disc::open(source).unwrap();
        d.analyse(true, &mut |_, _| true).unwrap();
        assert_eq!(d.titles.len(), 1, "{}", file.display());
        let ms = d.titles[0].ms;
        println!("{}: {} ms, {} Tonspuren", file.display(), ms, d.titles[0].audio.len());
        assert!(ms.abs_diff(20_000) < 1_000, "{}: Länge {ms}", file.display());
        assert_eq!(d.titles[0].audio.len(), tracks, "{}", file.display());

        // Wieder ausspielen, geschnitten, und prüfen
        let mut plan = Plan::new(NO_TARGET);
        plan.mode = Mode::Reauthor;
        let mut e = ReauthorEntry::new(0, 0, d.titles[0].chapters.len() - 1, ItemSettings::default());
        e.cut = Cut { start_ms: Some(2_000), end_ms: Some(12_000), exact: true, remove: false };
        plan.reauthor.push(e);
        let out = w.join(format!("wieder_{}.mpg", file.extension().unwrap().to_string_lossy()));
        let s = run_backup(d, plan, Output::Mpeg { path: out.clone(), audio: None });
        let check = s.check.unwrap();
        println!("  wieder ausgespielt: {check:?}");
        assert!(check.is_clean(), "{check:?}");
        assert!((check.seconds - 10.0).abs() < 1.0, "Länge {}", check.seconds);
    }
    // Mehrere Dateien zusammen: je Datei ein Titel mit ihrem Namen
    let mpg2 = w.join("zweiter.mpg");
    std::fs::copy(&mpg, &mpg2).unwrap();
    let files = vec![vob.clone(), mpg2.clone()];
    let source = discslim::engine::import::open_sources(&files, &mut |_, _| true).unwrap();
    assert_eq!(source.origins, files);
    assert_eq!(source.title_names, vec!["film".to_string(), "zweiter".to_string()]);
    let mut d = Disc::open(source).unwrap();
    d.analyse(true, &mut |_, _| true).unwrap();
    assert_eq!(d.titles.len(), 2);
    // Titel n ist die n-te Datei (intern kann die Reihenfolge anders sein)
    let by_number = |n: usize| d.titles.iter().position(|t| t.number == n).unwrap();
    for (n, tracks, name) in [(1usize, 2usize, "film"), (2, 1, "zweiter")] {
        let t = &d.titles[by_number(n)];
        assert!(t.ms.abs_diff(20_000) < 1_000, "Titel {n}: Länge {}", t.ms);
        assert_eq!(t.audio.len(), tracks, "Titel {n}");
        assert_eq!(d.title_name(t), Some(name));
    }
    // Den zweiten Titel geschnitten ausspielen
    let second = by_number(2);
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    let mut e = ReauthorEntry::new(second, 0, d.titles[second].chapters.len() - 1, ItemSettings::default());
    e.cut = Cut { start_ms: Some(4_000), end_ms: Some(14_000), exact: true, remove: false };
    plan.reauthor.push(e);
    let s = run_backup(d, plan, Output::Mpeg { path: w.join("zweiter_Neu.mpg"), audio: None });
    let check = s.check.unwrap();
    assert!(check.is_clean(), "{check:?}");
    assert!((check.seconds - 10.0).abs() < 1.0, "Länge {}", check.seconds);
    // Eine DVD-ISO bzw. ein Ordner lässt sich nicht mit Videodateien mischen
    assert!(discslim::engine::import::open_sources(&[vob.clone(), src.clone()], &mut |_, _| true).is_err());

    // Ton, der in der Quelle deutlich hinter dem Bild liegt (wie bei vielen DVD-Rips): Nach dem
    // Umpacken muss trotzdem jedes Tonpaket beider Spuren vor seiner Abspielzeit ankommen,
    // sonst stocken Player.
    let late = w.join("spaet.vob");
    {
        let data = std::fs::read(&vob).unwrap();
        let secs: Vec<&[u8]> = data.chunks_exact(SECTOR).collect();
        // Jedes Tonpaket wandert DELAY Pakete weiter nach hinten.
        const DELAY: usize = 600;
        let (mut out, mut held): (Vec<u8>, std::collections::VecDeque<(usize, &[u8])>) = (Vec::new(), Default::default());
        for (n, s) in secs.iter().enumerate() {
            while held.front().is_some_and(|(k, _)| n >= k + DELAY) {
                out.extend_from_slice(held.pop_front().unwrap().1);
            }
            let h = pack_header_len(s);
            if s[h + 3] == 0xBD {
                held.push_back((n, s));
            } else {
                out.extend_from_slice(s);
            }
        }
        for (_, s) in held {
            out.extend_from_slice(s);
        }
        // Die Systemuhr läuft nach Position weiter (wie bei einem echten, schlecht gemischten
        // Strom): Jedes Paket bekommt die Uhr des ursprünglichen Pakets an seiner Stelle.
        for (k, s) in out.chunks_exact_mut(SECTOR).enumerate() {
            s[4..10].copy_from_slice(&secs[k][4..10]);
        }
        std::fs::write(&late, out).unwrap();
    }
    // „Datei prüfen“ erkennt den nachhinkenden Ton, die unveränderte Datei ist sauber.
    {
        use discslim::engine::inspect::{inspect, InspectOpts};
        let opts = InspectOpts { verify: true, continuous: true, sheet: None };
        let bad = inspect(&[vec![late.clone()]], &opts, &mut |_| true).unwrap().0.unwrap();
        assert!(!bad.late_audio.is_empty(), "zu später Ton nicht erkannt: {bad:?}");
        assert!(bad.late_video.is_empty() && bad.scr_back.is_empty(), "{bad:?}");
        let good = inspect(&[vec![vob.clone()]], &opts, &mut |_| true).unwrap().0.unwrap();
        assert!(good.is_clean_full(), "{good:?}");
    }
    let ls = open_source(&late, &mut |_, _| true).unwrap();
    if let Some(discslim::dvd::source::FileRef::Disk(p)) = ls.files.get("VTS_01_1.VOB") {
        let data = std::fs::read(p).unwrap();
        let mut worst = i64::MAX;
        let mut most = i64::MIN;
        let mut late_at = Vec::new();
        let n_sec = data.len() / SECTOR;
        let mut streams = std::collections::BTreeSet::new();
        for (k, s) in data.chunks_exact(SECTOR).enumerate() {
            let h = pack_header_len(s);
            if s[h + 3] != 0xBD || s[h + 7] & 0x80 == 0 {
                continue;
            }
            streams.insert(s[h + 9 + usize::from(s[h + 8])]);
            let scr = {
                let b = &s[4..10];
                (i64::from(b[0] >> 3 & 7) << 30) | (i64::from(b[0] & 3) << 28) | (i64::from(b[1]) << 20) | (i64::from(b[2] >> 3) << 15) | (i64::from(b[2] & 3) << 13) | (i64::from(b[3]) << 5) | i64::from(b[4] >> 3)
            };
            let lead = read_ts(&s[h + 9..]) as i64 - scr;
            worst = worst.min(lead);
            most = most.max(lead);
            if lead <= 0 && late_at.len() < 8 {
                late_at.push((k, lead / 90));
            }
        }
        assert!(streams.len() >= 2, "Testdatei sollte zwei Tonspuren haben: {streams:?}");
        assert!(worst > 0, "Tonpaket kommt {} ms zu spät; Pakete (Nr., ms) {late_at:?} von {n_sec}", -worst / 90);
        // Nicht viel früher als nötig (kleiner Tonpuffer mancher Hardware-Player)
        assert!(most < 200 * 90, "Tonpaket kommt {} ms vor seiner Zeit", most / 90);
    } else {
        panic!("umgepackte VOB fehlt");
    }

    // Eine VOB-Datei in einem DVD-Ordner öffnet weiter die ganze DVD.
    let in_dvd = src.join("VTS_01_1.VOB");
    if in_dvd.is_file() {
        assert!(!is_media_path(&in_dvd));
    }
}

/// Echte Einzeldatei: DVDMANAGER_REAL_MEDIA=Pfad cargo test real_media -- --ignored --nocapture
#[test]
#[ignore]
fn real_media_file() {
    let Ok(path) = std::env::var("DVDMANAGER_REAL_MEDIA") else { return };
    let t0 = std::time::Instant::now();
    let source = discslim::engine::import::open_source(Path::new(&path), &mut |_, _| true).unwrap();
    let mut d = Disc::open(source).unwrap();
    d.analyse(true, &mut |_, _| true).unwrap();
    let t = &d.titles[0];
    println!("{path}: {} ms, Ton {:?}, Kapitel {}, eingelesen in {:.1} s", t.ms, t.audio.iter().map(|a| a.phys).collect::<Vec<_>>(), t.chapters.len(), t0.elapsed().as_secs_f64());
    let w = work("echte_einzeldatei");
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    // Zwei Ausschnitte, kurz gehalten: bei langen Filmen je 30 bzw. 20 s, bei kurzen Teile der Länge
    let len = t.ms;
    let part = |a: f64, b: f64, max: u64| {
        let s = (len as f64 * a) as u64;
        (s, ((len as f64 * b) as u64).min(s + max))
    };
    let (a1, b1) = part(0.1, 0.45, 30_000);
    let (a2, b2) = part(0.55, 0.9, 20_000);
    let mut e = ReauthorEntry::new(0, 0, t.chapters.len() - 1, ItemSettings::default());
    e.cut = Cut { start_ms: Some(a1), end_ms: Some(b1), exact: true, remove: false };
    plan.reauthor.push(e);
    let mut e2 = ReauthorEntry::new(0, 0, t.chapters.len() - 1, ItemSettings::default());
    e2.cut = Cut { start_ms: Some(a2), end_ms: Some(b2), exact: false, remove: false };
    plan.reauthor.push(e2);
    plan.sheet_secs = Some(10);
    let s = run_backup(d, plan, Output::Mpeg { path: w.join("ausschnitt.mpg"), audio: None });
    println!("Prüfung: {:?}", s.check);
    assert!(s.check.unwrap().is_clean());
}

/// Echtes Projekt ausspielen: DVDMANAGER_REAL_PROJECT=Pfad cargo test real_project -- --ignored --nocapture
#[test]
#[ignore]
fn real_project_backup() {
    let Ok(path) = std::env::var("DVDMANAGER_REAL_PROJECT") else { return };
    let proj = Project::load(Path::new(&path)).unwrap();
    let source = discslim::engine::import::open_source(&proj.source, &mut |_, _| true).unwrap();
    let mut disc = Disc::open(source).unwrap();
    disc.analyse(true, &mut |_, _| true).unwrap();
    let mut plan = proj.plan_for(&disc).unwrap();
    let w = work("echtes_projekt");
    // DVDMANAGER_REAL_FIRST=n: nur die ersten n Einträge
    if let Some(n) = std::env::var("DVDMANAGER_REAL_FIRST").ok().and_then(|v| v.parse().ok()) {
        plan.reauthor.truncate(n);
    }
    for e in &plan.reauthor {
        let t = &disc.titles[e.title];
        let ch: Vec<(u64, usize)> = t.chapters.iter().map(|c| (c.start_ms, c.first_cell_idx)).collect();
        println!("Eintrag Titel {} Kap. {}-{}, {} ms, Schnitt {:?}, Kapitel der DVD (ms, Zelle) {ch:?}, Marken {:?}", e.title, e.first_chapter, e.last_chapter, t.ms, e.cut, e.output_marks(&disc));
    }
    // DVDMANAGER_REAL_MKV=1: als MKV mit Kapitelmarken an den Schnitten; =asis: wie im Projekt
    if let Ok(v) = std::env::var("DVDMANAGER_REAL_MKV") {
        if v != "asis" {
            plan.chapters_at_cuts = true;
        }
        let out = w.join("projekt.mkv");
        let s = run_backup(disc, plan.clone(), Output::Mkv { path: out.clone() });
        let (chapters, video, audio, duration) = check_mkv(&out);
        println!("{} Einträge, Kapitel {chapters:?}, {video} Bilder, {audio} Tonblöcke, {duration} ms, Prüfung: {:?}", plan.reauthor.len(), s.check);
        return;
    }
    // DVDMANAGER_REAL_JOIN=1: als DVD-Ordner mit Kapitelmarken an den Schnitten
    if std::env::var("DVDMANAGER_REAL_JOIN").is_ok() {
        plan.chapters_at_cuts = true;
        let out = w.join("DVD");
        let s = run_backup(disc, plan.clone(), Output::Folder(out.clone()));
        check_cells(&out.join("VIDEO_TS"));
        let re = open_analysed(&out.join("VIDEO_TS"));
        for t in &re.titles {
            println!("Titel {}: {} ms, Kapitel {:?}", t.number, t.ms, t.chapters.iter().map(|c| c.start_ms).collect::<Vec<_>>());
        }
        println!("{} Einträge, Prüfung: {:?}", plan.reauthor.len(), s.check);
        return;
    }
    let out = w.join("projekt.mpg");
    let s = run_backup(disc, plan, Output::Mpeg { path: out.clone(), audio: None });
    println!("{} Sektoren von ursprünglich {:.0}, Prüfung: {:?}", s.sectors, s.source_sectors, s.check);
}

#[test]
fn output_check_and_overview_picture() {
    let w = work("pruefung_bild");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    for (name, output) in [
        ("datei", Output::Mpeg { path: w.join("film.mpg"), audio: None }),
        ("ordner", Output::Folder(w.join("Neue DVD"))),
    ] {
        let mut plan = Plan::new(NO_TARGET);
        plan.mode = Mode::Reauthor;
        for t in 0..2 {
            let mut e = ReauthorEntry::new(t, 0, disc.titles[t].chapters.len() - 1, ItemSettings::default());
            e.cut = Cut { start_ms: Some(1_000), end_ms: Some(9_000), exact: true, remove: false };
            plan.reauthor.push(e);
        }
        plan.sheet_secs = Some(3);
        let s = run_backup(open_analysed(&src), plan, output);
        let check = s.check.expect("Prüfung fehlt");
        println!("{name}: {check:?} {:?} {:?}", s.sheet, s.extra_error);
        assert!(check.is_clean(), "{name}: {check:?}");
        assert!((check.seconds - 16.0).abs() < 1.5, "{name}: geprüfte Länge {}", check.seconds);
        let sheet = s.sheet.expect("Übersichtsbild fehlt");
        let img = image::open(&sheet).unwrap();
        // 16 s, alle 3 s ein Bild: 5 bis 6 Bilder, also zwei Reihen zu je vier
        assert!(img.width() > 1000 && img.height() > 300, "{name}: {}x{}", img.width(), img.height());
    }
}

/// Tonströme einer MPEG-Datei: Spur -> (Nutzdaten, Zeitstempel je Paket als (Lage, PTS)).
fn audio_streams(data: &[u8]) -> Vec<(u8, discslim::engine::audio::Codec, Vec<u8>, Vec<(usize, u64)>)> {
    use discslim::engine::audio::Codec;
    let mut out: Vec<(u8, Codec, Vec<u8>, Vec<(usize, u64)>)> = Vec::new();
    for s in data.chunks_exact(SECTOR) {
        if !is_pack(s) {
            continue;
        }
        let mut p = pack_header_len(s);
        while p + 9 <= s.len() && s[p] == 0 && s[p + 1] == 0 && s[p + 2] == 1 {
            let id = s[p + 3];
            let end = (p + 6 + usize::from(u16::from_be_bytes([s[p + 4], s[p + 5]]))).min(s.len());
            if id != 0xBD && !(0xC0..=0xC7).contains(&id) {
                p = end;
                continue;
            }
            let pts = (s[p + 7] & 0x80 != 0).then(|| read_ts(&s[p + 9..]));
            let mut q = p + 9 + usize::from(s[p + 8]);
            let key = match id {
                0xBD if (0x80..=0x87).contains(&s[q]) => {
                    q += 4;
                    (s[q - 4], Codec::Ac3)
                }
                0xBD => {
                    p = end;
                    continue;
                }
                _ => (id, Codec::Mpeg),
            };
            let at = match out.iter().position(|o| o.0 == key.0) {
                Some(i) => i,
                None => {
                    out.push((key.0, key.1, Vec::new(), Vec::new()));
                    out.len() - 1
                }
            };
            if let Some(t) = pts {
                let off = out[at].2.len();
                out[at].3.push((off, t));
            }
            out[at].2.extend_from_slice(&s[q..end]);
            p = end;
        }
    }
    out
}

/// Bytes im Tonstrom, die zu keinem vollständigen Rahmen gehören.
fn audio_garbage(es: &[u8], codec: discslim::engine::audio::Codec) -> Vec<(usize, usize)> {
    use discslim::engine::audio::{find_sync, frame_len};
    let mut bad = Vec::new();
    let mut pos = 0;
    let chained = |p: usize| -> bool {
        frame_len(&es[p..], codec).is_some_and(|l| l > 4 && (p + l == es.len() || (p + l + 1 < es.len() && find_sync(es, p + l, codec) == Some(p + l))))
    };
    while pos < es.len() {
        if chained(pos) {
            pos += frame_len(&es[pos..], codec).unwrap();
            continue;
        }
        let start = pos;
        pos += 1;
        while pos < es.len() && !chained(pos) {
            pos += 1;
        }
        bad.push((start, pos - start));
    }
    bad
}

/// Echte DVD mit AC-3- oder MPEG-Ton: DVDMANAGER_REAL_ISO=Pfad cargo test real_disc_audio -- --ignored
#[test]
#[ignore]
fn real_disc_audio_splices() {
    let Ok(iso) = std::env::var("DVDMANAGER_REAL_ISO") else { return };
    let w = work("echte_dvd_ton");
    let title: usize = std::env::var("DVDMANAGER_REAL_TITLE").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let chapter: usize = std::env::var("DVDMANAGER_REAL_CHAPTER").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let cuts: Vec<(u64, u64)> = std::env::var("DVDMANAGER_REAL_CUTS")
        .unwrap_or("366120-376000,481560-491840,676920-686360".into())
        .split(',')
        .map(|p| {
            let (a, b) = p.split_once('-').unwrap();
            (a.parse().unwrap(), b.parse().unwrap())
        })
        .collect();
    let mut failures = Vec::new();
    for exact in [true, false] {
        let mut plan = Plan::new(NO_TARGET);
        plan.mode = Mode::Reauthor;
        for (a, b) in &cuts {
            let mut e = ReauthorEntry::new(title, chapter, chapter, ItemSettings::default());
            e.cut = Cut { start_ms: Some(*a), end_ms: Some(*b), exact, remove: false };
            plan.reauthor.push(e);
        }
        let out = w.join(format!("schnitt_{exact}.mpg"));
        plan.sheet_secs = Some(5);
        let summary = run_backup(open_analysed(Path::new(&iso)), plan, Output::Mpeg { path: out.clone(), audio: None });
        // Die eingebaute Prüfung muss dasselbe sagen wie die Prüfung hier unten.
        let check = summary.check.expect("Prüfung");
        println!("bildgenau={exact} Prüfung: {check:?}, Übersichtsbild {:?}", summary.sheet);
        if !check.is_clean() {
            failures.push(format!("bildgenau={exact}: eingebaute Prüfung meldet {check:?}"));
        }
        assert!(summary.sheet.as_ref().is_some_and(|p| image::open(p).is_ok()), "kein Übersichtsbild");
        let data = std::fs::read(&out).unwrap();
        for (id, codec, es, _) in audio_streams(&data) {
            let bad = audio_garbage(&es, codec);
            println!("bildgenau={exact} Spur {id:#x} {codec:?}: {} Bytes, Bruchstellen {bad:?}", es.len());
            if !bad.is_empty() {
                failures.push(format!("bildgenau={exact}: angeschnittene Tonrahmen in Spur {id:#x}: {bad:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn project_file_round_trip() {
    let w = work("projekt");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let mut plan = Plan::new(dvd5_sectors());
    plan.mode = Mode::Reauthor;
    plan.default_video = VideoMode::Auto;
    let mut e = ReauthorEntry::new(0, 0, disc.titles[0].chapters.len() - 1, ItemSettings::default());
    e.chapter_marks = Some(vec![2_000]);
    plan.reauthor.push(e);
    plan.items.insert(ItemId::Title(1), ItemSettings { video: VideoMode::Custom(0.5), ..Default::default() });

    let file = w.join("test.dvdproj");
    Project::new(&disc, &plan).save(&file).unwrap();
    assert!(Project::is_project_path(&file));
    let p = Project::load(&file).unwrap();
    assert_eq!(p.source, disc.source.origin);
    let back = p.plan_for(&disc).unwrap();
    assert_eq!(back.mode, Mode::Reauthor);
    assert_eq!(back.reauthor[0].chapter_marks, Some(vec![2_000]));
    assert_eq!(back.items[&ItemId::Title(1)].video, VideoMode::Custom(0.5));

    // Gehört das Projekt zu einer anderen DVD, wird es abgelehnt.
    let mut other = p.clone();
    other.fingerprint = Fingerprint { titles: vec![(1, 1)] };
    assert!(other.plan_for(&disc).is_err());

    // Kaputte Datei
    std::fs::write(w.join("kaputt.dvdproj"), "{ nein").unwrap();
    assert!(Project::load(&w.join("kaputt.dvdproj")).is_err());
}

#[test]
fn batch_queue_runs_all() {
    let w = work("stapel");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);

    let auto = AutoSettings {
        target_sectors: (disc.total_sectors as f64 * 0.8) as u64,
        only_lang: None,
        remove_puo: false,
        region_free: false,
        split_vob: true,
    };
    let mut fixed = Plan::new(NO_TARGET);
    fixed.mode = Mode::Reauthor;
    fixed.reauthor.push(ReauthorEntry::new(0, 0, 0, ItemSettings::default()));
    let fp = Fingerprint::of(&disc);

    let mut q = Queue::default();
    q.push(BatchItem::new(src.clone(), "A".into(), PlanSource::Auto(auto.clone()), Output::Iso(w.join("a.iso")), false));
    q.push(BatchItem::new(
        src.clone(),
        "B".into(),
        PlanSource::Fixed { plan: Box::new(fixed.clone()), fingerprint: fp.clone() },
        Output::Folder(w.join("b")),
        false,
    ));
    q.push(BatchItem::new(w.join("gibt-es-nicht"), "C".into(), PlanSource::Auto(auto), Output::Iso(w.join("c.iso")), false));
    q.push(BatchItem::new(
        src.clone(),
        "D".into(),
        PlanSource::Fixed { plan: Box::new(fixed), fingerprint: Fingerprint { titles: vec![(5, 1)] } },
        Output::Folder(w.join("d")),
        false,
    ));
    assert_eq!(q.waiting(), 4);
    q.start(|| {});
    q.wait();
    assert!(!q.is_running());

    let items = q.items().clone();
    for i in &items {
        println!("{}: {:?}", i.label, match &i.status {
            Status::Done(_) => "fertig".to_string(),
            Status::Failed(e) => e.clone(),
            s => format!("{s:?}"),
        });
    }
    assert!(matches!(items[0].status, Status::Done(_)));
    assert!(matches!(items[1].status, Status::Done(_)));
    assert!(matches!(items[2].status, Status::Failed(_)), "fehlende Quelle");
    assert!(matches!(items[3].status, Status::Failed(_)), "falsche DVD");
    assert!(w.join("a.iso").exists());
    assert!(w.join("b").join("VIDEO_TS").join("VIDEO_TS.IFO").exists());
    if let Status::Done(s) = &items[0].status {
        assert!(s.fits, "ISO passt nicht aufs Ziel");
    }
    let re = open_analysed(&w.join("b").join("VIDEO_TS"));
    assert_eq!(re.titles.len(), 1);
    let _ = SECTOR;

    // Nochmal versuchen und aufräumen
    q.retry_failed();
    assert_eq!(q.waiting(), 2);
    q.clear_finished();
    assert_eq!(q.items().len(), 2);
}

/// Zusammenführen: Teile desselben Titels werden wieder ein Eintrag; Lücken und fremde
/// Titel werden abgelehnt.
/// Abschnitte aus einem Titel (ganzer Kapitelbereich, nur der Schnitt verschieden) zählen im
/// Fortschritt nur mit ihrem Stück, nicht jeweils mit dem ganzen Titel.
#[test]
fn progress_counts_only_cut_parts() {
    let w = work("fortschritt");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let last = disc.titles[ti].chapters.len() - 1;
    let whole = ReauthorEntry::new(ti, 0, last, ItemSettings::default());
    let total = entry_duration_ms(&disc, &whole);
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    for k in 0..4u64 {
        let mut p = whole.clone();
        p.cut = Cut { start_ms: Some(total * k / 4), end_ms: Some(total * (k + 1) / 4), exact: false, remove: false };
        plan.reauthor.push(p);
    }
    let (tx, rx) = channel();
    let out = w.join("ordner");
    run(BackupRequest { disc: Arc::new(disc), plan, output: Output::Folder(out), deep_analysis: false }, tx, Arc::new(AtomicBool::new(false)));
    let mut last_f = 0.0f32;
    let mut at_third = None;
    for m in rx.iter() {
        match m {
            BackupMsg::Progress { fraction, .. } => {
                assert!(fraction <= 1.0001, "Fortschritt {fraction}");
                last_f = fraction;
            }
            BackupMsg::Stage(t) if t.starts_with("Titel 3 von 4") || t.starts_with("Title 3 of 4") => {
                at_third.get_or_insert(last_f);
            }
            BackupMsg::Done(_) => break,
            BackupMsg::Failed(e) => panic!("fehlgeschlagen: {e}"),
            BackupMsg::Cancelled => panic!("abgebrochen"),
            _ => {}
        }
    }
    let f = at_third.expect("dritter Abschnitt nicht gemeldet");
    // Zwei von vier Stücken fertig: knapp die Hälfte (vorher etwa ein Achtel)
    assert!(f > 0.35, "Fortschritt nach zwei von vier Abschnitten nur {f}");
}

/// Kanal-Kopie im ganzen Export (Beispiel-DVD mit LPCM): eigene Stufe, Ausgabe bleibt sauber.
#[test]
fn stereo_fix_in_export() {
    let w = work("stereo_export");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let last = disc.titles[ti].chapters.len() - 1;
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    let mut settings = ItemSettings::default();
    settings.stereo[0] = StereoFix::RightToBoth;
    plan.reauthor.push(ReauthorEntry::new(ti, 0, last, settings));
    let (tx, rx) = channel();
    let out = w.join("ton.vob");
    run(BackupRequest { disc: Arc::new(disc), plan, output: Output::Vob(out.clone()), deep_analysis: false }, tx, Arc::new(AtomicBool::new(false)));
    let mut stage = false;
    let mut summary = None;
    for m in rx.iter() {
        match m {
            BackupMsg::Stage(t) => stage |= t.contains("beide Seiten") || t.contains("both sides"),
            BackupMsg::Done(s) => summary = Some(s),
            BackupMsg::Failed(e) => panic!("fehlgeschlagen: {e}"),
            BackupMsg::Cancelled => panic!("abgebrochen"),
            _ => {}
        }
    }
    let s = summary.expect("keine Rückmeldung");
    assert!(stage, "Stufe „Ton auf beide Seiten legen“ fehlt");
    assert!(s.extra_error.is_none(), "{:?}", s.extra_error);
    assert!(s.check.unwrap().is_clean());
    // Alle LPCM-Pakete der Spur 0: links gleich rechts
    let data = std::fs::read(&out).unwrap();
    let mut packs = 0;
    for p in data.chunks_exact(SECTOR) {
        let h = pack_header_len(p);
        if p[h + 3] != 0xBD {
            continue;
        }
        let at = h + 9 + usize::from(p[h + 8]);
        if p[at] != 0xA0 {
            continue;
        }
        let end = h + 6 + usize::from(u16::from_be_bytes([p[h + 4], p[h + 5]]));
        for g in p[at + 7..end.min(SECTOR)].chunks_exact(4) {
            assert_eq!(g[..2], g[2..], "links und rechts verschieden");
        }
        packs += 1;
    }
    assert!(packs > 10, "{packs} Tonpakete");
}

#[test]
fn merge_parts_back_into_one() {
    use discslim::engine::plan::{merge_entries, MergeProblem};
    let w = work("zusammen");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let t = &disc.titles[ti];
    let last = t.chapters.len() - 1;
    assert!(last >= 2, "Beispiel braucht mehrere Kapitel");
    let whole = ReauthorEntry::new(ti, 0, last, ItemSettings::default());
    let total = entry_duration_ms(&disc, &whole);
    let starts: Vec<u64> = t.chapters.iter().map(|c| c.start_ms).collect();

    // 1) Wie „An Kapiteln teilen“: gleicher Kapitelbereich, Schnitte an den Kapitelgrenzen
    let mut bounds = vec![1_000];
    bounds.extend(starts[1..].iter().copied());
    bounds.push(total - 1_000);
    let mut parts: Vec<ReauthorEntry> = bounds
        .windows(2)
        .enumerate()
        .map(|(k, b)| {
            let mut p = whole.clone();
            p.cut = Cut { start_ms: Some(b[0]), end_ms: Some(b[1]), exact: true, remove: false };
            p.name = Some(format!("Film – Teil {}", k + 1));
            p
        })
        .collect();
    parts.reverse(); // Reihenfolge in der Liste spielt keine Rolle
    let m = merge_entries(&disc, &parts).unwrap();
    assert_eq!((m.first_chapter, m.last_chapter), (0, last));
    assert_eq!((m.cut.start_ms, m.cut.end_ms), (Some(1_000), Some(total - 1_000)));
    assert_eq!(m.name.as_deref(), Some("Film"));
    assert!(m.chapter_marks.is_none(), "Nahtstellen auf DVD-Kapiteln: Kapitel der DVD bleiben");

    // 2) Einzelne Kapitel als Einträge (eigene Zeitachse je Kapitel)
    let per_chapter: Vec<ReauthorEntry> = (0..=last)
        .map(|c| {
            let mut e = ReauthorEntry::new(ti, c, c, ItemSettings::default());
            let d = entry_duration_ms(&disc, &e);
            e.cut = Cut::whole(d, false);
            e
        })
        .collect();
    let m = merge_entries(&disc, &per_chapter).unwrap();
    assert_eq!((m.first_chapter, m.last_chapter), (0, last));
    assert!(m.cut.start_ms.unwrap() < 100 && m.cut.end_ms.unwrap() + 1_000 > total, "{:?}", m.cut);

    // 3) Mittlerer Teil fehlt: Lücke
    let gap = vec![per_chapter[0].clone(), per_chapter[2].clone()];
    assert!(matches!(merge_entries(&disc, &gap), Err(MergeProblem::Gap(_))));

    // 4) Eigene Marken bleiben, die Naht wird eine Marke
    let mut a = whole.clone();
    a.cut = Cut { start_ms: Some(0), end_ms: Some(total / 2), exact: true, remove: false };
    a.chapter_marks = Some(vec![total / 4]);
    let mut b = whole.clone();
    b.cut = Cut { start_ms: Some(total / 2), end_ms: Some(total), exact: true, remove: false };
    let m = merge_entries(&disc, &[a, b]).unwrap();
    let marks = m.chapter_marks.unwrap();
    assert!(marks.iter().any(|x| x.abs_diff(total / 4) < 50) && marks.iter().any(|x| x.abs_diff(total / 2) < 50), "{marks:?}");

    // 5) Verschiedene Titel
    let other = (0..disc.titles.len()).find(|k| *k != ti).unwrap();
    let mut o = ReauthorEntry::new(other, 0, 0, ItemSettings::default());
    o.cut = Cut::whole(entry_duration_ms(&disc, &o), false);
    assert_eq!(merge_entries(&disc, &[per_chapter[0].clone(), o]).unwrap_err(), MergeProblem::DifferentTitles);

    // Das zusammengeführte Stück lässt sich ausgeben und ist so lang wie die Teile zusammen
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    plan.reauthor.push(merge_entries(&disc, &parts).unwrap());
    let s = run_backup(open_analysed(&src), plan, Output::Mpeg { path: w.join("ganz.mpg"), audio: None });
    let check = s.check.unwrap();
    assert!(check.is_clean(), "{check:?}");
    let want = (total - 2_000) as f64 / 1000.0;
    assert!((check.seconds - want).abs() < 1.0, "Länge {} statt {want}", check.seconds);
}

/// Tonversatz: Die Tonpakete tragen im Export um den Versatz verschobene Zeitstempel,
/// das Bild bleibt.
#[test]
fn audio_delay_in_export() {
    let w = work("tonversatz");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = Arc::new(open_analysed(&src));
    let ti = longest_title(&disc);
    let last = disc.titles[ti].chapters.len() - 1;
    // Erster PTS von Ton und Bild in der Ausgabe (90 kHz)
    let first_pts = |delay: i32| -> (i64, i64) {
        let mut plan = Plan::new(NO_TARGET);
        plan.mode = Mode::Reauthor;
        let settings = ItemSettings { audio_delay_ms: delay, ..Default::default() };
        plan.reauthor.push(ReauthorEntry::new(ti, 0, last, settings));
        let (tx, rx) = channel();
        let out = w.join(format!("versatz_{delay}.vob"));
        run(BackupRequest { disc: disc.clone(), plan, output: Output::Vob(out.clone()), deep_analysis: false }, tx, Arc::new(AtomicBool::new(false)));
        for m in rx.iter() {
            match m {
                BackupMsg::Failed(e) => panic!("fehlgeschlagen: {e}"),
                BackupMsg::Cancelled => panic!("abgebrochen"),
                _ => {}
            }
        }
        let data = std::fs::read(&out).unwrap();
        let (mut audio, mut video) = (None, None);
        for p in data.chunks_exact(SECTOR) {
            let h = pack_header_len(p);
            if h + 14 > p.len() || p[h + 7] >> 6 < 2 {
                continue;
            }
            let pts = read_ts(&p[h + 9..]) as i64;
            match classify(p) {
                Stream::Audio(_) if audio.is_none() => audio = Some(pts),
                Stream::Video if video.is_none() => video = Some(pts),
                _ => {}
            }
        }
        (audio.expect("kein Ton"), video.expect("kein Bild"))
    };
    let (a0, v0) = first_pts(0);
    for delay in [300, -200] {
        let (a, v) = first_pts(delay);
        println!("Versatz {delay}: Ton−Bild {} statt {}", a - v, a0 - v0);
        assert_eq!((a - v) - (a0 - v0), i64::from(delay) * 90, "Versatz {delay} ms nicht im Export");
    }
}

/// MKV-Dateien des Programms lassen sich wieder öffnen: Bild, alle Tonspuren und
/// Kapitel kommen an, Schneiden und Ausspielen gehen wie bei einer DVD.
#[test]
fn open_own_mkv_file() {
    use discslim::engine::import::{is_media_path, open_source};
    let w = work("mkv_import");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = longest_title(&disc);
    let last = disc.titles[ti].chapters.len() - 1;
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    let mut e = ReauthorEntry::new(ti, 0, last, ItemSettings::default());
    e.cut = Cut { start_ms: Some(2_000), end_ms: Some(42_000), exact: true, remove: false };
    e.chapter_marks = Some(vec![12_000, 22_000, 32_000]);
    plan.reauthor.push(e);
    let mkv = w.join("film.mkv");
    run_backup(open_analysed(&src), plan, Output::Mkv { path: mkv.clone() });
    let (chapters, ..) = check_mkv(&mkv);
    println!("MKV-Kapitel {chapters:?}");

    assert!(is_media_path(&mkv));
    let source = open_source(&mkv, &mut |_, _| true).unwrap();
    let mut d = Disc::open(source).unwrap();
    d.analyse(true, &mut |_, _| true).unwrap();
    assert_eq!(d.titles.len(), 1);
    let t = &d.titles[0];
    let starts: Vec<u64> = t.chapters.iter().map(|c| c.start_ms).collect();
    println!("geöffnet: {} ms, {} Tonspuren, Kapitel {starts:?}", t.ms, t.audio.len());
    assert!(t.ms.abs_diff(40_000) < 1_000, "Länge {}", t.ms);
    assert_eq!(t.audio.len(), disc.titles[ti].audio.len(), "Tonspuren");
    assert_eq!(starts.len(), chapters.len(), "Kapitel {starts:?} statt {chapters:?}");
    for (a, b) in starts.iter().zip(&chapters) {
        assert!(a.abs_diff(*b) <= 600, "Kapitel bei {a} statt {b}");
    }
    // Bild in der Mitte lässt sich zeigen
    let segs = discslim::engine::preview::title_segments(&d, 0, 0, t.chapters.len() - 1);
    assert!(discslim::engine::preview::still(&d.source, &segs, 20_000.0, true).is_some(), "kein Bild");

    // Geschnitten wieder ausspielen und prüfen
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    let mut e = ReauthorEntry::new(0, 0, t.chapters.len() - 1, ItemSettings::default());
    e.cut = Cut { start_ms: Some(5_000), end_ms: Some(25_000), exact: true, remove: false };
    plan.reauthor.push(e);
    let out = w.join("wieder.mpg");
    let s = run_backup(d, plan, Output::Mpeg { path: out, audio: None });
    let check = s.check.unwrap();
    println!("wieder ausgespielt: {check:?}");
    assert!(check.is_clean(), "{check:?}");
}

/// Andere MKV-Dateien (ohne MPEG-2-Bild) werden mit einer klaren Meldung abgelehnt.
#[test]
fn reject_mkv_without_mpeg2() {
    let w = work("mkv_fremd");
    std::fs::create_dir_all(&w).unwrap();
    // Kleinste MKV: EBML-Kopf, Segment mit einer H.264-Spur, ein leerer Cluster
    fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        v.extend_from_slice(&[0x01, 0, 0, 0, 0, 0, 0, body.len() as u8]);
        v.extend_from_slice(body);
        v
    }
    let head = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"matroska"));
    let entry = el(&[0xAE], &[el(&[0xD7], &[1]), el(&[0x83], &[1]), el(&[0x86], b"V_MPEG4/ISO/AVC")].concat());
    let tracks = el(&[0x16, 0x54, 0xAE, 0x6B], &entry);
    let cluster = el(&[0x1F, 0x43, 0xB6, 0x75], &el(&[0xE7], &[0]));
    let seg = el(&[0x18, 0x53, 0x80, 0x67], &[tracks, cluster].concat());
    let path = w.join("fremd.mkv");
    std::fs::write(&path, [head, seg].concat()).unwrap();
    let err = discslim::engine::import::open_source(&path, &mut |_, _| true).err().expect("sollte abgelehnt werden");
    println!("Meldung: {err}");
    assert!(err.contains("MPEG-2") && err.contains("V_MPEG4/ISO/AVC"), "{err}");
}

/// Bildluecken in Quelle und MKV vergleichen: PROBE_ISO=Pfad, PROBE_TITLES=n (Vorgabe 4).
#[test]
#[ignore]
fn probe_video_gaps() {
    let Ok(path) = std::env::var("PROBE_ISO") else { return };
    let n: usize = std::env::var("PROBE_TITLES").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
    let disc = open_analysed(Path::new(&path));
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    let mut base = 0i64; // Zeit in der Ausgabe (90 kHz)
    let list: Vec<usize> = (0..disc.titles.len()).filter(|i| disc.titles[*i].ms > 60_000).skip(std::env::var("PROBE_SKIP").ok().and_then(|v| v.parse().ok()).unwrap_or(0)).take(n).collect();
    for ti in list {
        let t = &disc.titles[ti];
        let mut e = ReauthorEntry::new(ti, 0, t.chapters.len() - 1, ItemSettings::default());
        e.cut = Cut { start_ms: Some(0), end_ms: Some(t.ms.min(480_000)), exact: true, remove: false };
        println!("Titel {ti}: {} ms, {} Kapitel, {} Zellen, Ausgabe ab {} ms", t.ms, t.chapters.len(), t.cells.len(), base / 90);
        discslim::engine::cut::entry_stream(&disc, &e, false, |ev| {
            if let discslim::engine::cut::StreamEvent::Vobu(v) = ev {
                let d = &v.data;
                let (s, end) = (i64::from(be32(d, PCI_OFF + 12)), i64::from(be32(d, PCI_OFF + 16)));
                let se = i64::from(be32(d, PCI_OFF + 20));
                let mut es = Vec::new();
                for p in d.chunks_exact(SECTOR) {
                    if let Some(x) = (!is_nav(p) && is_pack(p)).then(|| parse_video(p)).flatten() {
                        es.extend_from_slice(x.payload);
                    }
                }
                let pics = es.windows(4).filter(|w| *w == [0, 0, 1, 0]).count();
                let seq_end = es.windows(4).any(|w| w == [0, 0, 1, 0xB7]);
                let len = end - s;
                let step = if len > 0 && pics > 0 { len / pics as i64 } else { 0 };
                if step > 4_600 || pics == 0 || len <= 0 || (se != 0 && seq_end) {
                    println!("  Ausgabe {} ms (Titel {} ms): VOBU {} ms laut DVD, {pics} Bilder, Sequenzende {seq_end}, se_ptm {}", base / 90, v.out_t0_ms, len / 90, (se - s) / 90);
                }
                base += len;
            }
            Ok(())
        })
        .unwrap();
        plan.reauthor.push(e);
    }
    let w = work(&format!("bildluecken_{}", std::process::id()));
    let out = w.join("probe.mkv");
    run_backup(disc, plan, Output::Mkv { path: out.clone() });
    let (ch, ..) = check_mkv(&out);
    println!("Kapitel {ch:?}");
    let _ = std::fs::remove_dir_all(&w);
}

/// Tonblöcke der ersten Tonspur einer MKV-Datei: (Zeit in ms, Daten).
fn mkv_audio(path: &Path) -> Vec<(i64, Vec<u8>)> {
    let d = std::fs::read(path).unwrap();
    let seg = ebml_children(&d, 0, d.len()).into_iter().find(|e| e.0 == 0x1853_8067).unwrap();
    let mut out = Vec::new();
    for c in ebml_children(&d, seg.2, seg.2 + seg.3).into_iter().filter(|e| e.0 == 0x1F43_B675) {
        let mut t = 0i64;
        for b in ebml_children(&d, c.2, c.2 + c.3) {
            match b.0 {
                0xE7 => t = ebml_uint(&d, b.2, b.3) as i64,
                0xA3 if d[b.2] == 0x82 => out.push((t + i64::from(i16::from_be_bytes([d[b.2 + 1], d[b.2 + 2]])), d[b.2 + 4..b.2 + b.3].to_vec())),
                _ => {}
            }
        }
    }
    out
}

fn orange_cover(dir: &Path) -> PathBuf {
    let p = dir.join("cover.png");
    image::RgbImage::from_pixel(260, 366, image::Rgb([230, 120, 20])).save(&p).unwrap();
    p
}

/// Titelbild als Vorspann: Bild sichtbar, Ton stumm, der Film folgt unverändert danach.
#[test]
fn mkv_cover_intro() {
    let w = work("vorspann");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let ti = longest_title(&open_analysed(&src));
    // Einmal ab Titelanfang, einmal mitten im Film am Schlüsselbild geschnitten
    for (n, start) in [0u64, 7_300].into_iter().enumerate() {
        let mut plan = Plan::new(NO_TARGET);
        plan.mode = Mode::Reauthor;
        let mut e = ReauthorEntry::new(ti, 0, 0, ItemSettings::default());
        e.cut = Cut { start_ms: Some(start), end_ms: Some(start + 8_000), exact: false, remove: false };
        e.chapter_marks = Some(vec![start + 4_000]);
        plan.reauthor.push(e);
        plan.mkv_cover = Some(orange_cover(&w));
        let (plain, with) = (w.join(format!("ohne{n}.mkv")), w.join(format!("mit{n}.mkv")));
        run_backup(open_analysed(&src), plan.clone(), Output::Mkv { path: plain.clone() });
        plan.mkv_intro = Some(discslim::engine::intro::CoverIntro { ms: 3_000, fade: true });
        run_backup(open_analysed(&src), plan, Output::Mkv { path: with.clone() });

        let (ch0, v0, _, d0) = check_mkv(&plain);
        let (ch1, v1, _, d1) = check_mkv(&with);
        println!("ohne {ch0:?} {v0} {d0}, mit {ch1:?} {v1} {d1}");
        assert_eq!(ch1[0], 0);
        assert_eq!(ch1[1..].iter().map(|c| c - 3_000).collect::<Vec<_>>(), ch0, "Kapitel verschoben");
        assert!((v0 + 75).saturating_sub(v1) <= 2, "{v0} + 75 gegen {v1}");
        assert!((d1 - d0 - 3_000.0).abs() < 1.0);
        let bytes = std::fs::read(&with).unwrap();
        assert!(bytes.windows(8).any(|x| x == b"Vorspann"));

        // Ton: lückenlos, bis zum Film stumm, danach wie ohne Vorspann
        let (a0, a1) = (mkv_audio(&plain), mkv_audio(&with));
        assert!(a1[0].0 <= 40, "Ton beginnt erst bei {}", a1[0].0);
        assert!(a1.windows(2).all(|p| (p[1].0 - p[0].0) <= 45), "Lücke im Ton");
        let lead = a1.len() - a0.len();
        assert!(a1[..lead].iter().all(|b| b.1.iter().all(|x| *x == 0)), "Vorspann nicht stumm");
        assert!(a0.iter().zip(&a1[lead..]).all(|(x, y)| (y.0 - x.0 - 3_000).abs() <= 1 && x.1 == y.1), "Filmton verändert");

        // Wieder öffnen und ansehen
        let open = |p: &Path| {
            let mut d = Disc::open(discslim::engine::import::open_source(p, &mut |_, _| true).unwrap()).unwrap();
            d.analyse(true, &mut |_, _| true).unwrap();
            d
        };
        let (dp, dw) = (open(&plain), open(&with));
        let c = frame_rgb(&dw, 0, 1_500.0);
        assert!(c[0] > c[1] * 1.6 && c[1] > c[2] * 2.0, "Titelbild nicht zu sehen: {c:?}");
        assert!(frame_rgb(&dw, 0, 0.0).iter().all(|v| *v < 6.0), "beginnt nicht schwarz");
        for ms in [400.0, 3_000.0] {
            let (x, y) = (frame_rgb(&dp, 0, ms), frame_rgb(&dw, 0, ms + 3_000.0));
            assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 3.0), "Film bei {ms}: {x:?} gegen {y:?}");
        }
    }
}

/// Vorspann vor einer echten DVD: PROBE_ISO=Pfad, PROBE_START=ms, PROBE_COVER=Bild,
/// PROBE_OUT=Zieldatei.
#[test]
#[ignore]
fn probe_intro() {
    use discslim::engine::audio::{split_frames, Codec, MfDecoder};
    let Ok(path) = std::env::var("PROBE_ISO") else { return };
    let start = std::env::var("PROBE_START").ok().and_then(|v| v.parse().ok()).unwrap_or(600_000u64);
    let out = PathBuf::from(std::env::var("PROBE_OUT").unwrap());
    let disc = Disc::open(Source::open(Path::new(&path)).unwrap()).unwrap();
    let ti = longest_title(&disc);
    let mut plan = Plan::new(NO_TARGET);
    plan.mode = Mode::Reauthor;
    let mut e = ReauthorEntry::new(ti, 0, disc.titles[ti].chapters.len() - 1, ItemSettings::default());
    e.cut = Cut { start_ms: Some(start), end_ms: Some(start + 10_000), exact: false, remove: false };
    plan.reauthor.push(e);
    plan.mkv_cover = Some(std::env::var("PROBE_COVER").unwrap().into());
    plan.mkv_intro = Some(discslim::engine::intro::CoverIntro { ms: 3_000, fade: true });
    run_backup(disc, plan, Output::Mkv { path: out.clone() });
    let r = check_mkv(&out);
    println!("INTRO Kapitel {:?}, {} Bilder, {} ms", r.0, r.1, r.3);
    let a = mkv_audio(&out);
    let gap = a.windows(2).map(|p| p[1].0 - p[0].0).max().unwrap();
    let codec = if a[0].1.starts_with(&[0x0B, 0x77]) { Codec::Ac3 } else { Codec::Mpeg };
    println!("INTRO Ton {codec:?}, Beginn {} ms, größter Abstand {gap} ms, Rahmen einzeln: {}", a[0].0, a.iter().all(|f| split_frames(&f.1, codec).len() == 1));
    let mut dec = MfDecoder::new(codec, 2).unwrap();
    let mut level = vec![0f64; 14];
    for (t, f) in &a {
        for (_, pcm) in dec.decode(f, Some(*t as f64)) {
            let peak = pcm.iter().map(|v| f64::from(v.unsigned_abs())).fold(0.0, f64::max);
            let k = (*t / 1000).clamp(0, 13) as usize;
            level[k] = level[k].max(peak);
        }
    }
    println!("INTRO Spitzenpegel je Sekunde: {level:?}");
}