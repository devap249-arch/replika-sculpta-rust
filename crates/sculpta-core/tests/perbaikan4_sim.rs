//! Tes perbaikan 4 (sim): fluid FLIP/PIC grid MAC, ketebalan
//! cloth sejati saat simulasi, sculpt dyntopo lokal.
use sculpta_core::mesh::{audit, Mesh, V3};
use sculpta_core::sim::{
    cloth_mesh, dyntopo_refine, fluid_spacing, fluid_surface_mesh,
    sculpt, sculpt_dyntopo, simulate_cloth_ex, simulate_cloth_opts,
    simulate_cloth_thick, simulate_fluid_flip, simulate_fluid_mode,
    ClothParams, ClothSimOptions, DyntopoParams, FlipParams,
    FluidMode, FluidParams,
};
use std::collections::HashSet;

fn dist(a: V3, b: V3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
        + (a[2] - b[2]).powi(2)).sqrt()
}

fn bbox(pos: &[V3]) -> (V3, V3) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in pos {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    (lo, hi)
}

/// Jarak minimum pasangan vertex berjarak graf > 2 (definisi
/// non-tetangga self-collision yang sama dengan sim).
fn min_non_neighbor_dist(mesh: &Mesh, pos: &[V3]) -> f64 {
    let n = pos.len();
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for f in &mesh.faces {
        for i in 0..3 {
            let (a, b) = (f[i] as usize, f[(i + 1) % 3] as usize);
            if !adj[a].contains(&b) { adj[a].push(b); }
            if !adj[b].contains(&a) { adj[b].push(a); }
        }
    }
    let excluded: Vec<HashSet<usize>> = (0..n).map(|i| {
        let mut s = HashSet::new();
        s.insert(i);
        for &j in &adj[i] {
            s.insert(j);
            for &k in &adj[j] { s.insert(k); }
        }
        s
    }).collect();
    let mut best = f64::INFINITY;
    for i in 0..n {
        for j in i + 1..n {
            if !excluded[i].contains(&j) {
                best = best.min(dist(pos[i], pos[j]));
            }
        }
    }
    best
}

// ---------------------------------------------------------- fluid FLIP

fn flip_params() -> FluidParams {
    FluidParams {
        count: 512,
        origin: [0.0, 0.0, 1.4],
        size: [1.2, 1.2, 1.2],
        gravity: -9.8,
        floor: 0.0,
        bounds: [1.1, 1.1],
        viscosity: 0.5,
        fps: 24.0,
        seed: 777,
    }
}

#[test]
fn flip_blok_air_jatuh_menyebar_menetap_tanpa_tembus() {
    let p = flip_params();
    let spacing = fluid_spacing(&p);
    let (frames, report) =
        simulate_fluid_flip(96, &p, &FlipParams::default()).unwrap();
    eprintln!("FLIP report: {:?}", report);
    assert_eq!(frames.len(), 96);
    // Partikel tidak hilang / tidak bertambah.
    assert!(frames.iter().all(|f| f.len() == report.particles));
    assert_eq!(report.particles, 512);
    // Tidak tembus lantai/dinding di frame mana pun (offset
    // radius spacing/2 dari permukaan domain).
    let r = spacing * 0.5;
    for (fi, fr) in frames.iter().enumerate() {
        for q in fr {
            assert!(q[2] >= r - 1e-9,
                    "frame {} tembus lantai: z={}", fi, q[2]);
            assert!(q[0].abs() <= 1.1 - r + 1e-9
                    && q[1].abs() <= 1.1 - r + 1e-9,
                    "frame {} tembus dinding: {:?}", fi, q);
            assert!(q.iter().all(|v| v.is_finite()));
        }
    }
    let (lo0, hi0) = bbox(&frames[0]);
    let (lo1, hi1) = bbox(frames.last().unwrap());
    eprintln!("FLIP bbox awal x[{:.2},{:.2}] z[{:.2},{:.2}] -> \
               akhir x[{:.2},{:.2}] y[{:.2},{:.2}] z[{:.2},{:.2}]",
              lo0[0], hi0[0], lo0[2], hi0[2],
              lo1[0], hi1[0], lo1[1], hi1[1], lo1[2], hi1[2]);
    // Menyebar: lebar akhir jauh lebih besar dari blok awal,
    // tinggi akhir jauh lebih rendah (menetap jadi lapisan).
    assert!(hi1[0] - lo1[0] > (hi0[0] - lo0[0]) * 1.35,
            "harus menyebar x: {:.2} -> {:.2}",
            hi0[0] - lo0[0], hi1[0] - lo1[0]);
    assert!(hi1[1] - lo1[1] > (hi0[1] - lo0[1]) * 1.35,
            "harus menyebar y: {:.2} -> {:.2}",
            hi0[1] - lo0[1], hi1[1] - lo1[1]);
    assert!(hi1[2] < 0.75,
            "harus menetap rendah, z maks akhir {:.2}", hi1[2]);
    // Menetap: kecepatan akhir kecil.
    assert!(report.final_mean_speed < 0.35,
            "kecepatan rata-rata akhir {:.3}",
            report.final_mean_speed);
    // Proyeksi Poisson benar-benar menekan divergensi.
    assert!(report.max_divergence_after < 1.0,
            "divergensi sesudah proyeksi maks {:.4}",
            report.max_divergence_after);
    assert!(report.pressure_iterations_total > 0);
    // Volume terjaga: permukaan halus frame akhir ~ volume
    // partikel (512 x spacing^3 = volume blok 1,728).
    let surf = fluid_surface_mesh("air", frames.last().unwrap(),
                                  spacing).unwrap();
    let a = audit(&surf);
    eprintln!("FLIP permukaan akhir: {}", a.summary());
    assert!(a.is_closed_manifold(), "permukaan: {}", a.summary());
    assert!(a.volume > 1.728 * 0.6 && a.volume < 1.728 * 1.45,
            "volume permukaan akhir {:.3} vs blok 1,728", a.volume);
}

