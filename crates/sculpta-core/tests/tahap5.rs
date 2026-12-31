//! Tes tahap 5: sculpt brush, remesh voxel, rigid body, cloth,
//! soft body, particle, fluid SPH + bake ke animasi.
use sculpta_core::anim::evaluate;
use sculpta_core::mesh::audit;
use sculpta_core::run_script;

fn centroid_at(src: &str, name: &str, frame: f64) -> [f64; 3] {
    let r = run_script(src).unwrap();
    let ev = evaluate(&r.scene, frame);
    ev.get(name).unwrap().mesh.centroid()
}

#[test]
fn sculpt_draw_menambah_volume_dan_tetap_manifold() {
    let r = run_script(
        "sphere bola 1 32 20\nsubdivide bola 1\n\
         sculpt bola draw at 0 0 1 radius 0.7 strength 0.35\n").unwrap();
    let o = r.scene.get("bola").unwrap();
    let a = audit(&o.mesh);
    assert!(a.is_closed_manifold(), "{}", a.summary());
    assert!(a.volume > 4.25, "volume harus naik dari ~4.14: {}", a.volume);
    assert!(a.bbox_max[2] > 1.3, "tonjolan ke atas: {}", a.bbox_max[2]);
}

#[test]
fn sculpt_semua_brush_jalan() {
    let r = run_script(
        "sphere bola 1 24 16\nsubdivide bola 1\n\
         sculpt bola clay at 0 0 1 radius 0.7 strength 0.2\n\
         sculpt bola smooth at 0 0 1.1 radius 0.8 strength 0.6 repeat 2\n\
         sculpt bola flatten at 1 0 0 radius 0.6 strength 0.8\n\
         sculpt bola inflate at 0 1 0 radius 0.6 strength 0.1\n\
         sculpt bola pinch at 0 -1 0 radius 0.6 strength 0.4\n\
         sculpt bola grab at -1 0 0 radius 0.6 strength 0.3 dir -1 0 0.3\n")
        .unwrap();
    let a = audit(&r.scene.get("bola").unwrap().mesh);
    assert!(a.is_closed_manifold(), "{}", a.summary());
    assert!(a.volume > 3.8 && a.volume < 5.2, "volume wajar: {}", a.volume);
}

#[test]
fn sculpt_tanpa_vertex_ditolak() {
    let e = run_script(
        "sphere bola 1 16 12\nsculpt bola draw at 9 9 9 radius 0.5 strength 0.2\n")
        .err().unwrap();
    assert!(e.contains("tidak ada vertex"), "{}", e);
}

#[test]
fn remesh_voxel_manifold_volume_dekat() {
    let r = run_script(
        "box kubus 2 2 2\nremesh kubus voxel 0.25\n\
         sphere bulat 1 24 16 at 4 0 0\nremesh bulat voxel 0.2\n").unwrap();
    let k = audit(&r.scene.get("kubus").unwrap().mesh);
    assert!(k.is_closed_manifold(), "{}", k.summary());
    assert!((k.volume - 8.0).abs() < 0.8, "volume kubus ~8: {}", k.volume);
    let b = audit(&r.scene.get("bulat").unwrap().mesh);
    assert!(b.is_closed_manifold(), "{}", b.summary());
    assert!((b.volume - 4.19).abs() < 0.7, "volume bola ~4.19: {}", b.volume);
}

#[test]
fn rigidbody_jatuh_memantul_dan_berhenti_di_lantai() {
    let src = "anim range 1 90 fps 24\n\
               sphere bola 0.6 20 14 at 0 0 3\n\
               rigidbody bola frames 1 90 floor 0 bounce 0.55\n";
    let awal = centroid_at(src, "bola", 1.0);
    let tengah = centroid_at(src, "bola", 30.0);
    let akhir = centroid_at(src, "bola", 90.0);
    assert!((awal[2] - 3.0).abs() < 0.05);
    assert!(tengah[2] < awal[2], "harus jatuh: {} -> {}", awal[2], tengah[2]);
    // Berhenti tepat di lantai: centroid = radius.
    assert!((akhir[2] - 0.6).abs() < 0.05,
            "berhenti di lantai z=0.6: {}", akhir[2]);
}

#[test]
fn rigidbody_kotak_dan_tabrakan_antar_bola() {
    let src = "anim range 1 90 fps 24\n\
               box kotak 1 1 1 at -2 0 0.5\n\
               sphere bola 0.5 20 14 at 2 0 0.5\n\
               rigidbody kotak bola frames 1 90 floor 0 bounce 0.5 \
               vel kotak 2 0 0 vel bola -2 0 0\n";
    let k = centroid_at(src, "kotak", 90.0);
    let b = centroid_at(src, "bola", 90.0);
    // Bertabrakan lalu berpisah lagi (tidak saling menembus).
    assert!(k[0] < b[0], "kotak {} harus tetap kiri bola {}", k[0], b[0]);
    assert!((k[2] - 0.5).abs() < 0.05 && (b[2] - 0.5).abs() < 0.05);
}

