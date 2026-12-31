//! Tes perbaikan 2 (sim): self-collision cloth/soft body +
//! permukaan fluid halus (marching tetrahedra medan densitas).
use sculpta_core::anim::evaluate;
use sculpta_core::mesh::{audit, Mesh, Object, Scene, V3};
use sculpta_core::sim::{
    bake_vertex_frames, cloth_mesh, fluid_surface_mesh, particle_mesh,
    simulate_cloth, simulate_cloth_ex, simulate_fluid_surface,
    simulate_soft_ex, ClothParams, FluidParams, FluidSurfaceParams,
    SelfCollisionParams, SoftParams,
};
use std::collections::{HashMap, HashSet};

fn dist(a: V3, b: V3) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)
        + (a[2] - b[2]).powi(2)).sqrt()
}

/// Jarak minimum pasangan vertex berjarak graf > 2 pada mesh
/// (definisi "non-tetangga" yang sama dengan self-collision sim).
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

#[test]
fn cloth_terlipat_tidak_saling_tembus_kasar() {
    // Kain vertikal 2x2 grid 10x10 (spacing 0,2), separuh kanan
    // dilipat menimpa separuh kiri dengan celah awal hanya 0,03.
    let mut mesh = cloth_mesh("kain", 2.0, 2.0, 10, 10,
                              [0.0, 0.0, 2.0], true);
    for v in &mut mesh.vertices {
        if v[0] > 0.0 {
            v[0] = -v[0];
            v[1] = 0.03;
        }
    }
    // Tanpa pin & gravitasi nol: satu-satunya gaya yang membuka
    // lipatan adalah self-collision (pin di baris atas menahan
    // lapis dekat pin tetap rapat, jadi bukan pengukur yang adil).
    let params = ClothParams {
        gravity: 0.0,
        wind: [0.0; 3],
        floor: None,
        sphere: None,
        damping: 0.05,
        fps: 24.0,
        pinned: vec![],
    };
    // Tanpa self-collision: dua lapis tetap hampir berimpit.
    let tanpa = simulate_cloth_ex(&mesh, 48, &params, None);
    let min_tanpa = min_non_neighbor_dist(&mesh, tanpa.last().unwrap());
    // Default simulate_cloth: self-collision aktif.
    let dengan = simulate_cloth(&mesh, 48, &params);
    let min_dengan = min_non_neighbor_dist(&mesh, dengan.last().unwrap());
    assert!(min_tanpa < 0.07,
            "kontrol tanpa self-collision harus tetap rapat: {}",
            min_tanpa);
    // min_dist auto = 0,65 x median edge (~0,2) = ~0,13; toleransi
    // kasar karena constraint jarak + pin ikut menarik.
    assert!(min_dengan > 0.09,
            "lapis kain terlipat harus terpisah, jarak min \
             non-tetangga: {} (tanpa: {})", min_dengan, min_tanpa);
    assert!(min_dengan > min_tanpa * 1.8,
            "self-collision harus jauh lebih terpisah: {} vs {}",
            min_dengan, min_tanpa);
}

#[test]
fn softbody_self_collision_menahan_tekanan_pipih() {
    // Bola lembut dijatuhkan dengan pegas lunak + tanpa tekanan
    // volume: tanpa self-collision ia tertekan sangat pipih,
    // dengan self-collision sisi atas-bawah tidak saling menembus.
    let mut mesh = sculpta_core::prim::sphere("lembut", 0.7, 20, 14);
    mesh.translate([0.0, 0.0, 1.1]);
    let params = SoftParams {
        gravity: -19.6,
        floor: 0.0,
        bounce: 0.0,
        stiffness: 0.25,
        pressure: 0.0,
        fps: 24.0,
    };
    let tanpa = simulate_soft_ex(&mesh, 72, &params, None);
    let dengan = simulate_soft_ex(
        &mesh, 72, &params, Some(SelfCollisionParams::auto()));
    let tinggi = |pos: &[V3]| {
        let lo = pos.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
        let hi = pos.iter().map(|p| p[2])
            .fold(f64::NEG_INFINITY, f64::max);
        (lo, hi - lo)
    };
    let (lo_tanpa, h_tanpa) = tinggi(tanpa.last().unwrap());
    let (lo_dengan, h_dengan) = tinggi(dengan.last().unwrap());
    assert!(lo_tanpa >= -1e-9 && lo_dengan >= -1e-9,
            "tembus lantai: {} / {}", lo_tanpa, lo_dengan);
    let min_dengan = min_non_neighbor_dist(&mesh, dengan.last().unwrap());
    assert!(h_dengan > h_tanpa + 0.03,
            "self-collision menahan pipih: tinggi {} vs tanpa {}",
            h_dengan, h_tanpa);
    assert!(min_dengan > 0.05,
            "jarak min non-tetangga soft body: {}", min_dengan);
}

