//! Tes perbaikan ops: Catmull-Clark sejati, bevel busur,
//! seleksi face bebas extrude/inset, teks 3D stroke font.
use sculpta_core::mesh::Mesh;
use sculpta_core::{audit, ops, prim};

fn assert_closed(m: &Mesh, konteks: &str) {
    let a = audit(m);
    assert!(a.is_closed_manifold(),
            "{}: harus manifold tertutup, audit: {}", konteks, a.summary());
    assert!(a.volume > 0.0, "{}: volume harus positif, {}", konteks, a.volume);
}

fn kubus() -> Mesh { prim::box_mesh("kubus", 2.0, 2.0, 2.0) }

fn face_atas(m: &Mesh) -> Vec<usize> {
    (0..m.faces.len())
        .filter(|&i| m.face_normal(m.faces[i])[2] > 0.9)
        .collect()
}

// ---------- 1. Catmull-Clark ----------

#[test]
fn cc_kubus_volume_sesuai_aturan_standar() {
    // Nilai analitik aturan CC standar pada kubus sisi 2:
    // vertex point sudut = 5/9, edge point = 3/4, face point = 1
    // pada sumbunya, volume level 1 tepat 10/3.
    // CATATAN: dugaan "CC kubus menyusut lebih sedikit dari Loop"
    // ternyata keliru untuk kubus — sudut valensi 3 tertarik kuat
    // oleh aturan vertex standar, sedangkan diagonal segitiga
    // pada Loop ikut menahan bentuk. Yang dibuktikan di sini
    // adalah nilai CC standar yang eksak + manifold tertutup;
    // perbandingan CC > Loop yang benar ada di silinder quad
    // (tes berikutnya).
    let mut cc = kubus();
    ops::subdivision_cc(&mut cc, 1);
    assert_closed(&cc, "CC kubus level 1");
    assert_eq!(cc.faces.len(), 48); // 6 quad -> 24 quad -> 48 segitiga
    assert!((cc.volume() - 10.0 / 3.0).abs() < 1e-9,
            "volume CC1 kubus harus 10/3, dapat {}", cc.volume());
    assert!(cc.vertices.iter().any(|v| (v[0] - 5.0 / 9.0).abs() < 1e-12
                                    && (v[1] - 5.0 / 9.0).abs() < 1e-12
                                    && (v[2] - 5.0 / 9.0).abs() < 1e-12),
            "vertex point sudut CC (5/9,5/9,5/9) tidak ditemukan");
    assert!(cc.vertices.iter().any(|v| v[0].abs() < 1e-12
                                    && (v[1] - 0.75).abs() < 1e-12
                                    && (v[2] - 0.75).abs() < 1e-12),
            "edge point CC (0,3/4,3/4) tidak ditemukan");
    assert!(cc.vertices.iter().any(|v| v[0].abs() < 1e-12
                                    && v[1].abs() < 1e-12
                                    && (v[2] - 1.0).abs() < 1e-12),
            "face point CC (0,0,1) tidak ditemukan");

    let mut cc2 = kubus();
    ops::subdivision_cc(&mut cc2, 2);
    assert_closed(&cc2, "CC kubus level 2");
    assert_eq!(cc2.faces.len(), 192);
    println!("volume CC kubus level1={:.4} level2={:.4}", cc.volume(), cc2.volume());
    assert!(cc2.volume() < cc.volume() && cc2.volume() > 2.6,
            "CC2 mendekati limit surface: {}", cc2.volume());
}

#[test]
fn cc_silinder_quad_mempertahankan_volume_lebih_baik_dari_loop() {
    // Pada mesh quad-dominan (sisi silinder quad), CC standar
    // menyusut lebih sedikit daripada Loop pada triangulasinya.
    for levels in [1usize, 2] {
        let mut cc = prim::cylinder("c", 1.0, 2.0, 12);
        ops::subdivision_cc(&mut cc, levels);
        let mut lp = prim::cylinder("c", 1.0, 2.0, 12);
        ops::subdivision_smooth(&mut lp, levels);
        println!("silinder level {}: CC={:.4} Loop={:.4}",
                 levels, cc.volume(), lp.volume());
        assert_closed(&cc, "CC silinder");
        assert!(cc.volume() > lp.volume(),
                "level {}: CC silinder ({:.4}) > Loop ({:.4})",
                levels, cc.volume(), lp.volume());
    }
}

