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
