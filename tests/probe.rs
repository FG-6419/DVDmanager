//! Untersuchung einer echten DVD (nur von Hand: DVDMANAGER_PROBE=Pfad).

use discslim::dvd::model::Disc;
use discslim::dvd::source::Source;
use discslim::dvd::vob::Nav;
use discslim::engine::preview::title_segments;

#[test]
#[ignore]
fn probe_angles() {
    let Ok(path) = std::env::var("DVDMANAGER_PROBE") else { return };
    let disc = Disc::open(Source::open(std::path::Path::new(&path)).unwrap()).unwrap();
    let t = &disc.titles[0];
    let segs = title_segments(&disc, 0, 0, t.chapters.len() - 1);
    println!("Abschnitte {}; Stücke im ersten: {}", segs.len(), segs[0].extents.len());
    for (label, with) in [("ohne Stücke", false), ("mit Stücken", true)] {
        let seg = &segs[0];
        let r = disc.source.reader(seg.space).unwrap();
        let mut vr = if with { seg.vobu_reader(r, u64::from(seg.first)) } else { discslim::engine::transcode::VobuReader::new(r, u64::from(seg.first), u64::from(seg.last) + 1) };
        let mut last = 0u64;
        let mut back = 0;
        let mut n = 0;
        while let Ok(Some((_, d))) = vr.next() {
            let t = Nav::cell_elapsed_ms(&d);
            if t + 1 < last {
                back += 1;
            }
            last = t;
            n += 1;
            if n >= 400 {
                break;
            }
        }
        println!("{label}: {n} VOBUs, {back} Rücksprünge, zuletzt {last} ms");
    }
    // VOBU-Liste für Sprünge muss zeitlich aufsteigen
    let seg = &segs[0];
    let mut r = disc.source.reader(seg.space).unwrap();
    let mut buf = Vec::new();
    let mut prev = 0;
    let mut bad = 0;
    for (k, v) in seg.vobus.iter().enumerate().step_by(97).take(60) {
        r.read(u64::from(*v), 1, &mut buf).unwrap();
        let t = Nav::cell_elapsed_ms(&buf);
        if k > 0 && t < prev {
            bad += 1;
        }
        prev = t;
    }
    println!("VOBU-Liste: {} Einträge, {bad} nicht aufsteigend", seg.vobus.len());

    // Jeder Winkel: Kennung der gelesenen VOBUs und Zeitverlauf
    for angle in 0..t.angles {
        let segs = discslim::engine::preview::title_segments_at(&disc, 0, 0, t.chapters.len() - 1, angle);
        let seg = &segs[0];
        let r = disc.source.reader(seg.space).unwrap();
        let mut vr = seg.vobu_reader(r, u64::from(seg.first));
        let mut ids = std::collections::BTreeSet::new();
        let (mut last, mut back, mut n) = (0u64, 0, 0);
        while let Ok(Some((_, d))) = vr.next() {
            ids.insert(Nav::vob_id(&d));
            let t = Nav::cell_elapsed_ms(&d);
            if t + 1 < last {
                back += 1;
            }
            last = t;
            n += 1;
            if n >= 200 {
                break;
            }
        }
        println!("Winkel {}: {} Abschnitte, VOB-Kennungen {ids:?}, {back} Rücksprünge, bis {last} ms", angle + 1, segs.len());
    }
}

