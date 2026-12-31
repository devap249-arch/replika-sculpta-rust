//! Tes tahap 4: animasi + kamera bergerak.
use sculpta_core::anim::{self, Ease, Track};
use sculpta_core::{audit, run_script};

fn approx(a: f64, b: f64, eps: f64) -> bool { (a - b).abs() < eps }

#[test]
fn keyframe_interpolasi_titik_dan_tengah() {
    let mut t = Track::new("kotak", "loc");
    t.set_key(1.0, vec![0.0, 0.0, 0.0], Ease::Linear);
    t.set_key(11.0, vec![10.0, -4.0, 2.0], Ease::Linear);
    assert_eq!(t.sample(1.0).unwrap(), vec![0.0, 0.0, 0.0]);
    assert_eq!(t.sample(11.0).unwrap(), vec![10.0, -4.0, 2.0]);
    let mid = t.sample(6.0).unwrap();
    assert!(approx(mid[0], 5.0, 1e-9) && approx(mid[1], -2.0, 1e-9)
        && approx(mid[2], 1.0, 1e-9));
    // Di luar rentang ditahan.
    assert_eq!(t.sample(-5.0).unwrap()[0], 0.0);
    assert_eq!(t.sample(99.0).unwrap()[0], 10.0);
    // Ganti keyframe frame sama tidak menduplikat.
    t.set_key(11.0, vec![20.0, 0.0, 0.0], Ease::Linear);
    assert_eq!(t.keys.len(), 2);
    assert_eq!(t.sample(11.0).unwrap()[0], 20.0);
}

#[test]
fn easing_monoton_dan_ujung_pas() {
    for ease in [Ease::Linear, Ease::EaseIn, Ease::EaseOut,
                 Ease::EaseInOut, Ease::Bezier(0.42, 0.0, 0.58, 1.0)] {
        assert!(approx(ease.apply(0.0), 0.0, 1e-9), "{:?}", ease);
        assert!(approx(ease.apply(1.0), 1.0, 1e-9), "{:?}", ease);
        let mut prev = 0.0;
        for i in 1..=20 {
            let v = ease.apply(i as f64 / 20.0);
            assert!(v >= prev - 1e-12, "{:?} tidak monoton", ease);
            prev = v;
        }
    }
    // Ease-in lambat di awal, ease-out cepat di awal.
    assert!(Ease::EaseIn.apply(0.5) < 0.5);
    assert!(Ease::EaseOut.apply(0.5) > 0.5);
    assert!(approx(Ease::EaseInOut.apply(0.5), 0.5, 1e-9));
    // Constant menahan.
    assert_eq!(Ease::Constant.apply(0.99), 0.0);
}

#[test]
fn loop_dan_pingpong() {
    let r = run_script("box a 1 1 1\nanim range 1 11 fps 24 loop\n\
        keyframe a 1 loc 0 0 0\nkeyframe a 11 loc 10 0 0\n").unwrap();
    // Frame 16 = wrap ke 6 -> loc x 5.
    let v = r.scene.anim.sample3("a", "loc", 16.0).unwrap();
    assert!(approx(v[0], 5.0, 1e-9), "loop: {}", v[0]);
    let r = run_script("box a 1 1 1\nanim range 1 11 pingpong\n\
        keyframe a 1 loc 0 0 0\nkeyframe a 11 loc 10 0 0\n").unwrap();
    // Frame 16 pingpong = 6 (mundur), frame 21 = 1.
    assert!(approx(r.scene.anim.sample3("a", "loc", 16.0).unwrap()[0],
                   5.0, 1e-9));
    assert!(approx(r.scene.anim.sample3("a", "loc", 21.0).unwrap()[0],
                   0.0, 1e-9));
}