#[test]
fn pic_lebih_redam_dan_mode_parse() {
    assert_eq!(FluidMode::parse("flip"), Some(FluidMode::Flip));
    assert_eq!(FluidMode::parse("PIC"), Some(FluidMode::Pic));
    assert_eq!(FluidMode::parse("sph"), Some(FluidMode::Sph));
    assert_eq!(FluidMode::parse("xxx"), None);
    let p = flip_params();
    let pic = simulate_fluid_mode(72, &p, FluidMode::Pic,
                                  &FlipParams::default()).unwrap();
    let (lo, hi) = bbox(pic.last().unwrap());
    eprintln!("PIC bbox akhir x[{:.2},{:.2}] z[{:.2},{:.2}]",
              lo[0], hi[0], lo[2], hi[2]);
    assert_eq!(pic.len(), 72);
    assert!(pic.iter().all(|f| f.len() == 512));
    assert!(lo[2] >= 0.0 && hi[2] < 0.85,
            "PIC juga jatuh+menetap: z [{:.2},{:.2}]", lo[2], hi[2]);
    assert!(hi[0] - lo[0] > 1.5, "PIC menyebar: {:.2}", hi[0] - lo[0]);
    // Parameter tidak valid ditolak, bukan panik.
    let mut bad = FlipParams::default();
    bad.flip_ratio = 1.5;
    assert!(simulate_fluid_flip(4, &p, &bad).is_err());
}

// ------------------------------------------------------- cloth thickness