/// Sudut rata-rata antar normal face bertetangga (derajat):
/// makin kecil makin halus permukaannya.
fn mean_dihedral_deg(mesh: &Mesh) -> f64 {
    let mut edge_faces: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (fi, f) in mesh.faces.iter().enumerate() {
        for i in 0..3 {
            let (a, b) = (f[i], f[(i + 1) % 3]);
            edge_faces.entry((a.min(b), a.max(b)))
                .or_default().push(fi);
        }
    }
    let (mut sum, mut cnt) = (0.0, 0usize);
    for faces in edge_faces.values() {
        if faces.len() == 2 {
            let n1 = mesh.face_normal(mesh.faces[faces[0]]);
            let n2 = mesh.face_normal(mesh.faces[faces[1]]);
            let d = (n1[0] * n2[0] + n1[1] * n2[1] + n1[2] * n2[2])
                .clamp(-1.0, 1.0);
            sum += d.acos().to_degrees();
            cnt += 1;
        }
    }
    sum / cnt.max(1) as f64
}

#[test]
fn fluid_surface_mesh_manifold_volume_dan_lebih_halus_dari_bola() {
    // Blok partikel 6x6x6 spacing 0,25 (volume partikel total
    // 216 x 0,25^3 = 3,375).
    let spacing = 0.25;
    let mut centers = Vec::new();
    for k in 0..6 { for j in 0..6 { for i in 0..6 {
        centers.push([(i as f64 - 2.5) * spacing,
                      (j as f64 - 2.5) * spacing,
                      (k as f64 + 0.5) * spacing]);
    }}}
    let surf = fluid_surface_mesh("air", &centers, spacing).unwrap();
    let a = audit(&surf);
    assert!(a.is_closed_manifold(), "permukaan fluid: {}", a.summary());
    assert!((a.volume - 3.375).abs() < 0.85,
            "volume permukaan ~3,375: {}", a.volume);
    // Bukan bola per partikel: satu permukaan menyatu dan normal
    // antar face bertetangga jauh lebih searah (lebih halus)
    // daripada oktahedron per partikel.
    let balls = particle_mesh("bola", &centers, spacing * 0.55);
    let halus_surf = mean_dihedral_deg(&surf);
    let halus_bola = mean_dihedral_deg(&balls);
    assert!(halus_surf < halus_bola * 0.65,
            "permukaan harus lebih halus: sudut normal rata-rata \
             {:.1} derajat vs bola {:.1}", halus_surf, halus_bola);
}

#[test]
fn fluid_surface_bake_shape_key_tetap_jalan() {
    let params = FluidParams {
        count: 250,
        origin: [0.0, 0.0, 1.6],
        size: [1.4, 1.4, 1.4],
        gravity: -9.8,
        floor: 0.0,
        bounds: [1.6, 1.6],
        viscosity: 0.5,
        fps: 24.0,
        seed: 777,
    };
    let spacing = (1.4f64.powi(3) / 250.0).cbrt();
    let (mesh, frames) = simulate_fluid_surface(
        48, &params, &FluidSurfaceParams::auto(spacing)).unwrap();
    assert_eq!(frames.len(), 48);
    // Topologi tetap: semua frame jumlah vertex sama dengan basis,
    // syarat bake shape key.
    assert!(frames.iter().all(|f| f.len() == mesh.vertices.len()));
    // Frame akhir (referensi topologi) manifold + volume wajar
    // (volume partikel ~250 x spacing^3 = 2,74).
    let mut akhir = mesh.clone();
    akhir.vertices = frames.last().unwrap().clone();
    let a = audit(&akhir);
    assert!(a.is_closed_manifold(), "frame akhir: {}", a.summary());
    assert!(a.volume > 1.5 && a.volume < 3.8,
            "volume akhir wajar: {}", a.volume);
    assert!(a.bbox_min[2] > -0.15 && a.bbox_max[2] < 1.3,
            "air menetap di lantai: z [{}, {}]",
            a.bbox_min[2], a.bbox_max[2]);
    // Bake shape key lalu evaluasi frame akhir + tengah.
    let mut scene = Scene::default();
    scene.objects.push(Object::new("air", mesh));
    bake_vertex_frames(&mut scene, "air", &frames, 1.0);
    let ev = evaluate(&scene, 48.0);
    let m = &ev.get("air").unwrap().mesh;
    assert!(audit(m).is_closed_manifold(),
            "hasil bake frame 48: {}", audit(m).summary());
    assert!((audit(m).volume - a.volume).abs() < 0.05,
            "volume hasil bake {} vs frame {}", audit(m).volume,
            a.volume);
    let tengah = evaluate(&scene, 24.5);
    assert_eq!(tengah.get("air").unwrap().mesh.vertices.len(),
               frames[0].len());
}