#[test]
fn kamera_orbit_jarak_tetap_dan_mengelilingi() {
    let r = run_script(
        "box a 1 1 1\ncamera 8 0 3 look 0 0 0 fov 45\n\
         cameraorbit 1 61 center 0 0 0 radius 8 height 3 from 0 to 360\n")
        .unwrap();
    for f in [1.0, 16.0, 31.0, 46.0, 61.0] {
        let ev = anim::evaluate(&r.scene, f);
        let p = ev.camera.position;
        let d = (p[0] * p[0] + p[1] * p[1]).sqrt();
        assert!(approx(d, 8.0, 1e-6), "frame {} radius {}", f, d);
        assert!(approx(p[2], 3.0, 1e-9));
        assert_eq!(ev.camera.target, [0.0, 0.0, 0.0]);
    }
    // Seperempat putaran: dari +X ke +Y.
    let ev = anim::evaluate(&r.scene, 16.0);
    assert!(approx(ev.camera.position[0], 0.0, 1e-6));
    assert!(approx(ev.camera.position[1], 8.0, 1e-6));
    // Satu putaran penuh kembali ke awal (loop mulus).
    let a = anim::evaluate(&r.scene, 1.0).camera.position;
    let b = anim::evaluate(&r.scene, 61.0).camera.position;
    for k in 0..3 { assert!(approx(a[k], b[k], 1e-9)); }
}

#[test]
fn kamera_dolly_pan_zoom() {
    let r = run_script(
        "box a 1 1 1\ncamera 0 -10 2 look 0 0 1 fov 50\n\
         cameradolly 1 11 4\ncamerazoom 1 11 50 30\n").unwrap();
    let awal = anim::evaluate(&r.scene, 1.0);
    let akhir = anim::evaluate(&r.scene, 11.0);
    assert!(approx(awal.camera.position[1], -10.0, 1e-9));
    // Dolly 4 satuan mendekati target (hampir lurus sumbu Y).
    assert!(akhir.camera.position[1] > -6.2
        && akhir.camera.position[1] < -5.8,
        "dolly y={}", akhir.camera.position[1]);
    assert!(approx(awal.camera.fov_deg, 50.0, 1e-9));
    assert!(approx(akhir.camera.fov_deg, 30.0, 1e-9));
    let tengah = anim::evaluate(&r.scene, 6.0);
    assert!(approx(tengah.camera.fov_deg, 40.0, 1e-9));

    let r = run_script(
        "box a 1 1 1\ncamera 0 -10 2 look 0 0 1\n\
         camerapan 1 11 2 0 1 ease ease-in-out\n").unwrap();
    let akhir = anim::evaluate(&r.scene, 11.0);
    assert!(approx(akhir.camera.position[0], 2.0, 1e-9));
    assert!(approx(akhir.camera.target[0], 2.0, 1e-9));
    assert!(approx(akhir.camera.target[2], 2.0, 1e-9));
    // Ease-in-out: tengah tepat setengah.
    let tengah = anim::evaluate(&r.scene, 6.0);
    assert!(approx(tengah.camera.position[0], 1.0, 1e-9));
}

#[test]
fn parenting_transform_induk_ikut() {
    // Induk bergerak +10 X; anak tanpa keyframe harus ikut.
    let r = run_script(
        "box induk 2 2 2 at 0 0 1\nbox anak 1 1 1 at 3 0 1\n\
         parent anak induk\n\
         keyframe induk 1 loc 0 0 0\nkeyframe induk 11 loc 10 0 0\n")
        .unwrap();
    let ev = anim::evaluate(&r.scene, 11.0);
    let c = ev.get("anak").unwrap().mesh.centroid();
    assert!(approx(c[0], 13.0, 1e-9), "anak x={}", c[0]);
    // Induk berputar 90 derajat Z: anak di +X pindah ke +Y relatif induk.
    let r = run_script(
        "box induk 2 2 2 at 0 0 1\nbox anak 1 1 1 at 3 0 1\n\
         parent anak induk\n\
         keyframe induk 1 rot 0 0 0\nkeyframe induk 11 rot 0 0 90\n")
        .unwrap();
    let ev = anim::evaluate(&r.scene, 11.0);
    let c = ev.get("anak").unwrap().mesh.centroid();
    assert!(approx(c[0], 0.0, 1e-6) && approx(c[1], 3.0, 1e-6),
        "anak centroid {:?}", c);
    // Siklus parent ditolak.
    assert!(run_script("box a 1 1 1\nbox b 1 1 1\nparent a b\nparent b a\n")
        .is_err());
}

