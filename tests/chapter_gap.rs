//! Kleinerer Mindestabstand zwischen Kapitelmarken: Marken 0,6 s auseinander ergeben beim
//! Export zwei Kapitel. Eigene Testdatei (eigener Prozess), weil der Abstand global gilt.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;
use std::sync::Arc;

use discslim::demo;
use discslim::dvd::model::Disc;
use discslim::dvd::source::Source;
use discslim::engine::backup::{run, BackupMsg, BackupRequest, Output};
use discslim::engine::plan::*;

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

#[test]
fn marks_closer_than_a_second() {
    set_min_chapter_gap_ms(500);
    assert_eq!(min_chapter_gap_ms(), 500);
    let w = work("kapitelabstand");
    let src = demo::build_sample(&w, |_| {}).unwrap();
    let disc = open_analysed(&src);
    let ti = (0..disc.titles.len()).max_by_key(|i| disc.titles[*i].ms).unwrap();
    let last = disc.titles[ti].chapters.len() - 1;
    let mid = disc.titles[ti].ms / 2;
    let marks = vec![mid, mid + 600];

    let mut e = ReauthorEntry::new(ti, 0, last, ItemSettings::default());
    e.chapter_marks = Some(marks.clone());
    assert_eq!(e.output_marks(&disc).unwrap(), marks, "0,6 s Abstand bleibt bei 0,5 s Mindestabstand erhalten");
    let mut plan = Plan::new(u64::MAX / 4);
    plan.mode = Mode::Reauthor;
    plan.reauthor.push(e);
    let out = w.join("aus");
    let (tx, rx) = channel();
    run(BackupRequest { disc: Arc::new(open_analysed(&src)), plan, output: Output::Folder(out.clone()), deep_analysis: false }, tx, Arc::new(AtomicBool::new(false)));
    for m in rx.iter() {
        match m {
            BackupMsg::Done(_) => break,
            BackupMsg::Failed(e) => panic!("Export fehlgeschlagen: {e}"),
            BackupMsg::Cancelled => panic!("abgebrochen"),
            _ => {}
        }
    }
    let re = open_analysed(&out.join("VIDEO_TS"));
    let starts: Vec<u64> = re.titles[0].chapters.iter().map(|c| c.start_ms).collect();
    println!("Kapitel: {starts:?}, Marken {marks:?}");
    assert_eq!(starts.len(), 3, "zwei Marken 0,6 s auseinander ergeben drei Kapitel");
    assert!(starts[2] > starts[1], "zweites eigenes Kapitel nach dem ersten");
    let _ = std::fs::remove_dir_all(&w);
}