#[test]
fn cloth_thickness_offset_lantai_dan_bola() {
    // Kain horizontal dijatuhkan ke lantai: permukaan tengah
    // berhenti di thickness/2, bukan di lantai.
    let mesh = cloth_mesh("kain", 1.6, 1.6, 10, 10,
                          [0.0, 0.0, 0.9], false);
    let params = ClothParams {
        gravity: -9.8, wind: [0.0; 3], floor: Some(0.0),
        sphere: None, damping: 0.05, fps: 24.0, pinned: vec![],
    };
    let tipis = simulate_cloth_ex(&mesh, 72, &params, None);
    let tebal = simulate_cloth_thick(&mesh, 72, &params, 0.2);
    let min_z = |fr: &[V3]| fr.iter().map(|v| v[2])
        .fold(f64::INFINITY, f64::min);
    eprintln!("cloth lantai: min z tipis {:.3} tebal {:.3}",
              min_z(tipis.last().unwrap()),
              min_z(tebal.last().unwrap()));
    assert!(min_z(tipis.last().unwrap()) < 0.03,
            "kontrol tanpa thickness menempel lantai");
    // Semua frame (bukan hanya akhir) menghormati offset.
    for fr in &tebal {
        assert!(min_z(fr) >= 0.1 - 1e-9,
                "tembus offset lantai: min z {:.4}", min_z(fr));
    }
    assert!(min_z(tebal.last().unwrap()) < 0.16,
            "kain tebal menetap di ~thickness/2: {:.3}",
            min_z(tebal.last().unwrap()));

    // Bola: permukaan tengah tidak lebih dekat dari r+thickness/2.
    let mesh2 = cloth_mesh("kain2", 1.8, 1.8, 12, 12,
                           [0.0, 0.0, 1.15], false);
    let params2 = ClothParams {
        gravity: -9.8, wind: [0.0; 3], floor: Some(0.0),
        sphere: Some(([0.0, 0.0, 0.5], 0.5)),
        damping: 0.05, fps: 24.0, pinned: vec![],
    };
    let frames = simulate_cloth_thick(&mesh2, 72, &params2, 0.24);
    let mut min_d = f64::INFINITY;
    for fr in &frames {
        for v in fr {
            min_d = min_d.min(dist(*v, [0.0, 0.0, 0.5]));
        }
    }
    eprintln!("cloth bola: jarak min ke pusat {:.3} (r+half=0,62)",
              min_d);
    assert!(min_d >= 0.62 - 1e-9,
            "tembus offset bola: jarak min {:.4}", min_d);
    // Dan kain benar-benar menyentuh bola (bukan melayang jauh).
    assert!(min_d < 0.75, "kain harus kontak bola: {:.3}", min_d);
}

#[test]
fn cloth_thickness_self_collision_sejarak_tebal() {
    // Lipatan rapat celah awal 0,03 (seperti tes perbaikan 2):
    // dengan thickness 0,16 lapis harus terpisah ~0,16, dan
    // thickness mengaktifkan self-collision walau opsi-nya None.
    let mut mesh = cloth_mesh("kain", 2.0, 2.0, 10, 10,
                              [0.0, 0.0, 2.0], true);
    for v in &mut mesh.vertices {
        if v[0] > 0.0 {
            v[0] = -v[0];
            v[1] = 0.03;
        }
    }
    let params = ClothParams {
        gravity: 0.0, wind: [0.0; 3], floor: None, sphere: None,
        damping: 0.05, fps: 24.0, pinned: vec![],
    };
    let tanpa = simulate_cloth_ex(&mesh, 48, &params, None);
    let min_tanpa = min_non_neighbor_dist(&mesh, tanpa.last().unwrap());
    let dengan = simulate_cloth_opts(&mesh, 48, &params,
        &ClothSimOptions { self_collision: None, thickness: 0.16 });
    let min_dengan =
        min_non_neighbor_dist(&mesh, dengan.last().unwrap());
    let (lo_d, hi_d) = bbox(dengan.last().unwrap());
    eprintln!("cloth lipatan: jarak min non-tetangga tanpa {:.3} \
               thickness 0,16 -> {:.3}; bbox akhir y[{:.3},{:.3}] \
               x[{:.3},{:.3}] z[{:.3},{:.3}]",
              min_tanpa, min_dengan, lo_d[1], hi_d[1],
              lo_d[0], hi_d[0], lo_d[2], hi_d[2]);
    assert!(min_tanpa < 0.07, "kontrol tetap rapat: {:.3}", min_tanpa);
    assert!(min_dengan > 0.12,
            "lapis terpisah ~thickness: {:.3}", min_dengan);
    assert!(min_dengan > min_tanpa * 2.0);
    // Tapi tidak terlempar membuka jauh melebihi thickness
    // (koreksi kontak diserap, bukan jadi kecepatan).
    assert!(min_dengan < 0.32 && hi_d[1] - lo_d[1] < 0.75,
            "lipatan membuka berlebihan: jarak {:.3} lebar y {:.3}",
            min_dengan, hi_d[1] - lo_d[1]);
}

// ------------------------------------------------------------- dyntopo