#[test]
fn skinning_menggerakkan_vertex() {
    // Balok tegak; tulang di dasar, bobot penuh bagian atas.
    // Rotasi tulang 90 derajat X: bagian atas rebah ke -Y/+Y.
    let r = run_script(
        "box balok 1 1 4 at 0 0 2\n\
         bone pangkal 0 0 0 0 0 2\n\
         weight balok pangkal top 1\n\
         keyframe bone pangkal 1 rot 0 0 0\n\
         keyframe bone pangkal 11 rot 90 0 0\n").unwrap();
    let ev = anim::evaluate(&r.scene, 11.0);
    let m = &ev.get("balok").unwrap().mesh;
    let max_z = m.vertices.iter().map(|v| v[2])
        .fold(f64::MIN, f64::max);
    // Vertex atas (z=4) berputar mengelilingi head z=0 -> z~0, y=-4..-2.
    assert!(max_z < 2.01, "max_z setelah pose {}", max_z);
    let min_y = m.vertices.iter().map(|v| v[1])
        .fold(f64::MAX, f64::min);
    assert!(min_y < -3.9, "min_y {}", min_y);
    // Frame 1 = rest pose persis.
    let ev1 = anim::evaluate(&r.scene, 1.0);
    let c1 = ev1.get("balok").unwrap().mesh.centroid();
    assert!(approx(c1[2], 2.0, 1e-9));
    // Manifold tetap tertutup setelah skinning.
    assert!(audit(m).is_closed_manifold());
}

#[test]
fn rigging_hierarki_tulang() {
    // Tulang anak ikut rotasi induk.
    let r = run_script(
        "box lengan 0.6 0.6 4 at 0 0 2\n\
         bone bahu 0 0 0 0 0 2\n\
         bone siku 0 0 2 0 0 4 parent bahu\n\
         weight lengan siku top 1\n\
         keyframe bone bahu 1 rot 0 0 0\n\
         keyframe bone bahu 11 rot 90 0 0\n").unwrap();
    let ev = anim::evaluate(&r.scene, 11.0);
    let m = &ev.get("lengan").unwrap().mesh;
    let max_z = m.vertices.iter().map(|v| v[2])
        .fold(f64::MIN, f64::max);
    assert!(max_z < 2.01, "anak tulang ikut induk, max_z {}", max_z);
}

#[test]
fn shape_key_blend() {
    // Basis kubus 2; key "gepeng" skala Z 0.25. Nilai 1 -> tinggi 0.5,
    // nilai 0.5 -> tinggi 1.25, nilai 0 -> basis utuh.
    let r = run_script(
        "box kotak 2 2 2 at 0 0 1\n\
         shapekey kotak gepeng\n\
         scale kotak 1 1 0.25\n\
         shapekey kotak gepeng\n\
         keyframe kotak 1 shapekey gepeng 0\n\
         keyframe kotak 11 shapekey gepeng 1\n").unwrap();
    let tinggi = |f: f64| {
        let ev = anim::evaluate(&r.scene, f);
        let (lo, hi) = ev.get("kotak").unwrap().mesh.bbox();
        hi[2] - lo[2]
    };
    assert!(approx(tinggi(1.0), 2.0, 1e-9), "basis {}", tinggi(1.0));
    assert!(approx(tinggi(11.0), 0.5, 1e-9), "penuh {}", tinggi(11.0));
    assert!(approx(tinggi(6.0), 1.25, 1e-9), "tengah {}", tinggi(6.0));
    // Nilai statis tanpa keyframe.
    let r = run_script(
        "box kotak 2 2 2 at 0 0 1\nshapekey kotak gepeng\n\
         scale kotak 1 1 0.25\nshapekey kotak gepeng\n\
         shapekeyvalue kotak gepeng 1\n").unwrap();
    let ev = anim::evaluate(&r.scene, 1.0);
    let (lo, hi) = ev.get("kotak").unwrap().mesh.bbox();
    assert!(approx(hi[2] - lo[2], 0.5, 1e-9));
}

#[test]
fn fcurve_dump_delete_ease() {
    let r = run_script(
        "box a 1 1 1\nkeyframe a 1 loc 0 0 0 ease ease-in\n\
         keyframe a 11 loc 10 0 0\nfcurve a\n").unwrap();
    let log = r.log.join("\n");
    assert!(log.contains("fcurve a loc (2 keyframe)"), "{}", log);
    assert!(log.contains("ease=ease-in"), "{}", log);
    let r = run_script(
        "box a 1 1 1\nkeyframe a 1 loc 0 0 0\nkeyframe a 11 loc 10 0 0\n\
         fcurve a ease 1 ease-out\nfcurve a delete 11 loc\nfcurve a\n")
        .unwrap();
    let log = r.log.join("\n");
    assert!(log.contains("fcurve a loc (1 keyframe)"), "{}", log);
    assert!(log.contains("ease=ease-out"), "{}", log);
}

