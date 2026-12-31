//! Tes perbaikan putaran 4 bagian D: bundle distorsi+Huber,
//! TTF GSUB/GPOS, grease onion/tween, boolean eksak i128,
//! USDA references + variant set.
use sculpta_core::csg::{boolean, boolean_exact, orient3d_exact_sign,
                        BoolOp, Frac128};
use sculpta_core::mesh::{audit, Object, Scene};
use sculpta_core::perbaikan2::{bundle_adjust_distorted,
                               project_distorted};
use sculpta_core::perbaikan2_media::{text_ttf_mesh,
                                     text_ttf_mesh_shaped,
                                     ttf_shaping_info, ttf_table_tags};
use sculpta_core::perbaikan3::BundleCamera;
use sculpta_core::prim::box_mesh;
use sculpta_core::stage6::{
    draw_grease_onion, from_usda_variant, grease_resample,
    grease_tween_frame, parse_usda_references,
    parse_usda_variant_set, to_usda, to_usda_variant_set,
    to_usda_with_references, CompImage, Stroke, UsdReference,
};

// ---------------------------------------------------------- bundle

fn lcg(state: &mut u64) -> f64 {
    *state = state.wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    ((*state >> 33) as f64) / (1u64 << 31) as f64 - 1.0
}

#[test]
fn bundle_distorsi_k1k2_dan_huber_outlier() {
    let (focal, cx, cy) = (800.0, 320.0, 240.0);
    let (k1_true, k2_true) = (-0.16, 0.04);
    // Kamera cukup dekat + titik menyebar lebar supaya koordinat
    // ternormalisasi mencapai ~0,5: distorsi radial (dan beda
    // k1 vs k2) benar-benar teramati, bukan degenerat di pusat.
    let cam_pos = [[-3.5, -4.5, 2.0], [3.5, -4.5, 1.5],
                   [-4.5, 3.5, 2.5], [4.5, 4.0, 2.0]];
    let true_cams: Vec<BundleCamera> = cam_pos.iter()
        .map(|&p| BundleCamera::from_look_at(p, [0.0, 0.0, 0.0]))
        .collect();
    let mut st = 0x1234_5678u64;
    let true_points: Vec<[f64; 3]> = (0..40).map(|_| {
        [lcg(&mut st) * 2.0, lcg(&mut st) * 2.0, lcg(&mut st) * 1.4]
    }).collect();
    let mut obs = Vec::new();
    let mut outlier_idx = Vec::new();
    for (ci, cam) in true_cams.iter().enumerate() {
        for (pi, p) in true_points.iter().enumerate() {
            let mut uv = project_distorted(cam, *p, focal, cx, cy,
                                           k1_true, k2_true);
            uv[0] += (pi as f64 * 1.7 + ci as f64).sin() * 0.05;
            uv[1] += (pi as f64 * 2.3).cos() * 0.05;
            if (ci * 40 + pi) % 17 == 5 {
                outlier_idx.push(obs.len());
                uv[0] += 55.0;
                uv[1] -= 40.0;
            }
            obs.push((ci, pi, uv));
        }
    }
    assert!(outlier_idx.len() >= 8);
    // Tebakan awal terganggu, k1/k2 mulai 0.
    // Kamera 0 jangkar gauge: tebakannya persis (seperti pemakaian
    // bundle lama), kamera lain + titik terganggu.
    let mut guess_cams: Vec<BundleCamera> = cam_pos.iter().enumerate()
        .map(|(i, p)| BundleCamera::from_look_at(
            [p[0] + 0.06 * (i as f64 - 1.5), p[1] - 0.05,
             p[2] + 0.04],
            [0.03, -0.02, 0.0]))
        .collect();
    guess_cams[0] = true_cams[0].clone();
    let mut st2 = 0x99u64;
    let guess_points: Vec<[f64; 3]> = true_points.iter().map(|p| {
        [p[0] + lcg(&mut st2) * 0.04, p[1] + lcg(&mut st2) * 0.04,
         p[2] + lcg(&mut st2) * 0.04]
    }).collect();

    let r = bundle_adjust_distorted(&guess_cams, &guess_points, &obs,
                                    focal, cx, cy, 0.0, 0.0, 0.3, 40)
        .unwrap();
    eprintln!("bundle: k1={:.4} k2={:.4} rms {:.3}->{:.3} inlier {:.3}",
              r.k1, r.k2, r.rms_before, r.rms_after,
              r.rms_inlier_after);
    assert!((r.k1 - k1_true).abs() < 0.02,
            "k1 {} vs benar {}", r.k1, k1_true);
    assert!((r.k2 - k2_true).abs() < 0.03,
            "k2 {} vs benar {}", r.k2, k2_true);
    assert!(r.rms_inlier_after < 0.5,
            "rms inlier {}", r.rms_inlier_after);
    assert!(r.rms_inlier_after < r.rms_before / 5.0);
    for &i in &outlier_idx {
        assert!(r.weights[i] < 0.1,
                "bobot outlier {} = {}", i, r.weights[i]);
    }
    let point_err = |pts: &[[f64; 3]]| -> f64 {
        (pts.iter().zip(&true_points).map(|(a, b)| {
            (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
                + (a[2] - b[2]).powi(2)
        }).sum::<f64>() / pts.len() as f64).sqrt()
    };
    let err_robust = point_err(&r.points);
    assert!(err_robust < 0.03, "error titik robust {}", err_robust);

    // Tanpa Huber (delta raksasa) outlier merusak jauh lebih besar:
    // membuktikan robust loss yang bekerja, bukan sekadar optimasi.
    let r_ls = bundle_adjust_distorted(&guess_cams, &guess_points,
                                       &obs, focal, cx, cy, 0.0, 0.0,
                                       1e9, 40).unwrap();
    let err_ls = point_err(&r_ls.points);
    eprintln!("bundle LS: k1={:.4} err titik {:.4} vs robust {:.4}",
              r_ls.k1, err_ls, err_robust);
    assert!(err_robust < err_ls / 2.0,
            "robust {} vs LS {}", err_robust, err_ls);
}

// ------------------------------------------------------------- TTF

fn read_font(path: &str) -> Option<Vec<u8>> {
    match std::fs::read(path) {
        Ok(b) => Some(b),
        Err(e) => {
            eprintln!("SKIP bagian tes: font {} tidak ada ({})", path, e);
            None
        }
    }
}

#[test]
fn ttf_gsub_gpos_font_sistem_nyata() {
    let Some(dejavu) = read_font(
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf") else {
        return;
    };
    let tags = ttf_table_tags(&dejavu).unwrap();
    assert!(tags.iter().any(|t| t == "GSUB"));
    assert!(tags.iter().any(|t| t == "GPOS"));
    let sh = ttf_shaping_info(&dejavu).unwrap();
    eprintln!("DejaVuSans: {} aturan ligature, {} pasangan GPOS fmt1, \
               {} tabel kelas GPOS fmt2, kern table {}",
              sh.ligatures.len(), sh.gpos_pairs.len(),
              sh.gpos_class_tables(), sh.has_kern_table);
    assert!(sh.has_gsub && sh.has_gpos);
    assert!(sh.ligatures.len() > 10);
    assert!(sh.gpos_class_tables() >= 1,
            "DejaVu GPOS PairPos format 2 harus terparse");

    // Glyph id A/V/fi dari layout shaped itu sendiri.
    let (_, sa) = text_ttf_mesh_shaped("t", &dejavu, "A", 1.0, 0.2)
        .unwrap();
    let (_, sv) = text_ttf_mesh_shaped("t", &dejavu, "V", 1.0, 0.2)
        .unwrap();
    let (gid_a, gid_v) = (sa.glyphs[0], sv.glyphs[0]);
    // Nilai acuan fontTools: DejaVuSans AV xAdvance = -131 (fmt2).
    let (xa, _xp) = sh.gpos_pair(gid_a, gid_v)
        .expect("GPOS AV DejaVu harus ada");
    assert_eq!(xa, -131, "GPOS kelas AV DejaVu");

    // Ligature nyata dari GSUB: "ffi" jadi satu glyph, bukan
    // tiga glyph dan bukan codepoint hardcode.
    let (mesh, stats) = text_ttf_mesh_shaped(
        "teks", &dejavu, "ffi AV", 1.0, 0.2).unwrap();
    eprintln!("shaped 'ffi AV': lig={} gpos={} glyphs={:?} lebar={:.3}",
              stats.ligatures_applied, stats.gpos_pairs_applied,
              stats.glyphs, stats.width);
    assert_eq!(stats.ligatures_applied, 1);
    assert!(stats.gpos_pairs_applied >= 1);
    assert_eq!(stats.glyphs.len(), 4, "ffi(1)+spasi+A+V");
    assert!(!mesh.faces.is_empty());

    // Kerning menyempitkan dibanding layout tanpa shaping.
    let plain = text_ttf_mesh("teks", &dejavu, "AV", 1.0, 0.2).unwrap();
    let (_, shaped_av) = text_ttf_mesh_shaped(
        "teks", &dejavu, "AV", 1.0, 0.2).unwrap();
    let plain_w = plain.bbox().1[0] - plain.bbox().0[0];
    assert!(shaped_av.width < plain_w - 0.02,
            "lebar shaped {} vs plain {}", shaped_av.width, plain_w);

    // LiberationSans: GPOS PairPos format 1, AV = -152 (fontTools).
    let Some(lib) = read_font(
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf")
    else {
        return;
    };
    let sh_lib = ttf_shaping_info(&lib).unwrap();
    assert!(sh_lib.has_gsub && sh_lib.has_gpos);
    assert!(!sh_lib.gpos_pairs.is_empty(),
            "Liberation GPOS format 1 harus terparse");
    let (_, la) = text_ttf_mesh_shaped("t", &lib, "A", 1.0, 0.2)
        .unwrap();
    let (_, lv) = text_ttf_mesh_shaped("t", &lib, "V", 1.0, 0.2)
        .unwrap();
    let (xa_lib, _) = sh_lib.gpos_pair(la.glyphs[0], lv.glyphs[0])
        .expect("GPOS AV Liberation harus ada");
    assert_eq!(xa_lib, -152, "GPOS fmt1 AV Liberation");

    // Font tanpa GSUB/GPOS: dilaporkan apa adanya, bukan error.
    let Some(cmr) = read_font("/usr/share/fonts/truetype/lyx/cmr10.ttf")
    else {
        return;
    };
    let sh_cmr = ttf_shaping_info(&cmr).unwrap();
    assert!(!sh_cmr.has_gsub && !sh_cmr.has_gpos);
    assert!(sh_cmr.ligatures.is_empty());
}

/// Bangun font sintetik minimal berisi hanya GSUB+GPOS untuk
/// menguji parser: ligature (10,11)->99, PairPos fmt1
/// (20,21) xAdvance -50, PairPos fmt2 kelas (20,21) xAdvance -70.
fn synthetic_shaping_font() -> Vec<u8> {
    fn u16s(vals: &[u16]) -> Vec<u8> {
        vals.iter().flat_map(|v| v.to_be_bytes()).collect()
    }
    // GSUB: header(10) ScriptList(2) FeatureList(8) Feature(6)
    // LookupList(4) Lookup(8) subtable ligature.
    let mut gsub = Vec::new();
    gsub.extend(u16s(&[1, 0, 10, 12, 26])); // versi, script, feat, lookup
    gsub.extend(u16s(&[0])); // ScriptList kosong
    gsub.extend(u16s(&[1])); // FeatureList count
    gsub.extend_from_slice(b"liga");
    gsub.extend(u16s(&[8])); // offset Feature dari FeatureList
    gsub.extend(u16s(&[0, 1, 0])); // Feature: params, count, lookup 0
    gsub.extend(u16s(&[1, 4])); // LookupList: count, offset lookup
    gsub.extend(u16s(&[4, 0, 1, 8])); // Lookup type4, 1 subtable
    // Subtable @38: format1, covOff=8, ligSetCount1, ligSetOff=14
    gsub.extend(u16s(&[1, 8, 1, 14]));
    gsub.extend(u16s(&[1, 1, 10])); // Coverage fmt1: [10]
    gsub.extend(u16s(&[1, 4])); // LigatureSet: count1, offset
    gsub.extend(u16s(&[99, 2, 11])); // Ligature: gid99, comp [10,11]

    // GPOS: header(10) ScriptList(2) FeatureList(8) Feature(8:
    // 2 lookup) LookupList(6: count+2 offset) Lookup0(8)
    // subtable fmt1, Lookup1(8) subtable fmt2.
    let mut gpos = Vec::new();
    gpos.extend(u16s(&[1, 0, 10, 12, 28]));
    gpos.extend(u16s(&[0]));
    gpos.extend(u16s(&[1]));
    gpos.extend_from_slice(b"kern");
    gpos.extend(u16s(&[8]));
    gpos.extend(u16s(&[0, 2, 0, 1])); // Feature kern: lookup 0,1
    // LookupList @28: count2, off0=6, off1=6+8+24=38
    gpos.extend(u16s(&[2, 6, 38]));
    gpos.extend(u16s(&[2, 0, 1, 8])); // Lookup0 type2 @34
    // PairPos fmt1 @42: format1 covOff=12 vf1=4 vf2=0 sets=1 off=18
    gpos.extend(u16s(&[1, 12, 4, 0, 1, 18]));
    gpos.extend(u16s(&[1, 1, 20])); // Coverage [20]
    gpos.extend(u16s(&[1, 21, (-50i16) as u16])); // PairSet
    gpos.extend(u16s(&[2, 0, 1, 8])); // Lookup1 type2
    // PairPos fmt2: format2 covOff=24 vf1=4 vf2=0 cd1=30 cd2=38
    // class1Count2 class2Count2, records [0,0;0,-70]
    gpos.extend(u16s(&[2, 24, 4, 0, 30, 38, 2, 2]));
    gpos.extend(u16s(&[0, 0, 0, (-70i16) as u16]));
    gpos.extend(u16s(&[1, 1, 20])); // Coverage [20]
    gpos.extend(u16s(&[1, 20, 1, 1])); // ClassDef1: gid20 -> kelas1
    gpos.extend(u16s(&[1, 21, 1, 1])); // ClassDef2: gid21 -> kelas1

    // Direktori sfnt: 2 tabel.
    let mut font = Vec::new();
    font.extend(u16s(&[1, 0, 2, 0, 0, 0])); // sfnt 1.0, numTables2
    let gsub_off = 12 + 2 * 16;
    let gpos_off = gsub_off + gsub.len();
    for (tag, off, len) in [(b"GSUB", gsub_off, gsub.len()),
                            (b"GPOS", gpos_off, gpos.len())] {
        font.extend_from_slice(tag);
        font.extend(0u32.to_be_bytes()); // checksum diabaikan parser
        font.extend((off as u32).to_be_bytes());
        font.extend((len as u32).to_be_bytes());
    }
    font.extend(gsub);
    font.extend(gpos);
    font
}

#[test]
fn ttf_parser_gsub_gpos_data_sintetik() {
    let font = synthetic_shaping_font();
    let sh = ttf_shaping_info(&font).unwrap();
    assert!(sh.has_gsub && sh.has_gpos && !sh.has_kern_table);
    assert_eq!(sh.ligatures, vec![(vec![10, 11], 99)]);
    assert_eq!(sh.match_ligature(&[10, 11, 12]), Some((2, 99)));
    assert_eq!(sh.match_ligature(&[10, 12]), None);
    // Format 1 menang atas format 2 untuk pasangan yang sama.
    assert_eq!(sh.gpos_pair(20, 21), Some((-50, 0)));
    assert_eq!(sh.gpos_class_tables(), 1);
    // Pasangan di luar coverage: tidak ada kerning.
    assert_eq!(sh.gpos_pair(30, 21), None);
}

// ---------------------------------------------------------- grease

fn stroke(points: Vec<[f64; 2]>, frame: f64) -> Stroke {
    Stroke { points, width: 8.0, color: [1.0, 1.0, 1.0],
             frame: Some(frame), ..Default::default() }
}

#[test]
fn grease_tween_resample_jumlah_titik_beda() {
    let a = stroke(vec![[0.1, 0.5], [0.9, 0.5]], 1.0);
    let b = stroke(vec![[0.1, 0.2], [0.5, 0.8], [0.9, 0.2]], 3.0);
    // Resample mempertahankan ujung dan jarak busur sama.
    let r = grease_resample(&b.points, 5);
    assert_eq!(r.len(), 5);
    assert!((r[0][1] - 0.2).abs() < 1e-9);
    assert!((r[4][1] - 0.2).abs() < 1e-9);
    assert!((r[2][0] - 0.5).abs() < 1e-9 && (r[2][1] - 0.8).abs() < 1e-9);

    let mid = grease_tween_frame(&[a.clone(), b.clone()], 2.0);
    assert_eq!(mid.len(), 1);
    assert_eq!(mid[0].points.len(), 3, "resample ke max titik");
    // Ujung = lerp persis, tengah = lerp titik busur tengah.
    assert!((mid[0].points[0][1] - 0.35).abs() < 1e-9);
    assert!((mid[0].points[1][0] - 0.5).abs() < 1e-9);
    assert!((mid[0].points[1][1] - 0.65).abs() < 1e-9);
    // Di keyframe persis: stroke asli apa adanya.
    let at1 = grease_tween_frame(&[a, b], 1.0);
    assert_eq!(at1[0].points.len(), 2);
}

#[test]
fn grease_onion_skin_warna_transparan() {
    let strokes = vec![
        stroke(vec![[0.1, 0.5], [0.9, 0.5]], 1.0),
        stroke(vec![[0.1, 0.2], [0.5, 0.8], [0.9, 0.2]], 3.0),
    ];
    let mut ci = CompImage::solid(200, 200, [0.05, 0.05, 0.08], 1.0);
    draw_grease_onion(&mut ci, &strokes, 2.0, 1, 1, 0.45);
    let px = |x: usize, y: usize| ci.img.pixels[y * 200 + x];
    // Ghost sebelum (frame1, y=0.5) merah transparan.
    let before = px(100, 100);
    assert!(before[0] > before[1] + 0.1,
            "onion sebelum harus kemerahan: {:?}", before);
    assert!(before[0] < 0.9, "onion harus transparan: {:?}", before);
    // Ghost sesudah (frame3, titik tengah 0.5,0.8) hijau.
    let after = px(100, 160);
    assert!(after[1] > after[0] + 0.1,
            "onion sesudah harus kehijauan: {:?}", after);
    // Frame aktif tween (tengah 0.5,0.65) putih opak di atas.
    let current = px(100, 130);
    assert!(current[0] > 0.9 && current[1] > 0.9,
            "frame aktif opak: {:?}", current);
}

// --------------------------------------------------------- boolean

#[test]
fn orient3d_eksak_tanda_dan_batas_overflow() {
    let (a, b, c) = ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0],
                     [0.0, 1.0, 0.0]);
    assert_eq!(orient3d_exact_sign(a, b, c, [0.5, 0.5, 1e-9]),
               Some(1), "1e-9 di atas bidang terdeteksi eksak");
    assert_eq!(orient3d_exact_sign(a, b, c, [0.5, 0.5, -1e-9]),
               Some(-1));
    assert_eq!(orient3d_exact_sign(a, b, c, [0.5, 0.5, 0.0]),
               Some(0), "koplanar persis");
    // Batas terbukti: eksponen koordinat terpaut ekstrem ->
    // overflow i128 -> None (fallback terdeteksi), bukan tanda
    // tebakan yang salah.
    assert_eq!(orient3d_exact_sign(
        [0.0, 0.0, 0.0], [1e300, 1e-300, 0.0], [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0]), None);
    // Fraksi dyadic eksak.
    let f = Frac128::diff_f64(1.0 + 1e-9, 1.0).unwrap();
    assert_eq!(f.sign(), 1);
    assert!(f.num > 0 && f.exp < 0);
}