/// Fortlaufendes Vorwärts-Schauen ab einer Stelle: meldet Lücken, Rücksprünge und das
/// Ende (DVDMANAGER_PROBE=Pfad, PROBE_TITLE=Nr. ab 0, PROBE_FROM=ms, PROBE_SECS=Dauer).
#[test]
#[ignore]
fn probe_forward() {
    let Ok(path) = std::env::var("DVDMANAGER_PROBE") else { return };
    let num = |k: &str, d: f64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let title = num("PROBE_TITLE", 0.0) as usize;
    let from = num("PROBE_FROM", 0.0);
    let secs = num("PROBE_SECS", 30.0);
    let disc = Disc::open(Source::open(std::path::Path::new(&path)).unwrap()).unwrap();
    let t = &disc.titles[title];
    println!("Titel {}: {} Kapitel, {} Zellen", title + 1, t.chapters.len(), t.cells.len());
    for c in &t.cells {
        println!("  Zelle pgc {} nr {} {} ms", c.pgc, c.cell_idx, c.ms);
    }
    let segs = title_segments(&disc, title, 0, t.chapters.len() - 1);
    let mut base = 0u64;
    for s in &segs {
        println!("  Abschnitt ab {base} ms: Sektoren {}..={} ({} ms, {} VOBUs)", s.first, s.last, s.ms, s.vobus.len());
        base += s.ms;
    }
    let h = discslim::engine::preview::spawn(disc.source.clone(), segs, 0.0, None, 1, None);
    h.cmd.send(discslim::engine::preview::PreviewCmd::SeekTime { ms: from, exact: true, id: 2 }).unwrap();
    let mut last: Option<f64> = None;
    let mut n = 0;
    loop {
        let f = match h.frames.recv_timeout(std::time::Duration::from_secs(10)) {
            Ok(f) => f,
            Err(_) => {
                println!("Kein Bild mehr nach {last:?} ms (Zeitüberschreitung)");
                break;
            }
        };
        if f.seek_id != 2 {
            continue;
        }
        if f.eos {
            println!("Ende gemeldet nach {last:?} ms");
            break;
        }
        if let Some(l) = last {
            let d = f.time_ms - l;
            if d > f.frame_ms * 1.6 || d <= 0.0 {
                println!("Sprung {l:.0} -> {:.0} ms ({d:+.0}), VOBU {:.0}..{:.0}", f.time_ms, f.key_t0, f.key_t1);
            }
        }
        if std::env::var("PROBE_KEYS").is_ok() && (f.key_t0 - f.time_ms).abs() < 1.0 {
            println!("Schlüsselbild {:.0}: VOBU {:.0}..{:.0}", f.time_ms, f.key_t0, f.key_t1);
        }
        if f.duration > 0.1 || f.duration <= 0.0 {
            println!("Bild {:.0} ms: Dauer {:.3} s", f.time_ms, f.duration);
        }
        last = Some(f.time_ms);
        n += 1;
        if f.time_ms > from + secs * 1000.0 {
            break;
        }
    }
    println!("{n} Bilder, zuletzt {last:?} ms");
}