#[test]
fn dyntopo_refine_lokal_manifold_volume_tetap() {
    let mut mesh = sculpta_core::prim::sphere("bola", 1.0, 16, 12);
    let (v0, f0) = (mesh.vertices.len(), mesh.faces.len());
    let vol0 = mesh.volume();
    let center = [0.0, 0.0, 1.0];
    let report = dyntopo_refine(&mut mesh, center, 0.45,
                                &DyntopoParams::new(0.08)).unwrap();
    eprintln!("dyntopo refine: {:?}", report);
    assert!(report.splits > 20, "harus banyak belahan: {}",
            report.splits);
    assert_eq!(report.vertices_before, v0);
    assert_eq!(report.vertices_after, v0 + report.splits);
    assert!(report.faces_after > f0);
    // Lokal: semua vertex baru di dalam radius brush.
    for v in &mesh.vertices[v0..] {
        assert!(dist(*v, center) <= 0.45 + 1e-9,
                "vertex baru di luar radius: {:?}", v);
    }
    // Belahan jauh (kutub bawah) tidak bertambah: tidak ada
    // vertex baru di separuh bawah.
    assert!(mesh.vertices[v0..].iter().all(|v| v[2] > 0.3));
    let a = audit(&mesh);
    assert!(a.is_closed_manifold(), "sesudah refine: {}",
            a.summary());
    // Refine saja tidak mengubah volume (vertex di tengah edge).
    assert!((a.volume - vol0).abs() < 1e-9,
            "volume refine {:.6} vs awal {:.6}", a.volume, vol0);
    // Edge di dalam radius kini <= detail (kecuali yang titik
    // tengahnya di luar radius).
    let mut max_edge_in = 0.0f64;
    for f in &mesh.faces {
        for e in 0..3 {
            let (pa, pb) = (mesh.vertices[f[e] as usize],
                            mesh.vertices[f[(e + 1) % 3] as usize]);
            let mid = [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0,
                       (pa[2] + pb[2]) / 2.0];
            if dist(mid, center) <= 0.45 {
                max_edge_in = max_edge_in.max(dist(pa, pb));
            }
        }
    }
    assert!(max_edge_in <= 0.08 + 1e-9,
            "edge terpanjang dalam radius {:.4}", max_edge_in);
}

#[test]
fn sculpt_dyntopo_detail_lokal_dan_batas_vertex() {
    // Bola kasar: sculpt biasa hanya menggerakkan sedikit vertex;
    // dyntopo menambah vertex lokal dulu sehingga tonjolan lebih
    // halus/terbentuk, manifold tertutup, volume naik wajar.
    let base = sculpta_core::prim::sphere("bola", 1.0, 16, 12);
    let vol0 = base.volume();
    let center = [0.0, 0.0, 1.0];

    let mut kasar = base.clone();
    let touched_kasar =
        sculpt(&mut kasar, "draw", center, 0.45, 0.18, None).unwrap();

    let mut mesh = base.clone();
    let report = sculpt_dyntopo(&mut mesh, "draw", center, 0.45,
                                0.18, None,
                                &DyntopoParams::new(0.08)).unwrap();
    eprintln!("sculpt dyntopo: {:?} (kasar touched {})",
              report, touched_kasar);
    assert!(report.splits > 20);
    assert!(report.touched > touched_kasar * 3,
            "dyntopo menyentuh jauh lebih banyak vertex: {} vs {}",
            report.touched, touched_kasar);
    let a = audit(&mesh);
    assert!(a.is_closed_manifold(), "sesudah sculpt dyntopo: {}",
            a.summary());
    assert!(a.volume > vol0 * 1.005 && a.volume < vol0 * 1.35,
            "volume naik wajar: {:.3} -> {:.3}", vol0, a.volume);
    assert!(a.bbox_max[2] > 1.08,
            "tonjolan terbentuk: z maks {:.3}", a.bbox_max[2]);

    // Batas vertex dihormati dan manifold tetap tertutup.
    let mut capped = base.clone();
    let cap = base.vertices.len() + 10;
    let report = sculpt_dyntopo(&mut capped, "draw", center, 0.45,
                                0.18, None,
                                &DyntopoParams {
                                    detail: 0.05,
                                    max_vertices: cap,
                                }).unwrap();
    assert!(report.hit_cap);
    assert!(capped.vertices.len() <= cap);
    assert!(audit(&capped).is_closed_manifold());

    // Brush tidak dikenal / jauh dari mesh: error, mesh utuh.
    let mut utuh = base.clone();
    assert!(sculpt_dyntopo(&mut utuh, "xxx", center, 0.45, 0.18,
                           None, &DyntopoParams::new(0.08)).is_err());
    assert!(sculpt_dyntopo(&mut utuh, "draw", [9.0, 9.0, 9.0],
                           0.45, 0.18, None,
                           &DyntopoParams::new(0.08)).is_err());
    assert_eq!(utuh.vertices.len(), base.vertices.len());
    assert_eq!(utuh.faces.len(), base.faces.len());
}