#[test]
fn boolean_eksak_fitur_1e9_bertahan_atau_terdeteksi() {
    // A kubus 2^3; B kubus sama digeser -1e-9 di x. A-B = dinding
    // setebal 1e-9 (2,9e-10 x diagonal), di bawah epsilon BSP
    // biasa (~3,5e-8) sehingga boolean biasa men-snap-nya hilang.
    let a = box_mesh("a", 2.0, 2.0, 2.0);
    let mut b = box_mesh("b", 2.0, 2.0, 2.0);
    b.translate([-1e-9, 0.0, 0.0]);

    let biasa = boolean(&a, &b, BoolOp::Difference, "biasa");
    eprintln!("boolean biasa: volume {:.3e} faces {}",
              biasa.volume(), biasa.faces.len());

    let (m, report) = boolean_exact(&a, &b, BoolOp::Difference,
                                    "dinding");
    eprintln!("boolean eksak: volume {:.3e} fallback {} audit \
               open {} bad {} bersih {}",
              report.volume, report.exact_fallbacks,
              report.open_edges, report.bad_edges,
              report.audit_clean);
    // Syarat tugas: fitur bertahan, ATAU kegagalan terdeteksi
    // audit/laporan — tidak boleh rusak diam-diam.
    let bertahan = report.audit_clean
        && (report.volume - 4e-9).abs() < 4e-10
        && report.exact_fallbacks == 0;
    let terdeteksi = !report.audit_clean
        || report.exact_fallbacks > 0;
    assert!(bertahan || terdeteksi,
            "fitur hilang tanpa terdeteksi: {:?}", report);
    // Dan pada kasus kecil ini jalur eksak memang harus bertahan.
    assert!(bertahan,
            "dinding 1e-9 harus bertahan: vol {:.3e} report {:?}",
            m.volume(), report);
    assert!(audit(&m).is_closed_manifold());
    let (lo, hi) = m.bbox();
    assert!((hi[0] - lo[0] - 1e-9).abs() < 1e-10,
            "tebal dinding {}", hi[0] - lo[0]);
}

