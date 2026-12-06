//! Kanal umlegen bei Dolby Digital: Neu kodierter Ton liegt zeitgleich zum Original.

#[cfg(windows)]
mod ac3 {
    use discslim::engine::audio::*;
    use discslim::engine::audiofade::ac3::crc_ok;
    use discslim::engine::plan::StereoFix;
    use discslim::engine::stereo::Ac3Fixer;

    const FRAMES: usize = 80;

    /// Links: Ton mit einem kurzen Knack bei Rahmen 30; rechts: Stille.
    fn left_only() -> Vec<f32> {
        let n = 1536 * FRAMES;
        let click = 1536 * 30 + 700;
        let mut pcm = vec![0f32; n * 2];
        for i in 0..n {
            let t = i as f32 / 48_000.0;
            let mut v = (t * 330.0 * std::f32::consts::TAU).sin() * 0.05;
            if (click..click + 24).contains(&i) {
                v = 0.9;
            }
            pcm[i * 2] = v;
        }
        pcm
    }

    fn decode(es: &[u8]) -> Vec<f32> {
        let mut dec = MfDecoder::full(Codec::Ac3, 2).expect("AC-3-Decoder");
        let mut out = Vec::new();
        for (s, l) in ac3_frames(es) {
            out.extend(dec.decode_raw(&es[s..s + l]));
        }
        out
    }

    fn peak(pcm: &[f32], ch: usize) -> usize {
        let mut best = (0, 0f32);
        for (i, v) in pcm.chunks_exact(2).enumerate() {
            if v[ch].abs() > best.1 {
                best = (i, v[ch].abs());
            }
        }
        best.0
    }

    fn rms(pcm: &[f32], ch: usize) -> f64 {
        let v: Vec<f64> = pcm.chunks_exact(2).map(|p| f64::from(p[ch])).collect();
        (v.iter().map(|x| x * x).sum::<f64>() / v.len().max(1) as f64).sqrt()
    }

    /// Programmstrom aus AC-3-Paketen (Spur 0), dazwischen je ein Füllpaket, wie Bildpakete.
    fn vob_with(es: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut pos = 0;
        while pos < es.len() {
            let mut s = vec![0u8; 2048];
            s[..4].copy_from_slice(&[0, 0, 1, 0xBA]);
            s[4] = 0x44;
            s[13] = 0xF8;
            s[14..18].copy_from_slice(&[0, 0, 1, 0xBD]);
            let take = (es.len() - pos).min(2048 - 14 - 9 - 4);
            let pes_len = 3 + 4 + take;
            s[18..20].copy_from_slice(&(pes_len as u16).to_be_bytes());
            s[20] = 0x81;
            s[21] = 0x00;
            s[22] = 0;
            s[23] = 0x80; // AC-3, Spur 0
            s[24] = 1;
            s[27..27 + take].copy_from_slice(&es[pos..pos + take]);
            let used = 27 + take;
            if 2048 - used >= 7 {
                s[used..used + 4].copy_from_slice(&[0, 0, 1, 0xBE]);
                s[used + 4..used + 6].copy_from_slice(&((2048 - used - 6) as u16).to_be_bytes());
                s[used + 6..].fill(0xFF);
            }
            pos += take;
            out.extend_from_slice(&s);
            // Füllpaket mit erkennbarem Inhalt
            let mut f = vec![0x5Au8; 2048];
            f[..4].copy_from_slice(&[0, 0, 1, 0xBA]);
            f[13] = 0xF8;
            f[14..18].copy_from_slice(&[0, 0, 1, 0xBE]);
            f[18..20].copy_from_slice(&(2048u16 - 20).to_be_bytes());
            out.extend_from_slice(&f);
        }
        out
    }

    fn es_of(vob: &[u8]) -> Vec<u8> {
        let mut es = Vec::new();
        for s in vob.chunks_exact(2048) {
            if s[17] == 0xBD && s[23] == 0x80 {
                let len = usize::from(u16::from_be_bytes([s[18], s[19]]));
                es.extend_from_slice(&s[27..20 + len]);
            }
        }
        es
    }