#[test]
fn cloth_menggantung_dari_pin_dan_tertiup_angin() {
    let src = "anim range 1 60 fps 24\n\
               cloth kain 3 2.4 14 10 at 0 0 3.4 pin top wind 0 3.5 0 \
               frames 1 60\n";
    let r = run_script(src).unwrap();
    let ev = evaluate(&r.scene, 60.0);
    let v = &ev.get("kain").unwrap().mesh.vertices;
    // Baris pin (15 vertex pertama) tidak bergerak.
    for p in &v[..15] {
        assert!((p[2] - 3.4).abs() < 1e-9, "pin bergerak: {:?}", p);
    }
    // Ujung bawah tertiup ke +y dan tetap menggantung di bawah pin.
    let bawah = &v[v.len() - 15..];
    let avg_y: f64 = bawah.iter().map(|p| p[1]).sum::<f64>() / 15.0;
    let avg_z: f64 = bawah.iter().map(|p| p[2]).sum::<f64>() / 15.0;
    assert!(avg_y > 0.15, "kain tertiup angin +y: {}", avg_y);
    assert!(avg_z < 1.6 && avg_z > 0.5,
            "kain menggantung (z bawah ~1.0): {}", avg_z);
}

#[test]
fn cloth_jatuh_ke_lantai_tanpa_pin() {
    let src = "anim range 1 60 fps 24\n\
               cloth kain 2 2 8 8 at 0 0 3 pin none horizontal \
               floor 0 frames 1 60\n";
    let r = run_script(src).unwrap();
    let ev = evaluate(&r.scene, 60.0);
    let v = &ev.get("kain").unwrap().mesh.vertices;
    assert!(v.iter().all(|p| p[2] >= -1e-9), "tembus lantai");
    assert!(v.iter().all(|p| p[2] < 0.3),
            "kain harus sudah mendarat di lantai");
}

#[test]
fn softbody_jatuh_mendarat_dan_tidak_runtuh() {
    let src = "anim range 1 90 fps 24\n\
               sphere lembut 0.7 20 14 at 0 0 2.2\n\
               softbody lembut frames 1 90 floor 0\n";
    let r = run_script(src).unwrap();
    let ev = evaluate(&r.scene, 90.0);
    let m = &ev.get("lembut").unwrap().mesh;
    let (lo, hi) = m.bbox();
    assert!(lo[2] >= -1e-9, "tembus lantai: {}", lo[2]);
    assert!(lo[2] < 0.05, "harus menyentuh lantai: {}", lo[2]);
    // Tidak runtuh jadi pipih total: tinggi akhir > 40% diameter awal.
    assert!(hi[2] - lo[2] > 0.55,
            "soft body runtuh: tinggi {}", hi[2] - lo[2]);
    assert!(audit(m).bad_edges == 0);
}

#[test]
fn particles_jatuh_karena_gravitasi_dan_mati_sesuai_umur() {
    let src = "anim range 1 72 fps 24\n\
               particles percik count 60 at 0 0 1 vel 0 0 4 spread 0.5 \
               life 1.5 floor 0 frames 1 72\n";
    let naik = centroid_at(src, "percik", 10.0);
    let turun = centroid_at(src, "percik", 40.0);
    assert!(naik[2] > 1.5, "partikel meluncur naik dulu: {}", naik[2]);
    assert!(turun[2] < naik[2], "lalu jatuh: {} -> {}", naik[2], turun[2]);
    // Setelah umur habis (frame 72 = 3 detik > life 1.5) semua runtuh.
    let r = run_script(src).unwrap();
    let ev = evaluate(&r.scene, 72.0);
    let m = &ev.get("percik").unwrap().mesh;
    assert!(audit(m).volume.abs() < 1e-9,
            "partikel mati harus tak terlihat (volume 0): {}",
            audit(m).volume);
}

#[test]
fn fluid_menyebar_dan_menetap_di_dalam_batas() {
    let src = "anim range 1 60 fps 24\n\
               fluid air count 250 at 0 0 1.6 size 1.4 1.4 1.4 \
               bounds 1.6 1.6 floor 0 frames 1 60\n";
    let r = run_script(src).unwrap();
    let ev = evaluate(&r.scene, 60.0);
    let m = &ev.get("air").unwrap().mesh;
    let (lo, hi) = m.bbox();
    // Menetap di lantai, tidak tembus dinding, menyebar lebih lebar
    // dari blok awal (1.4) karena dam-break.
    assert!(lo[2] >= -0.05, "tembus lantai: {}", lo[2]);
    assert!(hi[2] < 1.2, "air harus sudah turun menetap: {}", hi[2]);
    assert!(hi[0] - lo[0] > 1.8,
            "air menyebar: lebar {}", hi[0] - lo[0]);
    assert!(lo[0] > -1.75 && hi[0] < 1.75,
            "air tembus dinding: [{}, {}]", lo[0], hi[0]);
    assert!(audit(m).is_closed_manifold());
}

#[test]
fn bake_simulasi_bisa_dievaluasi_di_frame_tengah() {
    // Interpolasi antar frame hasil bake (crossfade shape key).
    let src = "anim range 1 60 fps 24\n\
               cloth kain 2 2 8 8 at 0 0 3 pin top wind 0 4 0 frames 1 60\n";
    let a = centroid_at(src, "kain", 30.0);
    let b = centroid_at(src, "kain", 30.5);
    let c = centroid_at(src, "kain", 31.0);
    assert!((b[1] - (a[1] + c[1]) / 2.0).abs() < 0.05,
            "frame tengah harus interpolasi: {} {} {}", a[1], b[1], c[1]);
}