#[test]
fn cc_boundary_plane_dan_levels_nol() {
    // Levels 0 = tidak berubah.
    let mut m = kubus();
    let (v0, f0) = (m.vertices.len(), m.faces.len());
    ops::subdivision_cc(&mut m, 0);
    assert_eq!((m.vertices.len(), m.faces.len()), (v0, f0));
    assert!((m.volume() - 8.0).abs() < 1e-12);

    // Plane terbuka: aturan boundary, tetap terbuka tanpa edge rusak.
    let mut p = prim::plane("p", 2.0, 2.0);
    ops::subdivision_cc(&mut p, 1);
    let a = audit(&p);
    assert_eq!(a.bad_edges, 0, "{}", a.summary());
    assert!(a.open_edges > 0, "plane tetap terbuka: {}", a.summary());
    assert_eq!(p.faces.len(), 8); // 1 quad -> 4 quad -> 8 segitiga
    // Sudut batas menyusut ke (0.75, 0.75) aturan (6S+B1+B2)/8,
    // titik tengah edge batas tetap di tepi (bbox tetap 2x2).
    assert!(p.vertices.iter().any(|v| (v[0] - 0.75).abs() < 1e-12
                                   && (v[1] - 0.75).abs() < 1e-12),
            "vertex sudut boundary CC tidak ditemukan");
    let (lo, hi) = p.bbox();
    assert!((hi[0] - lo[0] - 2.0).abs() < 1e-12);
}

#[test]
fn cc_sphere_tetap_tertutup() {
    let mut s = prim::sphere("s", 1.0, 12, 8);
    ops::subdivision_cc(&mut s, 1);
    assert_closed(&s, "CC sphere");
}

// ---------- 2. Bevel busur ----------

#[test]
fn bevel_arc_kubus_busur_sejati() {
    let w = 0.2;
    let mut vols = Vec::new();
    for seg in [1usize, 2, 4, 8] {
        let mut m = kubus();
        ops::bevel_arc(&mut m, w, seg).unwrap();
        assert_closed(&m, "bevel_arc kubus");
        println!("bevel_arc seg={} volume={:.6}", seg, m.volume());
        vols.push(m.volume());
    }
    // Makin banyak segmen busur, volume naik mendekati batas fillet.
    assert!(vols[1] > vols[0], "busur 2 segmen > chamfer 1 segmen");
    assert!(vols[2] > vols[1] && vols[3] > vols[2]);
    // Batas fillet lingkaran kubus membulat (a = sisi kubus dalam):
    let a = 2.0 - 2.0 * w;
    let batas = a.powi(3) + 6.0 * a * a * w
        + 3.0 * std::f64::consts::PI * a * w * w
        + 4.0 / 3.0 * std::f64::consts::PI * w.powi(3);
    assert!(vols[3] < batas + 1e-9, "di bawah batas busur: {} vs {}", vols[3], batas);
    assert!(batas - vols[3] < 0.01, "8 segmen dekat batas: selisih {}", batas - vols[3]);
    assert!(vols[0] < 8.0 && vols[3] < 8.0);

    // Titik tengah busur seg=2 terletak persis pada lingkaran
    // singgung: pusat (0.8,0.8,0.8), radius 0.2, arah diagonal.
    let mut m = kubus();
    ops::bevel_arc(&mut m, w, 2).unwrap();
    let d = 0.8 + w / std::f64::consts::SQRT_2;
    assert!(m.vertices.iter().any(|v| (v[0] - 0.8).abs() < 1e-9
                                   && (v[1] - d).abs() < 1e-9
                                   && (v[2] - d).abs() < 1e-9),
            "titik busur tengah (0.8,{:.6},{:.6}) tidak ditemukan", d, d);
    // Semua vertex di dalam kubus membulat ideal: jarak ke kubus
    // dalam [-0.8,0.8]^3 tidak melebihi radius busur.
    for v in &m.vertices {
        let mut dist2 = 0.0;
        for c in v {
            let e = (c.abs() - 0.8).max(0.0);
            dist2 += e * e;
        }
        assert!(dist2.sqrt() <= w + 1e-9, "vertex {:?} di luar busur ideal", v);
    }
}