    #[test]
    fn vob_file_left_to_both() {
        let mut enc = MfEncoder::new(2, 192).expect("AC-3-Encoder");
        let mut es = Vec::new();
        enc.encode(&left_only(), &mut es);
        enc.finish(&mut es);
        let vob = vob_with(&es);
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("testwork").join("stereo");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Auf zwei Dateien verteilt, wie VTS_01_1/2.VOB; die Grenze liegt mitten im Strom
        let half = vob.len() / 2 / 2048 * 2048;
        let (p1, p2) = (dir.join("VTS_01_1.VOB"), dir.join("VTS_01_2.VOB"));
        std::fs::write(&p1, &vob[..half]).unwrap();
        std::fs::write(&p2, &vob[half..]).unwrap();
        // Erst ab Rahmen 20 umlegen (wie ein zweiter Titel mit eigener Einstellung)
        let frames = ac3_frames(&es);
        let from_frame = 20;
        let zone_sector = (frames[from_frame].0 / (2048 - 14 - 9 - 4)) as u64 * 2;
        let mut fixes = [StereoFix::Off; 8];
        fixes[0] = StereoFix::LeftToBoth;
        let group = discslim::engine::stereo::ZonedGroup { files: vec![p1.clone(), p2.clone()], zones: vec![(0, [StereoFix::Off; 8]), (zone_sector, fixes)] };
        let r = discslim::engine::stereo::fix_groups(&[group], &mut |_| true).unwrap();
        assert_eq!(r.tracks, 1, "{r:?}");
        assert!(r.notes.is_empty(), "{r:?}");
        let mut after = std::fs::read(&p1).unwrap();
        after.extend(std::fs::read(&p2).unwrap());
        assert_eq!(after.len(), vob.len());
        // Nur Tonbytes geändert
        for (k, (a, b)) in vob.chunks_exact(2048).zip(after.chunks_exact(2048)).enumerate() {
            if a[17] != 0xBD {
                assert_eq!(a, b, "Paket {k} verändert");
            } else {
                assert_eq!(a[..27], b[..27], "Kopf von Paket {k} verändert");
            }
        }
        let fixed = es_of(&after);
        assert_eq!(fixed.len(), es.len());
        // Rahmen vor dem Abschnitt bleiben Byte für Byte gleich
        // Ein Rahmen gehört zum Abschnitt, wenn er in einem Paket des Abschnitts beginnt.
        let zone_byte = (zone_sector / 2) as usize * (2048 - 14 - 9 - 4);
        let unchanged = frames.iter().find(|f| f.0 >= zone_byte).map(|f| f.0).unwrap();
        let first_diff = fixed.iter().zip(&es).position(|(a, b)| a != b);
        assert!(first_diff.is_some_and(|d| d >= unchanged), "Ton vor dem Abschnitt verändert ab Byte {first_diff:?}, Abschnitt ab {unchanged}");
        let a = decode(&es);
        let b = decode(&fixed);
        let n = 1536 * 2;
        assert!(rms(&b[..n * (from_frame - 2)], 1) < 0.001, "vor dem Abschnitt rechts still");
        assert!(rms(&b[n * (from_frame + 2)..n * 70], 1) > 0.02, "im Abschnitt rechts hörbar: {}", rms(&b[n * (from_frame + 2)..n * 70], 1));
        assert_eq!(peak(&a, 0), peak(&b, 1), "Knack rechts an derselben Stelle");
    }

    #[test]
    fn left_to_both_192() {
        check(192);
    }

    #[test]
    fn left_to_both_448() {
        check(448);
    }

    fn check(kbps: u32) {
        let mut enc = MfEncoder::new(2, kbps).expect("AC-3-Encoder");
        let mut es = Vec::new();
        enc.encode(&left_only(), &mut es);
        enc.finish(&mut es);
        let frames = ac3_frames(&es);
        assert!(frames.len() >= FRAMES - 2, "{} Rahmen", frames.len());

        let mut fixer = Ac3Fixer::new(&es[frames[0].0..frames[0].0 + frames[0].1]).expect("Fixer");
        let mut out_frames = Vec::new();
        for &(s, l) in &frames {
            out_frames.extend(fixer.feed(&es[s..s + l], StereoFix::LeftToBoth));
        }
        out_frames.extend(fixer.finish());
        assert_eq!(out_frames.len(), frames.len());
        let replaced = out_frames.iter().filter(|f| f.is_some()).count();
        assert!(replaced + 2 >= frames.len(), "nur {replaced} von {} Rahmen ersetzt", frames.len());

        // Ersatz an derselben Stelle, gleiche Größe, gültige Prüfsummen
        let mut fixed = es.clone();
        for (&(s, l), f) in frames.iter().zip(&out_frames) {
            if let Some(f) = f {
                assert_eq!(f.len(), l);
                assert!(crc_ok(f), "Prüfsumme");
                fixed[s..s + l].copy_from_slice(f);
            }
        }

        let a = decode(&es);
        let b = decode(&fixed);
        assert!(rms(&a, 1) < 0.001, "Original rechts still");
        assert!(rms(&b, 1) > 0.02, "rechts jetzt hörbar: {}", rms(&b, 1));
        let (pa, pl, pr) = (peak(&a, 0) as i64, peak(&b, 0) as i64, peak(&b, 1) as i64);
        eprintln!("Knack: Original {pa}, neu links {pl}, rechts {pr}");
        assert!((pl - pa).abs() <= 8, "Versatz links {} Abtastwerte", pl - pa);
        assert!((pr - pa).abs() <= 8, "Versatz rechts {} Abtastwerte", pr - pa);
    }
}

