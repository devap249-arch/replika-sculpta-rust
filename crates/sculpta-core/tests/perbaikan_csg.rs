//! Tes ketahanan boolean CSG pada kasus koplanar degenerat:
//! muka yang persis rata/bersentuhan antar-operan tidak boleh
//! menghasilkan mesh rusak (edge terbuka/rusak) atau volume salah.
use sculpta_core::csg::{boolean, BoolOp};
use sculpta_core::{audit, prim, Mesh};
use std::f64::consts::PI;

/// Kotak `w x d x h` berpusat di `at`.
fn kotak(w: f64, d: f64, h: f64, at: [f64; 3]) -> Mesh {
    let mut m = prim::box_mesh("kotak", w, d, h);
    m.translate(at);
    m
}

/// Silinder sumbu Z berpusat di `at`.
fn silinder(r: f64, h: f64, seg: usize, at: [f64; 3]) -> Mesh {
    let mut m = prim::cylinder("silinder", r, h, seg);
    m.translate(at);
    m
}

/// Luas poligon beraturan alas silinder (volume analitik mesh-nya,
/// bukan lingkaran ideal).
fn luas_alas_silinder(r: f64, seg: usize) -> f64 {
    0.5 * seg as f64 * r * r * (2.0 * PI / seg as f64).sin()
}

/// Hasil harus manifold tertutup dengan volume sesuai hitungan analitik.
fn cek_tertutup(mesh: &Mesh, volume: f64, tol: f64, label: &str) {
    let a = audit(mesh);
    assert_eq!(a.open_edges, 0, "{label}: edge terbuka: {}", a.summary());
    assert_eq!(a.bad_edges, 0, "{label}: edge rusak: {}", a.summary());
    assert!(a.is_closed_manifold(), "{label}: {}", a.summary());
    assert!(
        (a.volume - volume).abs() <= tol,
        "{label}: volume {} vs analitik {} (tol {})",
        a.volume, volume, tol
    );
}

/// Hasil kosong harus benar-benar kosong, bukan mesh rusak diam-diam.
fn cek_kosong(mesh: &Mesh, label: &str) {
    assert!(mesh.faces.is_empty(), "{label}: face={} harus 0", mesh.faces.len());
    assert!(mesh.volume().abs() < 1e-12, "{label}: volume {}", mesh.volume());
}

#[test]
fn union_kubus_berbagi_satu_muka_penuh() {
    // Dua kubus 2x2x2 bersentuhan persis di bidang x=1 (muka penuh).
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let b = kotak(2.0, 2.0, 2.0, [2.0, 0.0, 0.0]);
    let u = boolean(&a, &b, BoolOp::Union, "u");
    cek_tertutup(&u, 16.0, 1e-6, "union muka penuh");
}

#[test]
fn union_kubus_kecil_duduk_di_muka_kubus_besar() {
    // Kontak koplanar sebagian: kubus 1x1x1 alasnya rata di muka atas
    // kubus 2x2x2 (z=1), lebih kecil dari mukanya (T-junction).
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let b = kotak(1.0, 1.0, 1.0, [0.0, 0.0, 1.5]);
    let u = boolean(&a, &b, BoolOp::Union, "u");
    cek_tertutup(&u, 9.0, 1e-6, "union duduk di muka");
}

#[test]
fn union_tumpang_tindih_muka_atas_bawah_koplanar() {
    // Tumpang tindih sebagian; hanya muka atas/bawah (z=+-1) yang koplanar.
    // Overlap = 1 (x) * 1.5 (y) * 2 (z) = 3, union = 8+8-3 = 13.
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let b = kotak(2.0, 2.0, 2.0, [1.0, 0.5, 0.0]);
    let u = boolean(&a, &b, BoolOp::Union, "u");
    cek_tertutup(&u, 13.0, 1e-6, "union atas/bawah koplanar");
}

#[test]
fn union_kubus_identik_koplanar_semua_muka() {
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let b = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let u = boolean(&a, &b, BoolOp::Union, "u");
    cek_tertutup(&u, 8.0, 1e-6, "union identik");
}

#[test]
fn difference_lubang_kotak_rata_muka() {
    // Pemotong 1x1x2 menembus kubus 2x2x2 dengan ujung persis rata
    // muka atas dan bawah kubus. Hasil = 8 - 2 = 6.
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let b = kotak(1.0, 1.0, 2.0, [0.0, 0.0, 0.0]);
    let d = boolean(&a, &b, BoolOp::Difference, "d");
    cek_tertutup(&d, 6.0, 1e-6, "difference lubang kotak flush");
}

#[test]
fn difference_kubus_dikurangi_dirinya_sendiri_kosong() {
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let b = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let d = boolean(&a, &b, BoolOp::Difference, "d");
    cek_kosong(&d, "difference identik");
}

#[test]
fn intersect_muka_koplanar() {
    // Irisan = 1 (x) * 1.5 (y) * 2 (z) = 3; atas/bawah koplanar.
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let b = kotak(2.0, 2.0, 2.0, [1.0, 0.5, 0.0]);
    let i = boolean(&a, &b, BoolOp::Intersect, "i");
    cek_tertutup(&i, 3.0, 1e-6, "intersect koplanar");
}

#[test]
fn intersect_identik_dan_bersentuhan_muka() {
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let sama = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let i = boolean(&a, &sama, BoolOp::Intersect, "i");
    cek_tertutup(&i, 8.0, 1e-6, "intersect identik");

    // Hanya bersentuhan di satu muka: irisan bervolume nol = kosong,
    // bukan lembaran degenerat.
    let sentuh = kotak(2.0, 2.0, 2.0, [2.0, 0.0, 0.0]);
    let i2 = boolean(&a, &sentuh, BoolOp::Intersect, "i2");
    cek_kosong(&i2, "intersect sentuh muka");
}