// ------------------------------------------------------------- USD

#[test]
fn usda_references_dan_variant_set_roundtrip() {
    // Layer yang direferensikan + layer utama berkomposisi.
    let mut kursi_scene = Scene::default();
    kursi_scene.objects.push(Object::new(
        "Kursi", box_mesh("Kursi", 0.5, 0.5, 1.0)));
    let kursi_usda = to_usda(&kursi_scene);
    assert!(kursi_usda.contains("def Mesh \"Kursi\""));

    let mut scene = Scene::default();
    scene.objects.push(Object::new(
        "Meja", box_mesh("Meja", 2.0, 1.0, 0.1)));
    let mut r = UsdReference::new("KursiKiri", "./kursi.usda");
    r.prim_path = Some("/World/Kursi".to_string());
    r.translate = [-1.5, 0.0, 0.5];
    r.rotate_deg = [0.0, 0.0, 90.0];
    let text = to_usda_with_references(&scene, &[r.clone()]);
    assert!(text.contains(
        "prepend references = @./kursi.usda@</World/Kursi>"),
        "sintaks references USD:\n{}", text);
    let parsed = parse_usda_references(&text);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].prim_name, "KursiKiri");
    assert_eq!(parsed[0].asset_path, "./kursi.usda");
    assert_eq!(parsed[0].prim_path.as_deref(), Some("/World/Kursi"));
    assert!((parsed[0].translate[0] + 1.5).abs() < 1e-9);
    assert!((parsed[0].rotate_deg[2] - 90.0).abs() < 1e-9);

    // Variant set: dua ukuran kubus, pilihan "besar".
    let mut kecil = Scene::default();
    kecil.objects.push(Object::new(
        "Kubus", box_mesh("Kubus", 1.0, 1.0, 1.0)));
    let mut besar = Scene::default();
    besar.objects.push(Object::new(
        "Kubus", box_mesh("Kubus", 2.0, 2.0, 2.0)));
    let vtext = to_usda_variant_set(
        "Hero", "ukuran",
        &[("kecil".to_string(), kecil), ("besar".to_string(), besar)],
        "besar");
    assert!(vtext.contains("prepend variantSets = [\"ukuran\"]"));
    assert!(vtext.contains("string ukuran = \"besar\""));
    let (set, selection, names) = parse_usda_variant_set(&vtext)
        .expect("variant set terparse");
    assert_eq!(set, "ukuran");
    assert_eq!(selection, "besar");
    assert_eq!(names, vec!["kecil".to_string(), "besar".to_string()]);
    let objs_kecil = from_usda_variant(&vtext, "kecil").unwrap();
    let objs_besar = from_usda_variant(&vtext, "besar").unwrap();
    assert!((objs_kecil[0].mesh.volume() - 1.0).abs() < 1e-6);
    assert!((objs_besar[0].mesh.volume() - 8.0).abs() < 1e-6);
    assert!(from_usda_variant(&vtext, "tidakada").is_err());
}