#[cfg(windows)]
mod mpeg {
    use discslim::engine::audio::*;
    use discslim::engine::plan::StereoFix;
    use discslim::engine::stereo::Ac3Fixer;

    const FRAMES: usize = 100;
    const CLICK: usize = 1152 * 40 + 500;

    /// Links: leiser Ton mit einem kurzen Knack; rechts: Stille.
    fn left_only() -> Vec<f32> {
        let n = 1152 * FRAMES;
        let mut pcm = vec![0f32; n * 2];
        for i in 0..n {
            let t = i as f32 / 48_000.0;
            let mut v = (t * 330.0 * std::f32::consts::TAU).sin() * 0.05;
            if (CLICK..CLICK + 24).contains(&i) {
                v = 0.9;
            }
            pcm[i * 2] = v;
        }
        pcm
    }

    pub fn encode(kbps: u32) -> Vec<u8> {
        let mut enc = MfEncoder::for_codec(Codec::Mpeg, 2, kbps).expect("MPEG-Encoder");
        let mut es = Vec::new();
        enc.encode(&left_only(), &mut es);
        enc.finish(&mut es);
        es
    }

    fn decode(es: &[u8]) -> Vec<f32> {
        let mut dec = MfDecoder::full(Codec::Mpeg, 2).expect("MPEG-Decoder");
        let mut out = Vec::new();
        for (s, l) in split_frames(es, Codec::Mpeg) {
            out.extend(dec.decode_raw(&es[s..s + l]));
        }
        out
    }

    /// Erster Abtastwert über der halben Knack-Höhe
    fn onset(pcm: &[f32], ch: usize) -> i64 {
        pcm.chunks_exact(2).position(|v| v[ch].abs() > 0.45).map(|p| p as i64).unwrap_or(-1)
    }

    fn rms(pcm: &[f32], ch: usize) -> f64 {
        let v: Vec<f64> = pcm.chunks_exact(2).map(|p| f64::from(p[ch])).collect();
        (v.iter().map(|x| x * x).sum::<f64>() / v.len().max(1) as f64).sqrt()
    }

    /// Ersetzt die Rahmen von `es` mit dem Fixer; liefert neuen Strom und Zahl ersetzter Rahmen.
    fn fix(es: &[u8], fixer: Ac3Fixer) -> (Vec<u8>, usize) {
        let mut fixer = fixer;
        let frames = split_frames(es, Codec::Mpeg);
        let mut out = Vec::new();
        for &(s, l) in &frames {
            out.extend(fixer.feed(&es[s..s + l], StereoFix::LeftToBoth));
        }
        out.extend(fixer.finish());
        assert_eq!(out.len(), frames.len());
        let mut fixed = es.to_vec();
        let mut n = 0;
        for (&(s, l), f) in frames.iter().zip(&out) {
            if let Some(f) = f {
                assert_eq!(f.len(), l);
                fixed[s..s + l].copy_from_slice(f);
                n += 1;
            }
        }
        (fixed, n)
    }

    /// Misst die Laufzeit von Decoder und Encoder (nur von Hand).
    #[test]
    #[ignore]
    fn measure_delay() {
        let es = encode(224);
        let first = split_frames(&es, Codec::Mpeg)[0];
        let (fixed, _) = fix(&es, Ac3Fixer::new_mpeg(&es[first.0..first.0 + first.1]).unwrap().with_delay(0));
        let (a, b) = (decode(&es), decode(&fixed));
        println!("Knack: Original {}, umgelegt rechts {} → Laufzeit {}", onset(&a, 0), onset(&b, 1), onset(&b, 1) - onset(&a, 0));
    }