#[test]
fn renderanim_frame_sequence_dan_gif() {
    let dir = std::env::temp_dir().join("sculpta-tahap4-test");
    let _ = std::fs::create_dir_all(&dir);
    let prefix = dir.join("frame").to_string_lossy().to_string();
    let gif = dir.join("anim.gif").to_string_lossy().to_string();
    let script = format!(
        "box kotak 2 2 2 at 0 0 1\ncolor kotak 0.9 0.3 0.2\n\
         plane lantai 12 12\n\
         camera 0 -9 4 look 0 0 1 fov 45\n\
         light sun -0.4 0.3 -1 energy 3\n\
         keyframe kotak 1 loc -2 0 0 rot 0 0 0\n\
         keyframe kotak 8 loc 2 0 0 rot 0 0 90\n\
         renderanim {} 1 8 320 240 aa 1 gif {} fps 12\n",
        prefix, gif);
    let r = run_script(&script).unwrap();
    assert!(r.log.join("\n").contains("renderanim 8 frame"));
    let mut pngs = Vec::new();
    for f in 1..=8 {
        let p = format!("{}-{:04}.png", prefix, f);
        let bytes = std::fs::read(&p).unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
        pngs.push(bytes);
    }
    // Frame berbeda satu sama lain (objek bergerak).
    assert_ne!(pngs[0], pngs[7]);
    assert_ne!(pngs[0], pngs[3]);
    let gif_bytes = std::fs::read(&gif).unwrap();
    assert_eq!(&gif_bytes[0..6], b"GIF89a");
    assert_eq!(*gif_bytes.last().unwrap(), 0x3B);
    // 8 image descriptor (0x2C) — hitung kasar lewat blok GCE.
    let gce = gif_bytes.windows(3)
        .filter(|w| *w == [0x21, 0xF9, 4]).count();
    assert_eq!(gce, 8);
    assert!(gif_bytes.windows(11)
        .any(|w| w == b"NETSCAPE2.0"));
}

#[test]
fn glb_memuat_animasi() {
    let r = run_script(
        "box kotak 2 2 2 at 1 0 1\nanim range 1 25 fps 24\n\
         keyframe kotak 1 loc 0 0 0 rot 0 0 0 scale 1 1 1 ease ease-in-out\n\
         keyframe kotak 25 loc 3 0 1 rot 0 0 90 scale 1.5 1.5 1.5\n")
        .unwrap();
    let glb = sculpta_core::export::to_glb(&r.scene);
    assert_eq!(&glb[0..4], b"glTF");
    let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap())
        as usize;
    let json = String::from_utf8_lossy(&glb[20..20 + json_len]).to_string();
    assert!(json.contains("\"animations\""), "{}", json);
    assert!(json.contains("\"path\":\"translation\""));
    assert!(json.contains("\"path\":\"rotation\""));
    assert!(json.contains("\"path\":\"scale\""));
    // Tanpa animasi, tidak ada blok animations (kompatibel tahap lama).
    let r2 = run_script("box a 1 1 1\n").unwrap();
    let glb2 = sculpta_core::export::to_glb(&r2.scene);
    let jl2 = u32::from_le_bytes(glb2[12..16].try_into().unwrap()) as usize;
    let json2 = String::from_utf8_lossy(&glb2[20..20 + jl2]).to_string();
    assert!(!json2.contains("\"animations\""));
}

#[test]
fn evaluasi_tidak_mengubah_scene_asal() {
    let r = run_script(
        "box a 2 2 2 at 0 0 1\nkeyframe a 1 loc 0 0 0\n\
         keyframe a 11 loc 5 0 0\n").unwrap();
    let sebelum = r.scene.get("a").unwrap().mesh.centroid();
    let _ = anim::evaluate(&r.scene, 11.0);
    let sesudah = r.scene.get("a").unwrap().mesh.centroid();
    assert_eq!(sebelum, sesudah);
    assert!(approx(sebelum[0], 0.0, 1e-9));
}