#[test]
fn bevel_arc_error_jujur() {
    let mut m = kubus();
    assert!(ops::bevel_arc(&mut m, 0.0, 2).is_err());
    assert!(ops::bevel_arc(&mut m, 0.2, 0).is_err());
    assert!(ops::bevel_arc(&mut m, 5.0, 2).is_err(), "width melebihi face");
    let mut p = prim::plane("p", 2.0, 2.0);
    assert!(ops::bevel_arc(&mut p, 0.1, 2).is_err(), "mesh terbuka ditolak");
}

#[test]
fn bevel_arc_sphere_kecil_tetap_tertutup() {
    let mut s = prim::sphere("s", 1.0, 16, 12);
    ops::bevel_arc(&mut s, 0.03, 3).unwrap();
    assert_closed(&s, "bevel_arc sphere");
}

// ---------- 3. Seleksi face bebas ----------

#[test]
fn extrude_satu_face_kubus_volume_tepat() {
    let mut m = kubus();
    let atas = face_atas(&m);
    assert_eq!(atas.len(), 2);
    // Satu segitiga atas (luas 2) naik 0.5 -> volume +1 tepat.
    ops::extrude_faces(&mut m, &[atas[0]], 0.5).unwrap();
    assert_closed(&m, "extrude satu face");
    assert!((m.volume() - 9.0).abs() < 1e-9, "volume={}", m.volume());
}

#[test]
fn extrude_grup_bernama_dan_faces_of_group() {
    let mut m = kubus();
    let g = m.group_id("atas");
    for fi in face_atas(&m) { m.face_group[fi] = g; }
    let sel = ops::faces_of_group(&m, "atas");
    assert_eq!(sel.len(), 2);
    assert!(ops::faces_of_group(&m, "tidak-ada").is_empty());
    // Seluruh sisi atas (luas 4) naik 1 -> volume 8 + 4.
    ops::extrude_faces(&mut m, &sel, 1.0).unwrap();
    assert_closed(&m, "extrude grup atas");
    assert!((m.volume() - 12.0).abs() < 1e-9, "volume={}", m.volume());
}

#[test]
fn extrude_seluruh_plane_jadi_solid() {
    let mut p = prim::plane("p", 2.0, 2.0);
    let semua: Vec<usize> = (0..p.faces.len()).collect();
    ops::extrude_faces(&mut p, &semua, 1.0).unwrap();
    assert_closed(&p, "extrude plane");
    assert!((p.volume() - 4.0).abs() < 1e-9, "volume={}", p.volume());
}