    /// MPEG-Ton in VOB-Paketen (Strom 0xC0), dazwischen Füllpakete: nur Tonbytes ändern sich.
    #[test]
    fn vob_file_left_to_both() {
        let es = encode(224);
        // Drei Rahmen (je 672 Bytes) und ein Byte je Paket: Die Paketgrenzen wandern durch
        // die Rahmen, anfangs mitten durch deren Kopf.
        let room = 672 * 3 + 1;
        let mut vob = Vec::new();
        let mut pos = 0;
        while pos < es.len() {
            let mut s = vec![0u8; 2048];
            s[..4].copy_from_slice(&[0, 0, 1, 0xBA]);
            s[4] = 0x44;
            s[13] = 0xF8;
            s[14..18].copy_from_slice(&[0, 0, 1, 0xC0]);
            let take = (es.len() - pos).min(room);
            s[18..20].copy_from_slice(&((3 + take) as u16).to_be_bytes());
            s[20] = 0x81;
            s[23..23 + take].copy_from_slice(&es[pos..pos + take]);
            let used = 23 + take;
            if 2048 - used >= 7 {
                s[used..used + 4].copy_from_slice(&[0, 0, 1, 0xBE]);
                s[used + 4..used + 6].copy_from_slice(&((2048 - used - 6) as u16).to_be_bytes());
                s[used + 6..].fill(0xFF);
            }
            pos += take;
            vob.extend_from_slice(&s);
            let mut f = vec![0x5Au8; 2048];
            f[..4].copy_from_slice(&[0, 0, 1, 0xBA]);
            f[13] = 0xF8;
            f[14..18].copy_from_slice(&[0, 0, 1, 0xBE]);
            f[18..20].copy_from_slice(&(2048u16 - 20).to_be_bytes());
            vob.extend_from_slice(&f);
        }
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("testwork").join("stereo_mpeg");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("VTS_01_1.VOB");
        std::fs::write(&path, &vob).unwrap();
        let mut fixes = [StereoFix::Off; 8];
        fixes[0] = StereoFix::LeftToBoth;
        let group = discslim::engine::stereo::ZonedGroup::whole(vec![path.clone()], fixes);
        let r = discslim::engine::stereo::fix_groups(&[group], &mut |_| true).unwrap();
        assert_eq!(r.tracks, 1, "{r:?}");
        assert!(r.notes.is_empty(), "{r:?}");
        let after = std::fs::read(&path).unwrap();
        assert_eq!(after.len(), vob.len());
        let mut fixed = Vec::new();
        for (k, (a, b)) in vob.chunks_exact(2048).zip(after.chunks_exact(2048)).enumerate() {
            if a[17] != 0xC0 {
                assert_eq!(a, b, "Paket {k} verändert");
            } else {
                assert_eq!(a[..23], b[..23], "Kopf von Paket {k} verändert");
                let len = usize::from(u16::from_be_bytes([b[18], b[19]]));
                fixed.extend_from_slice(&b[23..20 + len]);
            }
        }
        assert_eq!(fixed.len(), es.len());
        let (a, b) = (decode(&es), decode(&fixed));
        assert!(rms(&b, 1) > 0.02, "rechts hörbar: {}", rms(&b, 1));
        assert_eq!(onset(&a, 0), onset(&b, 1), "Knack rechts an derselben Stelle");
        // Jeder Rahmen umgelegt (bis auf die Ränder): rechts klingt wie links
        let per = 1152 * 2;
        let n = b.len() / per;
        let odd: Vec<usize> = (3..n.saturating_sub(3))
            .filter(|k| {
                let f = &b[k * per..(k + 1) * per];
                let d: f64 = f.chunks_exact(2).map(|p| f64::from(p[0] - p[1]).powi(2)).sum();
                let e: f64 = f.chunks_exact(2).map(|p| f64::from(p[0]).powi(2)).sum();
                d > 0.04 * e
            })
            .collect();
        assert!(odd.is_empty(), "Rahmen nicht umgelegt: {odd:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn left_to_both_224() {
        check(224);
    }

    #[test]
    fn left_to_both_384() {
        check(384);
    }

    fn check(kbps: u32) {
        let es = encode(kbps);
        let frames = split_frames(&es, Codec::Mpeg);
        assert!(frames.len() >= FRAMES - 2, "{} Rahmen", frames.len());
        let first = frames[0];
        let (fixed, replaced) = fix(&es, Ac3Fixer::new_mpeg(&es[first.0..first.0 + first.1]).expect("Fixer"));
        assert!(replaced + 2 >= frames.len(), "nur {replaced} von {} Rahmen ersetzt", frames.len());
        let a = decode(&es);
        let b = decode(&fixed);
        assert!(rms(&a, 1) < 0.001, "Original rechts still");
        assert!(rms(&b, 1) > 0.02, "rechts jetzt hörbar: {}", rms(&b, 1));
        let (pa, pl, pr) = (onset(&a, 0), onset(&b, 0), onset(&b, 1));
        eprintln!("Knack: Original {pa}, neu links {pl}, rechts {pr}");
        assert!(pa > 0);
        assert!((pl - pa).abs() <= 8, "Versatz links {} Abtastwerte", pl - pa);
        assert!((pr - pa).abs() <= 8, "Versatz rechts {} Abtastwerte", pr - pa);
    }
}