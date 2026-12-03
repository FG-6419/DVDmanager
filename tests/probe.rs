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