#[test]
fn union_kubus_silinder_alas_koplanar() {
    // Alas silinder persis rata muka atas kubus (z=1).
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let seg = 48;
    let b = silinder(0.7, 2.0, seg, [0.0, 0.0, 2.0]);
    let u = boolean(&a, &b, BoolOp::Union, "u");
    let vol = 8.0 + luas_alas_silinder(0.7, seg) * 2.0;
    cek_tertutup(&u, vol, 1e-6, "union kubus+silinder alas koplanar");
}

#[test]
fn difference_balok_lubang_silinder_ujung_rata_muka() {
    // Contoh tahap 1 tapi ujung silinder persis rata muka balok
    // (tinggi sama persis), bukan menonjol keluar.
    let a = kotak(4.0, 4.0, 2.0, [0.0, 0.0, 0.0]);
    let seg = 48;
    let b = silinder(0.8, 2.0, seg, [0.0, 0.0, 0.0]);
    let d = boolean(&a, &b, BoolOp::Difference, "d");
    let vol = 32.0 - luas_alas_silinder(0.8, seg) * 2.0;
    cek_tertutup(&d, vol, 1e-6, "difference silinder flush");
}

#[test]
fn regresi_boolean_tahap1() {
    // Contoh lama: union/intersect kubus geser 1 di x (semua muka
    // samping/atas/bawah koplanar), difference silinder menonjol.
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let b = kotak(2.0, 2.0, 2.0, [1.0, 0.0, 0.0]);
    cek_tertutup(&boolean(&a, &b, BoolOp::Union, "u"), 12.0, 1e-6, "regresi union");
    cek_tertutup(&boolean(&a, &b, BoolOp::Intersect, "i"), 4.0, 1e-6, "regresi intersect");

    let balok = kotak(4.0, 4.0, 2.0, [0.0, 0.0, 0.0]);
    let lubang = silinder(0.8, 4.0, 48, [0.0, 0.0, 0.0]);
    let d = boolean(&balok, &lubang, BoolOp::Difference, "d");
    let vol = 32.0 - luas_alas_silinder(0.8, 48) * 2.0;
    cek_tertutup(&d, vol, 1e-6, "regresi difference lubang");
}

#[test]
fn hampir_koplanar_celah_dan_tumpang_tipis() {
    // Celah/tumpang setipis 1e-7..1e-6 (di sekitar epsilon snap):
    // dulu menghasilkan edge terbuka/rusak, sekarang manifold tertutup
    // dengan volume menyimpang paling besar seorde celahnya sendiri.
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    for celah in [1e-7, 1e-6, -1e-7, -1e-6] {
        let b = kotak(2.0, 2.0, 2.0, [2.0 + celah, 0.0, 0.0]);
        let u = boolean(&a, &b, BoolOp::Union, "u");
        let vol = 16.0 - if celah < 0.0 { -celah * 4.0 } else { 0.0 };
        cek_tertutup(&u, vol, 1e-5, "union hampir sentuh");
    }
}

#[test]
fn difference_silinder_hampir_rata_muka() {
    // Ujung silinder meleset 1e-7..1e-6 dari rata muka balok: dulu
    // stack overflow / hang. Kulit setipis itu di-snap rata (volume
    // menyimpang ~1e-6) atau dipertahankan sebagai rongga tertutup.
    let a = kotak(4.0, 4.0, 2.0, [0.0, 0.0, 0.0]);
    for meleset in [1e-7, -1e-7, 1e-6, -1e-6] {
        let b = silinder(0.8, 2.0 + meleset, 48, [0.0, 0.0, 0.0]);
        let d = boolean(&a, &b, BoolOp::Difference, "d");
        let vol = 32.0 - luas_alas_silinder(0.8, 48) * (2.0 + meleset.min(0.0));
        cek_tertutup(&d, vol, 1e-5, "difference hampir flush");
    }
}

#[test]
fn union_bersentuhan_rusuk_dan_rongga_tertutup() {
    // Sentuh rusuk saja: kontak non-manifold menjadi dua kulit
    // tertutup terpisah, bukan edge rusak.
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let b = kotak(2.0, 2.0, 2.0, [2.0, 2.0, 0.0]);
    cek_tertutup(&boolean(&a, &b, BoolOp::Union, "u"), 16.0, 1e-6, "union sentuh rusuk");

    // Rongga tertutup penuh: kulit dalam bervolume negatif sah,
    // volume total = kulit luar - rongga.
    let luar = kotak(4.0, 4.0, 4.0, [0.0, 0.0, 0.0]);
    let dalam = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    let d = boolean(&luar, &dalam, BoolOp::Difference, "d");
    cek_tertutup(&d, 56.0, 1e-6, "difference rongga tertutup");
}

#[test]
fn operan_kosong_jelas() {
    let kosong = Mesh::new("kosong");
    let a = kotak(2.0, 2.0, 2.0, [0.0, 0.0, 0.0]);
    cek_tertutup(&boolean(&kosong, &a, BoolOp::Union, "u"), 8.0, 1e-9, "union kosong");
    cek_tertutup(&boolean(&a, &kosong, BoolOp::Difference, "d"), 8.0, 1e-9, "diff pemotong kosong");
    cek_kosong(&boolean(&kosong, &a, BoolOp::Intersect, "i"), "intersect kosong");
    cek_kosong(&boolean(&kosong, &a, BoolOp::Difference, "d"), "diff dari kosong");
}