#[test]
fn inset_face_terpilih() {
    let mut m = kubus();
    let g = m.group_id("atas");
    for fi in face_atas(&m) { m.face_group[fi] = g; }
    let sel = ops::faces_of_group(&m, "atas");
    ops::inset_faces(&mut m, &sel, 0.2).unwrap();
    assert_closed(&m, "inset grup atas");
    // Inset datar: volume tidak berubah.
    assert!((m.volume() - 8.0).abs() < 1e-9, "volume={}", m.volume());
    // Cap atas menyusut jadi persegi 1.6 x 1.6 (luas 2.56).
    let mut cap_area = 0.0;
    for (i, f) in m.faces.iter().enumerate() {
        if m.face_group[i] == g && m.face_normal(*f)[2] > 0.9 {
            let (a, b, c) = (m.vertices[f[0] as usize],
                             m.vertices[f[1] as usize],
                             m.vertices[f[2] as usize]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            let cr = [u[1] * v[2] - u[2] * v[1],
                      u[2] * v[0] - u[0] * v[2],
                      u[0] * v[1] - u[1] * v[0]];
            cap_area += 0.5 * (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
        }
    }
    assert!((cap_area - 2.56).abs() < 1e-9, "luas cap={}", cap_area);

    // Inset satu segitiga saja juga tertutup.
    let mut m2 = kubus();
    let atas = face_atas(&m2);
    ops::inset_faces(&mut m2, &[atas[0]], 0.1).unwrap();
    assert_closed(&m2, "inset satu face");
    assert!((m2.volume() - 8.0).abs() < 1e-9);
}

#[test]
fn seleksi_face_tidak_valid_error() {
    let mut m = kubus();
    let f0 = m.faces.len();
    assert!(ops::extrude_faces(&mut m, &[], 1.0).is_err());
    assert!(ops::extrude_faces(&mut m, &[999], 1.0).is_err());
    assert!(ops::extrude_faces(&mut m, &[0], 0.0).is_err());
    assert!(ops::inset_faces(&mut m, &[], 0.1).is_err());
    assert!(ops::inset_faces(&mut m, &[999], 0.1).is_err());
    assert!(ops::inset_faces(&mut m, &[0], 0.0).is_err());
    let atas = face_atas(&m);
    assert!(ops::inset_faces(&mut m, &atas, 5.0).is_err(),
            "amount melebihi radius region");
    assert_eq!(m.faces.len(), f0, "mesh tidak berubah saat error validasi");
}

// ---------- 4. Teks 3D stroke ----------

#[test]
fn text3d_stroke_sculpta_dan_r2() {
    let m = ops::text3d_stroke("t", "SCULPTA", 2.0, 0.4).unwrap();
    assert_closed(&m, "text stroke SCULPTA");
    let (lo, hi) = m.bbox();
    println!("SCULPTA bbox x[{:.3},{:.3}] y[{:.3},{:.3}] z[{:.3},{:.3}] vol={:.3}",
             lo[0], hi[0], lo[1], hi[1], lo[2], hi[2], m.volume());
    // Tinggi nominal size; bbox boleh lebih sampai ~1 radius
    // stroke (0.12) di tiap sisi karena perpanjangan ujung box.
    let tinggi = hi[2] - lo[2];
    assert!(tinggi >= 2.0 && tinggi <= 2.0 + 2.0 * 0.12,
            "tinggi sekitar size: {}", tinggi);
    assert!((hi[1] - lo[1] - 0.4).abs() < 1e-9, "tebal = depth");
    let lebar = hi[0] - lo[0];
    assert!(lebar > 10.5 && lebar < 11.4, "lebar masuk akal: {}", lebar);

    let m = ops::text3d_stroke("t", "R2", 1.5, 0.3).unwrap();
    assert_closed(&m, "text stroke R2");
    let (lo, hi) = m.bbox();
    let tinggi = hi[2] - lo[2];
    assert!(tinggi >= 1.5 && tinggi <= 1.5 + 2.0 * 0.09,
            "tinggi R2 sekitar size: {}", tinggi);
    assert!((hi[1] - lo[1] - 0.3).abs() < 1e-9);
    let lebar = hi[0] - lo[0];
    assert!(lebar > 2.2 && lebar < 2.45, "lebar R2: {}", lebar);
}

#[test]
fn text3d_stroke_semua_karakter_dan_error() {
    let m = ops::text3d_stroke(
        "t", "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 -.!?", 1.0, 0.2).unwrap();
    assert_closed(&m, "text stroke semua karakter");
    // Huruf kecil jadi kapital.
    let m = ops::text3d_stroke("t", "ok", 1.0, 0.2).unwrap();
    assert_closed(&m, "text stroke huruf kecil");
    assert!(ops::text3d_stroke("t", "HALO@", 1.0, 0.2).is_err());
    assert!(ops::text3d_stroke("t", "", 1.0, 0.2).is_err());
    assert!(ops::text3d_stroke("t", "   ", 1.0, 0.2).is_err());
    assert!(ops::text3d_stroke("t", "OK", 0.0, 0.2).is_err());
    assert!(ops::text3d_stroke("t", "OK", 1.0, 0.0).is_err());
}

// ---------- Regresi singkat API lama ----------

#[test]
fn regresi_api_lama() {
    let mut m = kubus();
    ops::bevel(&mut m, 0.2, 3).unwrap();
    assert_closed(&m, "bevel lama");
    assert!(m.volume() < 8.0);

    let mut m = kubus();
    ops::subdivision_smooth(&mut m, 1);
    assert_closed(&m, "Loop lama");

    let mut m = kubus();
    ops::extrude(&mut m, 0.5, ops::Axis::Z).unwrap();
    assert_closed(&m, "extrude sumbu lama");
    assert!((m.volume() - 10.0).abs() < 1e-9, "volume={}", m.volume());

    let mut m = kubus();
    ops::inset(&mut m, 0.2, ops::Axis::Z).unwrap();
    assert_closed(&m, "inset sumbu lama");
    assert!((m.volume() - 8.0).abs() < 1e-9);

    let t = ops::text3d("t", "OK", 1.0, 0.3).unwrap();
    assert_closed(&t, "text3d piksel lama");
}