/// Kanal umlegen bei echtem MPEG-Ton: kurzer Schnitt als VOB, einmal wie auf der DVD und
/// einmal umgelegt (DVDMANAGER_PROBE=Pfad, PROBE_TITLE, PROBE_OUT=Ordner).
#[test]
#[ignore]
fn probe_stereo_export() {
    use discslim::engine::audio::{split_frames, Codec, MfDecoder};
    use discslim::engine::backup::{run, BackupMsg, BackupRequest, Output};
    use discslim::engine::plan::*;
    let Ok(path) = std::env::var("DVDMANAGER_PROBE") else { return };
    let title: usize = std::env::var("PROBE_TITLE").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let out_dir = std::path::PathBuf::from(std::env::var("PROBE_OUT").unwrap());
    let mut disc = Disc::open(Source::open(std::path::Path::new(&path)).unwrap()).unwrap();
    disc.analyse(false, &mut |_, _| true).unwrap();
    let disc = std::sync::Arc::new(disc);
    let t = &disc.titles[title];
    let stream_of = |vob: &[u8]| -> Vec<u8> {
        let mut es = Vec::new();
        for s in vob.chunks_exact(2048) {
            let h = discslim::dvd::vob::pack_header_len(s);
            if h + 9 < s.len() && s[h..h + 3] == [0, 0, 1] && s[h + 3] == 0xC0 {
                let end = (h + 6 + usize::from(u16::from_be_bytes([s[h + 4], s[h + 5]]))).min(2048);
                let p = h + 9 + usize::from(s[h + 8]);
                es.extend_from_slice(&s[p..end]);
            }
        }
        es
    };
    let levels = |es: &[u8]| -> (f64, f64, f64, usize) {
        let mut dec = MfDecoder::full(Codec::Mpeg, 2).unwrap();
        let (mut l, mut r, mut d, mut n) = (0f64, 0f64, 0f64, 0usize);
        for (s, len) in split_frames(es, Codec::Mpeg) {
            for v in dec.decode_raw(&es[s..s + len]).chunks_exact(2) {
                l += f64::from(v[0]).powi(2);
                r += f64::from(v[1]).powi(2);
                d += f64::from(v[0] - v[1]).powi(2);
                n += 1;
            }
        }
        let k = n.max(1) as f64;
        ((l / k).sqrt(), (r / k).sqrt(), (d / k).sqrt(), n)
    };
    let mut results = Vec::new();
    for fix in [StereoFix::Off, StereoFix::LeftToBoth, StereoFix::RightToBoth] {
        let mut plan = Plan::new(NO_TARGET);
        plan.mode = Mode::Reauthor;
        let mut s = ItemSettings::default();
        s.stereo[0] = fix;
        let mut e = ReauthorEntry::new(title, 0, t.chapters.len() - 1, s);
        e.cut = Cut { start_ms: Some(600_000), end_ms: Some(660_000), exact: false, remove: false };
        plan.reauthor.push(e);
        let out = out_dir.join(format!("{fix:?}.vob"));
        let (tx, rx) = std::sync::mpsc::channel();
        run(BackupRequest { disc: disc.clone(), plan, output: Output::Vob(out.clone()), deep_analysis: false }, tx, std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
        for m in rx.iter() {
            match m {
                BackupMsg::Done(s) => {
                    println!("{fix:?}: {s:?}");
                    break;
                }
                BackupMsg::Failed(e) => panic!("{e}"),
                _ => {}
            }
        }
        let vob = std::fs::read(&out).unwrap();
        let es = stream_of(&vob);
        let (l, r, d, n) = levels(&es);
        println!("{fix:?}: {} Bytes Ton, {n} Abtastwerte, RMS links {l:.4}, rechts {r:.4}, Unterschied {d:.4}", es.len());
        results.push(es.len());
    }
}

/// Cover-Scan zerlegen (DVDMANAGER_COVER=Scan, PROBE_OUT=Ordner für die Ergebnisse).
#[test]
#[ignore]
fn probe_cover() {
    use discslim::engine::cover::{CoverScan, OUT_WIDTH};
    let Ok(path) = std::env::var("DVDMANAGER_COVER") else { return };
    let out = std::path::PathBuf::from(std::env::var("PROBE_OUT").unwrap());
    let t = std::time::Instant::now();
    let scan = CoverScan::load(std::path::Path::new(&path)).unwrap();
    println!("geladen in {:?}", t.elapsed());
    let l = scan.detect();
    println!("Aufteilung {l:?}");
    let t = std::time::Instant::now();
    let (a, b) = scan.split(&l, OUT_WIDTH, true);
    println!("zerlegt in {:?}: vorn {}x{}, hinten {}x{}", t.elapsed(), a.width(), a.height(), b.width(), b.height());
    a.save(out.join("vorn.png")).unwrap();
    b.save(out.join("hinten.png")).unwrap();
}
/// Neigung echter Scans erkennen: PROBE_IMAGES=Pfade mit | getrennt; PROBE_TILTS=Grad,…
/// dreht das Bild vorher künstlich.
#[test]
#[ignore]
fn probe_tilt() {
    use discslim::engine::cover::{CoverScan, Pose};
    let Ok(list) = std::env::var("PROBE_IMAGES") else { return };
    let tilts: Vec<f32> = std::env::var("PROBE_TILTS").unwrap_or_default().split(',').filter_map(|v| v.parse().ok()).collect();
    for p in list.split('|') {
        let scan = CoverScan::load(std::path::Path::new(p)).unwrap();
        let t0 = std::time::Instant::now();
        let l = scan.detect();
        println!("TILT {:>5} Grad, {:?}, Rücken {:?}, {} ms: {p}", f32::from(l.pose.tilt) / 100.0, l.crop, l.spine, t0.elapsed().as_millis());
        for t in &tilts {
            let turned = CoverScan::from_image(scan.small_posed(Pose { turn: l.pose.turn, tilt: (t * 100.0) as i16 }));
            println!("TILT    {t} Grad gekippt -> {}", f32::from(turned.detect_turned(0).pose.tilt) / 100.0);
        }
    }
}