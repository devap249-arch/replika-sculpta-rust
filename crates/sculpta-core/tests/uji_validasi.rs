//! Tes validasi masukan DSL (temuan uji eksternal):
//! segmen raksasa tidak boleh OOM, angka tidak masuk akal
//! (negatif/nol/nan/inf) ditolak dengan nomor baris, exposure
//! dan resolusi render divalidasi di semua jalur. Yang sah
//! (posisi negatif, exposure 1.5) harus tetap jalan.
use sculpta_core::run_script;
use std::time::Instant;

fn err(src: &str) -> String {
    match run_script(src) {
        Ok(_) => panic!("script seharusnya ditolak: {src:?}"),
        Err(e) => e,
    }
}

fn tmp(nama: &str) -> String {
    let dir = std::env::temp_dir()
        .join(format!("sculpta-uji-validasi-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(nama).to_string_lossy().into_owned()
}

// ---------------------------------------------------------- OOM

#[test]
fn sphere_raksasa_error_cepat_bukan_oom() {
    let mulai = Instant::now();
    let e = err("sphere bola 1 100000 100000\n");
    assert!(mulai.elapsed().as_secs() < 5,
            "penolakan harus cepat, bukan alokasi dulu: {:?}", mulai.elapsed());
    assert!(e.contains("baris 1"), "{e}");
    assert!(e.contains("batas per primitif"), "{e}");
    assert!(e.contains("2000000"), "batas disebut di pesan: {e}");
}

#[test]
fn primitif_dan_operasi_raksasa_ditolak() {
    for src in [
        "cylinder tabung 1 2 10000000\n",
        "cone kerucut 1 2 10000000\n",
        "torus donat 2 0.5 100000 100000\n",
        "curve lengkung 0 0 0 1 1 0 2 1 0 3 0 0 100000 0.1 100000\n",
        "box b 1 1 1\nsubdivide b 30\n",
        "box b 1 1 1\nsubdivision b 30\n",
        "box b 1 1 1\narray b 100000000 2 0 0\n",
        "box b 1 1 1\nbevel b 0.1 1000\n",
        "plane p 2 2\nscrew p 360 10000000 1\n",
    ] {
        let e = err(src);
        assert!(e.contains("baris"), "{src:?} -> {e}");
    }
    // Teks sangat panjang juga dicek sebelum dibangun.
    let panjang = format!("text judul 1 0.2 {}\n", "A".repeat(20_000));
    assert!(err(&panjang).contains("batas"), "teks raksasa ditolak");
}

#[test]
fn segmen_tidak_valid_tidak_diganti_default_diam_diam() {
    assert!(err("sphere bola 1 abc\n").contains("baris 1"));
    assert!(err("sphere bola 1 2\n").contains("segmen sphere"));
    assert!(err("cylinder tabung 1 2 -5\n").contains("baris 1"));
    assert!(err("box b 1 1 1\nsubdivide b 0\n").contains("baris 2"));
    assert!(err("box b 1 1 1\narray b 0 2 0 0\n").contains("baris 2"));
}

// ------------------------------------------------- angka mustahil

#[test]
fn dimensi_negatif_dan_nol_ditolak() {
    for (src, kata) in [
        ("box b -1 2 2\n", "lebar box"),
        ("box b 1 0 2\n", "kedalaman box"),
        ("sphere bola 0\n", "radius sphere"),
        ("sphere bola -1\n", "radius sphere"),
        ("cylinder tabung 0 2\n", "radius cylinder"),
        ("cylinder tabung 1 -2\n", "tinggi cylinder"),
        ("cone kerucut -1 2\n", "radius cone"),
        ("plane p -2 2\n", "lebar plane"),
        ("torus donat 2 0\n", "radius minor torus"),
        ("text judul -1 0.2 Halo\n", "tinggi teks"),
        ("text judul 1 0 Halo\n", "tebal teks"),
    ] {
        let e = err(src);
        assert!(e.contains("baris 1") && e.contains(kata),
                "{src:?} -> {e}");
        assert!(e.contains("harus > 0"), "{src:?} -> {e}");
    }
}

#[test]
fn nan_dan_inf_ditolak_di_semua_tempat() {
    for src in [
        "box b nan 1 1\n",
        "box b 1 1 inf\n",
        "sphere bola -inf\n",
        "box b 1 1 1\nmove b nan 0 0\n",
        "box b 1 1 1 at inf 0 0\n",
        "unit nan\nbox b 1 1 1\n",
        "box b 1 1 1\nkeyframe b 1 loc nan 0 0\n",
        "fcurve b insert 1 loc nan\n",
        "anim fps inf\n",
    ] {
        let e = err(src);
        assert!(e.contains("berhingga") || e.contains("fps"),
                "{src:?} -> {e}");
    }
    let path = tmp("nan.png");
    let e = err(&format!("box b 1 1 1\nrender {path} exposure nan\n"));
    assert!(e.contains("baris 2"), "{e}");
}

#[test]
fn skala_nol_dan_negatif_ditolak_mirror_tetap_jalan() {
    let e = err("box b 1 1 1\nscale b 1 1 0\n");
    assert!(e.contains("baris 2") && e.contains("skala z"), "{e}");
    let e = err("box b 1 1 1\nscale b -1 1 1\n");
    assert!(e.contains("mirror"), "pesan menunjuk mirror: {e}");
    assert!(err("box b 1 1 1\nkeyframe b 1 scale 0 1 1\n")
        .contains("skala keyframe"));
    assert!(err("box b 1 1 1\ngeonodes g node t transform b scale -1 1 1\n")
        .contains("skala geonodes"));
    // Cermin lewat perintah mirror tetap sah.
    run_script("box b 1 1 1 at 2 0 0\nmirror b x\n").unwrap();
    run_script("box b 1 1 1\nscale b 2 0.5 1\n").unwrap();
}

// --------------------------------------------- exposure/resolusi

#[test]
fn exposure_negatif_ditolak_semua_jalur() {
    let png = tmp("exposure.png");
    let e = err(&format!(
        "box b 1 1 1\nrender {png} 64 48 exposure -0.2\n"));
    assert!(e.contains("baris 2") && e.contains("exposure"), "{e}");
    assert!(e.contains("pengali kecerahan") && e.contains("1.0"),
            "pesan menjelaskan exposure: {e}");
    assert!(!std::path::Path::new(&png).exists(),
            "render ditolak tidak menulis file");
    assert!(err(&format!("box b 1 1 1\nrender {png} exposure 0\n"))
        .contains("exposure"));
    assert!(err(&format!(
        "box b 1 1 1\nrenderanim {} 1 2 exposure -1\n", tmp("anim")))
        .contains("exposure"));
    assert!(err(&format!(
        "box b 1 1 1\ncomp node r render width 64 height 48\n\
         comp output r {png} exposure -0.2\n"))
        .contains("exposure"));
    assert!(err(&format!(
        "grease render {png} width 64 height 48 exposure -1\n"))
        .contains("exposure"));
    assert!(err(&format!(
        "seq render {} exposure -1\n", tmp("seq.mp4")))
        .contains("exposure"));
}

#[test]
fn resolusi_dan_jumlah_render_ditolak() {
    let png = tmp("resolusi.png");
    for src in [
        format!("box b 1 1 1\nrender {png} 0 0\n"),
        format!("box b 1 1 1\nrender {png} 8 8\n"),
        format!("box b 1 1 1\nrender {png} 100000 100000\n"),
        format!("box b 1 1 1\nrender {png} 64 48 samples 0\n"),
        format!("box b 1 1 1\nrender {png} 64 48 aa 0\n"),
        format!("box b 1 1 1\nrenderanim {} 1 2 0 0\n", tmp("anim2")),
        format!("box b 1 1 1\nrenderanim {} 1 2 fps 0\n", tmp("anim3")),
        "comp node r render width 0 height 0\n".to_string(),
        "comp node r render width 64 height 48 samples 0\n".to_string(),
        format!("grease render {png} width 0 height 0\n"),
        format!("grease anim {} 1 2 fps 0\n", tmp("grease")),
        format!("seq render {} width 0 height 0\n", tmp("seq2.mp4")),
        format!("seq render {} fps -12\n", tmp("seq3.mp4")),
        "anim fps 0\n".to_string(),
    ] {
        let e = err(&src);
        assert!(e.contains("baris"), "{src:?} -> {e}");
    }
    let e = err(&format!("box b 1 1 1\nrender {png} 0 0\n"));
    assert!(e.contains("16x16"), "minimum disebut: {e}");
}

// ------------------------------------------------------ yang sah

#[test]
fn posisi_negatif_dan_exposure_sah_tetap_jalan() {
    let r = run_script(
        "box b 1 1 1 at -5 -2 -1\nsphere bola 0.5 16 8 at -1 -1 2\n\
         sphere polos 0.9 at 2.6 0 1\ntorus donat 1 0.2 at 0 0 2\n\
         move b -1 0.5 -0.25\ncheck\n").unwrap();
    assert_eq!(r.scene.objects.len(), 4);
    let c = r.scene.objects[0].mesh.centroid();
    assert!(c[0] < -5.0 && c[1] < 0.0, "centroid negatif: {c:?}");

    let png = tmp("sah.png");
    let r = run_script(&format!(
        "box b 1 1 1 at -1 0 0\nrender {png} 64 48 aa 1 exposure 1.5\n"))
        .unwrap();
    assert_eq!(r.renders.len(), 1);
    assert!(std::path::Path::new(&png).exists());
    // Exposure gelap yang sah (0 < e < 1) juga jalan.
    run_script(&format!(
        "box b 1 1 1\nrender {png} 32 24 aa 1 exposure 0.5\n")).unwrap();
}
