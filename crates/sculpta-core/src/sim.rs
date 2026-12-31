//! Tahap 5: sculpt brush + simulasi (rigid body, cloth, soft body,
//! particle, fluid SPH) + remesh voxel. Full Rust, std saja,
//! clean-room.
//!
//! Semua simulasi di-bake ke animasi tahap 4: rigid body menjadi
//! keyframe `loc`, sedangkan cloth/soft body/particle/fluid menjadi
//! shape key per frame (crossfade linear antar frame = interpolasi
//! vertex), sehingga bisa di-render `renderanim` GIF/MP4 dan
//! dievaluasi dengan [`crate::anim::evaluate`].
//!
//! Kejujuran skala: ini simulasi perintah-teks skala kecil-menengah
//! (ratusan-ratusan partikel, grid cloth puluhan x puluhan), bukan
//! solver produksi ala Blender (tidak ada CCD). Perbaikan 2 menambah
//! self-collision sederhana cloth/soft body (tolak partikel
//! non-tetangga yang terlalu dekat, spatial hash) dan permukaan
//! fluid halus (marching tetrahedra dari medan densitas partikel,
//! bukan bola per partikel) lewat API `simulate_fluid_surface` /
//! `fluid_surface_mesh`; parser DSL ada di `dsl.rs`, jadi opsi
//! perintah `fluid ... surface` / `self-collision` belum terhubung
//! ke DSL dari file ini — self-collision aktif secara default di
//! `simulate_cloth`/`simulate_soft` sehingga DSL lama otomatis
//! mendapatkannya.
//!
//! Perbaikan 4 menambah, masih sebagai API publik untuk
//! dihubungkan koordinator DSL: fluid FLIP/PIC grid MAC +
//! proyeksi tekanan Poisson ([`simulate_fluid_flip`],
//! [`simulate_fluid_mode`], [`simulate_fluid_surface_mode`]),
//! ketebalan cloth sejati selama simulasi
//! ([`simulate_cloth_opts`]/[`simulate_cloth_thick`], offset
//! `thickness/2` ke lantai/bola + self-collision sejarak
//! `thickness`), dan sculpt dyntopo subdivisi adaptif lokal
//! ([`sculpt_dyntopo`]/[`dyntopo_refine`]).
use crate::anim::{Ease, ShapeKeySet};
use crate::mesh::*;
use std::collections::HashMap;

// ------------------------------------------------------------ util

/// RNG deterministik xorshift64* (hasil simulasi bisa diulang persis).
pub struct Rng(pub u64);
impl Rng {
    pub fn new(seed: u64) -> Self { Rng(seed.max(1)) }
    pub fn next_f64(&mut self) -> f64 {
        let mut x = self.0;
        x ^= x >> 12; x ^= x << 25; x ^= x >> 27;
        self.0 = x;
        let v = x.wrapping_mul(0x2545F4914F6CDD1D);
        (v >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.next_f64()
    }
}

fn falloff(d: f64, r: f64) -> f64 {
    if d >= r || r <= 0.0 { return 0.0; }
    let t = 1.0 - (d / r) * (d / r);
    t * t
}

// ----------------------------------------------------- self-collision

/// Parameter self-collision sederhana (cloth & soft body).
/// `min_dist` jarak minimum antar partikel non-tetangga;
/// 0 = otomatis (0,65 x median panjang edge mesh).
/// `iterations` jumlah pass penolakan per iterasi constraint solver.
#[derive(Clone, Copy, Debug)]
pub struct SelfCollisionParams {
    pub min_dist: f64,
    pub iterations: usize,
}

impl SelfCollisionParams {
    pub fn auto() -> Self {
        SelfCollisionParams { min_dist: 0.0, iterations: 1 }
    }
}

/// Penolak partikel non-tetangga yang terlalu dekat. Tetangga
/// didefinisikan sebagai jarak graf <= 2 (edge langsung dan
/// tetangga-dari-tetangga pada mesh) — pasangan itu diatur
/// constraint pegas/jarak, bukan self-collision, supaya permukaan
/// yang melengkung rapat (mis. dekat kutub bola) tidak ditolak
/// dirinya sendiri. Pasangan kandidat dicari dengan spatial hash
/// (sel = min_dist, cek 27 sel tetangga), bukan O(n^2).
struct SelfCollider {
    min_dist: f64,
    iterations: usize,
    excluded: Vec<std::collections::HashSet<usize>>,
}

impl SelfCollider {
    fn new(n: usize, cons: &[(usize, usize, f64)],
           p: &SelfCollisionParams) -> Option<Self> {
        if n == 0 || cons.is_empty() { return None; }
        let min_dist = if p.min_dist > 0.0 {
            p.min_dist
        } else {
            let mut lens: Vec<f64> = cons.iter().map(|c| c.2).collect();
            lens.sort_by(|a, b| a.partial_cmp(b).unwrap());
            0.65 * lens[lens.len() / 2]
        };
        if min_dist <= 0.0 { return None; }
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
        for &(a, b, _) in cons {
            adj[a].push(b);
            adj[b].push(a);
        }
        let excluded: Vec<std::collections::HashSet<usize>> =
            (0..n).map(|i| {
                let mut s = std::collections::HashSet::new();
                s.insert(i);
                for &j in &adj[i] {
                    s.insert(j);
                    for &k in &adj[j] { s.insert(k); }
                }
                s
            }).collect();
        Some(SelfCollider { min_dist,
                            iterations: p.iterations.max(1),
                            excluded })
    }

    /// Dorong berpisah pasangan non-tetangga berjarak < min_dist.
    /// Partikel terpin tidak bergerak (pasangannya menanggung
    /// seluruh koreksi); dua-duanya terpin = dilewati.
    /// `prev` posisi Verlet substep sebelumnya: 85% koreksi
    /// diserap ke `prev` supaya koreksi kontak tidak berubah
    /// jadi kecepatan besar (kontak kain tak elastis; tanpa ini
    /// lipatan yang tumpang tindih terlempar membuka).
    fn resolve(&self, pos: &mut [V3], pinned: &[bool],
               prev: &mut [V3]) {
        let cell = self.min_dist;
        for _ in 0..self.iterations {
            let mut grid: HashMap<(i64, i64, i64), Vec<usize>> =
                HashMap::new();
            for (i, p) in pos.iter().enumerate() {
                let key = [(p[0] / cell).floor() as i64,
                           (p[1] / cell).floor() as i64,
                           (p[2] / cell).floor() as i64];
                grid.entry((key[0], key[1], key[2]))
                    .or_default().push(i);
            }
            // Kumpulkan pasangan dulu (deterministik: terurut).
            let mut pairs: Vec<(usize, usize)> = Vec::new();
            for (i, p) in pos.iter().enumerate() {
                let c = [(p[0] / cell).floor() as i64,
                         (p[1] / cell).floor() as i64,
                         (p[2] / cell).floor() as i64];
                for dx in -1..=1 { for dy in -1..=1 { for dz in -1..=1 {
                    if let Some(ids) = grid.get(&(c[0] + dx, c[1] + dy,
                                                  c[2] + dz)) {
                        for &j in ids {
                            if j > i && !self.excluded[i].contains(&j)
                                && len(sub(pos[j], pos[i])) < cell {
                                pairs.push((i, j));
                            }
                        }
                    }
                }}}
            }
            if pairs.is_empty() { break; }
            pairs.sort_unstable();
            pairs.dedup();
            // Koreksi Jacobi (perbaikan 4): akumulasi koreksi
            // semua pasangan lalu terapkan rata-ratanya per
            // partikel. Koreksi Gauss-Seidel penuh per pasangan
            // mendorong berlipat bila satu partikel tumpang
            // tindih dengan banyak pasangan (lipatan rapat),
            // dan Verlet mengubah dorongan berlebih itu jadi
            // kecepatan — kain terlempar membuka. Rata-rata
            // Jacobi: pasangan tunggal tetap terpisah penuh,
            // banyak pasangan searah tidak berlipat.
            let mut corr = vec![[0.0; 3]; pos.len()];
            let mut cnt = vec![0usize; pos.len()];
            for (i, j) in pairs {
                let (wi, wj) = (if pinned[i] { 0.0 } else { 1.0 },
                                if pinned[j] { 0.0 } else { 1.0 });
                let wsum = wi + wj;
                if wsum == 0.0 { continue; }
                let delta = sub(pos[j], pos[i]);
                let dist = len(delta);
                if dist >= cell { continue; }
                // Berimpit persis: arah pisah deterministik dari
                // indeks pasangan (tidak ada normal yang jelas).
                let dir = if dist > 1e-12 {
                    scale(delta, 1.0 / dist)
                } else {
                    let mut rng = Rng::new(
                        (i as u64 + 1) * 0x9E3779B97F4A7C15
                            ^ (j as u64 + 1) * 0xBF58476D1CE4E5B9);
                    norm([rng.range(-1.0, 1.0), rng.range(-1.0, 1.0),
                          rng.range(-1.0, 1.0)])
                };
                let push = cell - dist;
                corr[i] = sub(corr[i],
                              scale(dir, push * wi / wsum));
                corr[j] = add(corr[j],
                              scale(dir, push * wj / wsum));
                cnt[i] += 1;
                cnt[j] += 1;
            }
            for i in 0..pos.len() {
                if cnt[i] > 0 && !pinned[i] {
                    let delta = scale(corr[i],
                                      1.0 / cnt[i] as f64);
                    pos[i] = add(pos[i], delta);
                    prev[i] = add(prev[i], scale(delta, 0.85));
                }
            }
        }
    }
}

/// Bake frame vertex menjadi shape key per frame pada objek `name`.
/// Mesh objek harus sudah sama topologinya dengan frame-frame ini;
/// basis = vertex mesh saat ini. Nilai shape key di-crossfade linear
/// antar frame sehingga interpolasi vertex mulus.
pub fn bake_vertex_frames(scene: &mut Scene, name: &str,
                          frames: &[Vec<V3>], f0: f64) {
    let basis = match scene.get(name) {
        Some(o) => o.mesh.vertices.clone(),
        None => return,
    };
    scene.anim.shape_keys.retain(|s| s.object != name);
    let mut set = ShapeKeySet { object: name.to_string(), basis,
                                keys: vec![], values: vec![] };
    for (i, fr) in frames.iter().enumerate() {
        set.keys.push((format!("sim{:04}", i), fr.clone()));
    }
    scene.anim.shape_keys.push(set);
    for i in 0..frames.len() {
        let ch = format!("shapekey:sim{:04}", i);
        if i > 0 {
            scene.anim.set_key(name, &ch, f0 + (i - 1) as f64,
                               vec![0.0], Ease::Linear);
        }
        scene.anim.set_key(name, &ch, f0 + i as f64,
                           vec![1.0], Ease::Linear);
        if i + 1 < frames.len() {
            scene.anim.set_key(name, &ch, f0 + (i + 1) as f64,
                               vec![0.0], Ease::Linear);
        }
    }
    if !frames.is_empty() {
        scene.anim.frame_start = scene.anim.frame_start.min(f0);
        scene.anim.frame_end = scene.anim.frame_end
            .max(f0 + (frames.len() - 1) as f64);
    }
}

// ------------------------------------------------------------ sculpt

/// Brush sculpt. `center` titik sikat di permukaan (koordinat dunia),
/// `radius` jangkauan, `strength` kekuatan (satuan dunia untuk
/// draw/clay/inflate/grab; 0..1 untuk smooth/pinch/flatten).
/// `dir` arah eksplisit (grab/draw); tanpa dir dipakai normal rata-rata
/// vertex dalam radius. Mesh harus cukup rapat (subdivide dulu) —
/// brush hanya menggerakkan vertex yang ada, tidak menambah topologi.
pub fn sculpt(mesh: &mut Mesh, brush: &str, center: V3, radius: f64,
              strength: f64, dir: Option<V3>) -> Result<usize, String> {
    let normals = mesh.vertex_normals();
    let mut avg_n = [0.0; 3];
    let mut touched = 0usize;
    for (i, v) in mesh.vertices.iter().enumerate() {
        if len(sub(*v, center)) < radius {
            avg_n = add(avg_n, normals[i]);
            touched += 1;
        }
    }
    if touched == 0 {
        return Err(format!(
            "sculpt: tidak ada vertex dalam radius {} dari titik sikat \
             (mesh kurang rapat? subdivide dulu / radius lebih besar)",
            radius));
    }
    let n = norm(avg_n);
    let d = dir.map(norm).unwrap_or(n);
    let orig = mesh.vertices.clone();
    // Tetangga untuk smooth.
    let neighbors: Vec<Vec<u32>> = if brush == "smooth" {
        let mut nb = vec![Vec::new(); mesh.vertices.len()];
        for f in &mesh.faces {
            for i in 0..3 {
                let (a, b) = (f[i] as usize, f[(i + 1) % 3] as usize);
                if !nb[a].contains(&(b as u32)) { nb[a].push(b as u32); }
                if !nb[b].contains(&(a as u32)) { nb[b].push(a as u32); }
            }
        }
        nb
    } else { Vec::new() };

    for i in 0..mesh.vertices.len() {
        let v = orig[i];
        let dist = len(sub(v, center));
        let w = falloff(dist, radius);
        if w == 0.0 { continue; }
        mesh.vertices[i] = match brush {
            // Tarik keluar sepanjang normal/arah.
            "draw" => add(v, scale(d, strength * w)),
            // Seperti draw tapi dibatasi bidang clay: vertex di bawah
            // bidang (center + n*strength) diangkat ke bidang itu.
            "clay" => {
                let plane_p = add(center, scale(n, strength));
                let h = dot(sub(v, plane_p), n);
                if h < 0.0 { add(v, scale(n, -h * w)) } else { v }
            }
            // Ratakan ke bidang singgung di center.
            "flatten" => {
                let h = dot(sub(v, center), n);
                add(v, scale(n, -h * strength.clamp(0.0, 1.0) * w))
            }
            // Kembangkan sepanjang normal vertex sendiri.
            "inflate" => add(v, scale(normals[i], strength * w)),
            // Cubit menuju titik sikat.
            "pinch" => lerp(v, center, strength.clamp(0.0, 1.0) * w),
            // Seret searah dir.
            "grab" => add(v, scale(d, strength * w)),
            // Haluskan: rata-rata tetangga (Laplacian).
            "smooth" => {
                if neighbors[i].is_empty() { v } else {
                    let mut acc = [0.0; 3];
                    for &j in &neighbors[i] {
                        acc = add(acc, orig[j as usize]);
                    }
                    let avg = scale(acc, 1.0 / neighbors[i].len() as f64);
                    lerp(v, avg, strength.clamp(0.0, 1.0) * w)
                }
            }
            other => return Err(format!(
                "brush '{}' tidak dikenal (draw|clay|smooth|flatten|inflate|pinch|grab)",
                other)),
        };
    }
    Ok(touched)
}

// ------------------------------------------------------- remesh voxel

/// Remesh voxel: voxelisasi mesh (uji di-dalam via ray parity),
/// lalu permukaan baru dengan marching tetrahedra pada medan
/// okupansi terhaluskan. Hasil manifold tertutup; detail lebih
/// kecil dari `voxel` hilang (jujur: ini remesh kasar, bukan
/// rekonstruksi presisi). UV/warna cat hilang.
pub fn remesh_voxel(mesh: &Mesh, voxel: f64) -> Result<Mesh, String> {
    if voxel <= 0.0 { return Err("remesh: ukuran voxel harus > 0".into()); }
    if mesh.faces.is_empty() { return Err("remesh: mesh kosong".into()); }
    let (lo, hi) = mesh.bbox();
    let pad = voxel * 1.5;
    let origin = [lo[0] - pad, lo[1] - pad, lo[2] - pad];
    let dims: [usize; 3] = [0, 1, 2].map(|i| {
        (((hi[i] - lo[i]) + 2.0 * pad) / voxel).ceil() as usize + 1
    });
    if dims.iter().any(|d| *d > 160) || dims.iter().product::<usize>() > 2_000_000 {
        return Err(format!(
            "remesh: grid {:?} terlalu besar untuk voxel {}; pakai voxel lebih besar",
            dims, voxel));
    }
    let node = |i: usize, j: usize, k: usize| -> V3 {
        [origin[0] + i as f64 * voxel,
         origin[1] + j as f64 * voxel,
         origin[2] + k as f64 * voxel]
    };
    // Medan okupansi: 1 di dalam, 0 di luar. Per baris (y,z) satu
    // ray +X: kumpulkan perpotongan segitiga, isi interval ganjil.
    let mut field = vec![0.0f64; dims[0] * dims[1] * dims[2]];
    let idx = |i: usize, j: usize, k: usize| (k * dims[1] + j) * dims[0] + i;
    for k in 0..dims[2] {
        for j in 0..dims[1] {
            let p0 = node(0, j, k);
            let mut hits: Vec<f64> = Vec::new();
            for f in &mesh.faces {
                let (a, b, c) = (mesh.vertices[f[0] as usize],
                                 mesh.vertices[f[1] as usize],
                                 mesh.vertices[f[2] as usize]);
                // Ray (p0, +X) vs segitiga (Möller–Trumbore).
                let e1 = sub(b, a);
                let e2 = sub(c, a);
                let dir = [1.0, 0.0, 0.0];
                let pv = cross(dir, e2);
                let det = dot(e1, pv);
                if det.abs() < 1e-12 { continue; }
                let inv = 1.0 / det;
                let tv = sub(p0, a);
                let u = dot(tv, pv) * inv;
                if !(0.0..=1.0).contains(&u) { continue; }
                let qv = cross(tv, e1);
                let v = dot(dir, qv) * inv;
                if v < 0.0 || u + v > 1.0 { continue; }
                let t = dot(e2, qv) * inv;
                if t > 0.0 { hits.push(p0[0] + t); }
            }
            hits.sort_by(|a, b| a.partial_cmp(b).unwrap());
            // Buang duplikat (edge bersama dua segitiga).
            hits.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
            for i in 0..dims[0] {
                let x = node(i, j, k)[0];
                let crossings = hits.iter().filter(|h| **h > x).count();
                if crossings % 2 == 1 {
                    field[idx(i, j, k)] = 1.0;
                }
            }
        }
    }
    // Haluskan medan sekali (rata-rata 6 tetangga) supaya permukaan
    // marching tidak terlalu bergerigi.
    let src = field.clone();
    for k in 0..dims[2] { for j in 0..dims[1] { for i in 0..dims[0] {
        let mut sum = src[idx(i, j, k)] * 2.0;
        let mut cnt = 2.0;
        for (di, dj, dk) in [(1i32,0,0),(-1,0,0),(0,1,0),(0,-1,0),(0,0,1),(0,0,-1)] {
            let (ni, nj, nk) = (i as i32 + di, j as i32 + dj, k as i32 + dk);
            if ni >= 0 && nj >= 0 && nk >= 0
                && (ni as usize) < dims[0] && (nj as usize) < dims[1]
                && (nk as usize) < dims[2] {
                sum += src[idx(ni as usize, nj as usize, nk as usize)];
                cnt += 1.0;
            }
        }
        field[idx(i, j, k)] = sum / cnt;
    }}}

    let mut out = marching_tetrahedra(origin, voxel, dims, &field, 0.5,
                                      "remesh").mesh;
    // Las vertex yang (hampir) berimpit: titik iso tepat di node grid
    // menghasilkan vertex duplikat dari edge berbeda -> edge terbuka.
    weld_close(&mut out, voxel * 0.02);
    out.compact();
    if out.faces.is_empty() {
        return Err("remesh: hasil kosong (voxel terlalu besar?)".into());
    }
    if out.volume() < 0.0 { out.flip(); }
    Ok(out)
}


/// Hasil marching tetrahedra: mesh + untuk tiap vertex, pasangan
/// indeks node grid (edge) tempat vertex itu lahir. Pasangan edge
/// ini yang memungkinkan permukaan fluid memakai topologi tetap
/// antar frame (vertex digeser mengikuti perpotongan iso di edge
/// grid yang sama) sehingga tetap bisa di-bake sebagai shape key.
struct MarchingResult {
    mesh: Mesh,
    edge_keys: Vec<(usize, usize)>,
}

fn grid_node(origin: V3, cell: f64, i: usize, j: usize, k: usize) -> V3 {
    [origin[0] + i as f64 * cell,
     origin[1] + j as f64 * cell,
     origin[2] + k as f64 * cell]
}

/// Marching tetrahedra pada medan skalar di node grid reguler
/// (6 tetrahedra per kubus mengelilingi diagonal 000-111).
/// Vertex di edge grid di-cache supaya permukaan las (manifold
/// tertutup bila medan di batas grid di bawah iso).
fn marching_tetrahedra(origin: V3, cell: f64, dims: [usize; 3],
                       field: &[f64], iso: f64, name: &str)
    -> MarchingResult {
    let idx = |i: usize, j: usize, k: usize| (k * dims[1] + j) * dims[0] + i;
    let mut out = Mesh::new(name);
    let mut edge_keys: Vec<(usize, usize)> = Vec::new();
    let mut cache: HashMap<(usize, usize), u32> = HashMap::new();
    // 6 tetrahedra per kubus mengelilingi diagonal 000-111.
    let tets: [[(usize, usize, usize); 4]; 6] = [
        [(0,0,0),(1,0,0),(1,1,0),(1,1,1)],
        [(0,0,0),(1,1,0),(0,1,0),(1,1,1)],
        [(0,0,0),(0,1,0),(0,1,1),(1,1,1)],
        [(0,0,0),(0,1,1),(0,0,1),(1,1,1)],
        [(0,0,0),(0,0,1),(1,0,1),(1,1,1)],
        [(0,0,0),(1,0,1),(1,0,0),(1,1,1)],
    ];
    for k in 0..dims[2].saturating_sub(1) {
    for j in 0..dims[1].saturating_sub(1) {
    for i in 0..dims[0].saturating_sub(1) {
        for tet in &tets {
            let c: [(usize, usize, usize); 4] =
                tet.map(|o| (i + o.0, j + o.1, k + o.2));
            let val: [f64; 4] =
                c.map(|p| field[idx(p.0, p.1, p.2)]);
            let inside: Vec<usize> =
                (0..4).filter(|&n| val[n] > iso).collect();
            let outside: Vec<usize> =
                (0..4).filter(|&n| val[n] <= iso).collect();
            if inside.is_empty() || outside.is_empty() { continue; }
            // Vertex perpotongan iso pada edge tet a-b (di-cache
            // per pasangan node grid supaya las antar kubus).
            let ev = |out: &mut Mesh,
                          edge_keys: &mut Vec<(usize, usize)>,
                          cache: &mut HashMap<(usize, usize), u32>,
                          a: usize, b: usize| -> u32 {
                let (ia, ib) = (idx(c[a].0, c[a].1, c[a].2),
                                idx(c[b].0, c[b].1, c[b].2));
                let key = if ia < ib { (ia, ib) } else { (ib, ia) };
                if let Some(&id) = cache.get(&key) { return id; }
                let (pa, pb) = (grid_node(origin, cell, c[a].0, c[a].1, c[a].2),
                                grid_node(origin, cell, c[b].0, c[b].1, c[b].2));
                let (va, vb) = (val[a], val[b]);
                let t = if (vb - va).abs() < 1e-12 { 0.5 }
                        else { ((iso - va) / (vb - va)).clamp(0.0, 1.0) };
                let id = out.push_vert(lerp(pa, pb, t));
                edge_keys.push(key);
                cache.insert(key, id);
                id
            };
            // Orientasi: normal menjauhi sisi dalam.
            let centroid_in = {
                let mut acc = [0.0; 3];
                for &n in &inside {
                    acc = add(acc, grid_node(origin, cell,
                                             c[n].0, c[n].1, c[n].2));
                }
                scale(acc, 1.0 / inside.len() as f64)
            };
            let push_tri = |out: &mut Mesh, tri: [u32; 3]| {
                let (a, b, cc) = (out.vertices[tri[0] as usize],
                                  out.vertices[tri[1] as usize],
                                  out.vertices[tri[2] as usize]);
                let nrm = cross(sub(b, a), sub(cc, a));
                let mid = scale(add(add(a, b), cc), 1.0 / 3.0);
                if dot(nrm, sub(mid, centroid_in)) < 0.0 {
                    out.push_face(tri[0], tri[2], tri[1], 0);
                } else {
                    out.push_face(tri[0], tri[1], tri[2], 0);
                }
            };
            match inside.len() {
                1 => {
                    let a = inside[0];
                    let tri = [ev(&mut out, &mut edge_keys, &mut cache, a, outside[0]),
                               ev(&mut out, &mut edge_keys, &mut cache, a, outside[1]),
                               ev(&mut out, &mut edge_keys, &mut cache, a, outside[2])];
                    push_tri(&mut out, tri);
                }
                3 => {
                    let a = outside[0];
                    let tri = [ev(&mut out, &mut edge_keys, &mut cache, a, inside[0]),
                               ev(&mut out, &mut edge_keys, &mut cache, a, inside[1]),
                               ev(&mut out, &mut edge_keys, &mut cache, a, inside[2])];
                    push_tri(&mut out, tri);
                }
                2 => {
                    let (a, b) = (inside[0], inside[1]);
                    let (d, e) = (outside[0], outside[1]);
                    let p00 = ev(&mut out, &mut edge_keys, &mut cache, a, d);
                    let p01 = ev(&mut out, &mut edge_keys, &mut cache, a, e);
                    let p11 = ev(&mut out, &mut edge_keys, &mut cache, b, e);
                    let p10 = ev(&mut out, &mut edge_keys, &mut cache, b, d);
                    push_tri(&mut out, [p00, p01, p11]);
                    push_tri(&mut out, [p00, p11, p10]);
                }
                _ => {}
            }
        }
    }}}
    MarchingResult { mesh: out, edge_keys }
}

/// Las vertex berjarak < eps, buang face degenerat/duplikat.
fn weld_close(mesh: &mut Mesh, eps: f64) {
    let mut verts: Vec<V3> = Vec::new();
    let mut grid: HashMap<(i64, i64, i64), Vec<u32>> = HashMap::new();
    let mut remap = vec![0u32; mesh.vertices.len()];
    for (i, v) in mesh.vertices.iter().enumerate() {
        let cell = [(v[0] / eps).floor() as i64,
                    (v[1] / eps).floor() as i64,
                    (v[2] / eps).floor() as i64];
        let mut found = None;
        'search: for dx in -1..=1 { for dy in -1..=1 { for dz in -1..=1 {
            if let Some(ids) = grid.get(&(cell[0] + dx, cell[1] + dy,
                                          cell[2] + dz)) {
                for &id in ids {
                    if len(sub(*v, verts[id as usize])) < eps {
                        found = Some(id);
                        break 'search;
                    }
                }
            }
        }}}
        let id = match found {
            Some(id) => id,
            None => {
                verts.push(*v);
                let id = (verts.len() - 1) as u32;
                grid.entry((cell[0], cell[1], cell[2]))
                    .or_default().push(id);
                id
            }
        };
        remap[i] = id;
    }
    let mut seen = std::collections::HashSet::new();
    let mut faces = Vec::new();
    let mut fg = Vec::new();
    for (i, f) in mesh.faces.iter().enumerate() {
        let nf = [remap[f[0] as usize], remap[f[1] as usize],
                  remap[f[2] as usize]];
        if nf[0] == nf[1] || nf[1] == nf[2] || nf[0] == nf[2] { continue; }
        if seen.insert(nf) {
            faces.push(nf);
            fg.push(mesh.face_group[i]);
        }
    }
    mesh.vertices = verts;
    mesh.faces = faces;
    mesh.face_group = fg;
    mesh.uvs.clear();
    mesh.vertex_colors.clear();
    mesh.face_colors.clear();
}

// -------------------------------------------------------- rigid body

pub struct RigidParams {
    pub gravity: f64,
    pub floor: f64,
    pub bounce: f64,
    pub friction: f64,
    pub fps: f64,
}

/// Simulasi rigid body sederhana: tiap objek = bola pembatas
/// (radius = setengah ekstensi terkecil bbox, jadi kotak berhenti
/// tepat di lantai; bola persis). Gravitasi, lantai, tabrakan
/// antar-bola elastis sederhana, restitusi + friction lantai.
/// Mengembalikan posisi centroid per frame per objek.
/// Jujur: tanpa rotasi tumbukan/CCD; bentuk non-bola didekati.
pub fn simulate_rigid(bodies: &[(V3, f64, V3)], frames: usize,
                      p: &RigidParams) -> Vec<Vec<V3>> {
    let n = bodies.len();
    let mut pos: Vec<V3> = bodies.iter().map(|b| b.0).collect();
    let radius: Vec<f64> = bodies.iter().map(|b| b.1).collect();
    let mut vel: Vec<V3> = bodies.iter().map(|b| b.2).collect();
    let dt = 1.0 / p.fps.max(1.0);
    let nsub = 4;
    let h = dt / nsub as f64;
    let mut out = Vec::with_capacity(frames);
    for _ in 0..frames {
        out.push(pos.clone());
        for _ in 0..nsub {
            for i in 0..n {
                vel[i][2] += p.gravity * h;
                pos[i] = add(pos[i], scale(vel[i], h));
                // Lantai.
                if pos[i][2] - radius[i] < p.floor {
                    pos[i][2] = p.floor + radius[i];
                    if vel[i][2] < 0.0 {
                        vel[i][2] = -vel[i][2] * p.bounce;
                        if vel[i][2].abs() < 0.25 { vel[i][2] = 0.0; }
                    }
                    let fr = (1.0 - p.friction * h * 4.0).clamp(0.0, 1.0);
                    vel[i][0] *= fr;
                    vel[i][1] *= fr;
                }
            }
            // Antar bola: pisahkan + tukar komponen kecepatan normal.
            for i in 0..n {
                for j in i + 1..n {
                    let delta = sub(pos[j], pos[i]);
                    let dist = len(delta);
                    let min_d = radius[i] + radius[j];
                    if dist > 1e-9 && dist < min_d {
                        let nrm = scale(delta, 1.0 / dist);
                        let push = (min_d - dist) / 2.0;
                        pos[i] = sub(pos[i], scale(nrm, push));
                        pos[j] = add(pos[j], scale(nrm, push));
                        let rel = dot(sub(vel[j], vel[i]), nrm);
                        if rel < 0.0 {
                            let imp = -(1.0 + p.bounce) * rel / 2.0;
                            vel[i] = sub(vel[i], scale(nrm, imp));
                            vel[j] = add(vel[j], scale(nrm, imp));
                        }
                    }
                }
            }
        }
    }
    out
}

// -------------------------------------------------------------- cloth

/// Mesh grid kain vertikal (x melintang, z ke bawah dari `top`),
/// atau horizontal bila `vertical=false` (x-y, z tetap).
pub fn cloth_mesh(name: &str, w: f64, h: f64, nx: usize, ny: usize,
                  top: V3, vertical: bool) -> Mesh {
    let mut m = Mesh::new(name);
    for j in 0..=ny {
        for i in 0..=nx {
            let u = i as f64 / nx as f64 - 0.5;
            let v = j as f64 / ny as f64;
            let p = if vertical {
                [top[0] + u * w, top[1], top[2] - v * h]
            } else {
                [top[0] + u * w, top[1] + (v - 0.5) * h, top[2]]
            };
            m.push_vert(p);
        }
    }
    let stride = (nx + 1) as u32;
    for j in 0..ny {
        for i in 0..nx {
            let a = (j * (nx + 1) + i) as u32;
            m.push_quad(a, a + 1, a + 1 + stride, a + stride, 0);
        }
    }
    m
}

pub struct ClothParams {
    pub gravity: f64,
    pub wind: V3,
    pub floor: Option<f64>,
    pub sphere: Option<(V3, f64)>,
    pub damping: f64,
    pub fps: f64,
    /// Indeks vertex terpin (tidak bergerak).
    pub pinned: Vec<usize>,
}

/// Cloth Verlet + constraint jarak (struktural + geser), pin,
/// tabrakan lantai & bola, self-collision otomatis (partikel
/// non-tetangga tidak saling menembus kasar saat kain terlipat).
/// Mengembalikan vertex per frame.
pub fn simulate_cloth(mesh: &Mesh, frames: usize,
                      p: &ClothParams) -> Vec<Vec<V3>> {
    simulate_cloth_ex(mesh, frames, p,
                      Some(SelfCollisionParams::auto()))
}

/// Seperti [`simulate_cloth`], dengan opsi self-collision eksplisit
/// (`None` = mati, perilaku lama). Ini titik sambung untuk opsi
/// DSL `cloth ... self-collision <jarak>|off` di `dsl.rs`.
pub fn simulate_cloth_ex(mesh: &Mesh, frames: usize, p: &ClothParams,
                         self_collision: Option<SelfCollisionParams>)
    -> Vec<Vec<V3>> {
    simulate_cloth_opts(mesh, frames, p, &ClothSimOptions {
        self_collision, thickness: 0.0 })
}

/// Opsi cloth perbaikan 4: self-collision + ketebalan sejati
/// selama simulasi (bukan hanya `thicken` saat bake).
///
/// `thickness` adalah tebal penuh kain; vertex mesh diperlakukan
/// sebagai permukaan tengah (mid-surface), jadi:
/// - terhadap lantai/bola, permukaan tengah dijaga berjarak
///   `thickness/2` (kulit kain menyentuh rintangan, bukan
///   menembusnya separuh tebal);
/// - self-collision antar-lapis kain berjarak `thickness`
///   (dua permukaan tengah tidak boleh lebih dekat dari tebal
///   penuh). `thickness > 0` mengaktifkan self-collision
///   walaupun `self_collision` = `None`, dan menaikkan
///   `min_dist` eksplisit/auto bila lebih kecil dari `thickness`.
/// `thickness = 0` = perilaku lama persis.
#[derive(Clone, Copy, Debug)]
pub struct ClothSimOptions {
    pub self_collision: Option<SelfCollisionParams>,
    pub thickness: f64,
}

impl Default for ClothSimOptions {
    fn default() -> Self {
        ClothSimOptions {
            self_collision: Some(SelfCollisionParams::auto()),
            thickness: 0.0,
        }
    }
}

/// Cloth dengan opsi lengkap perbaikan 4 (lihat
/// [`ClothSimOptions`]). Titik sambung DSL yang disarankan:
/// `cloth ... thickness <t>` ->
/// `simulate_cloth_opts(.., &ClothSimOptions { thickness: t, .. })`.
pub fn simulate_cloth_opts(mesh: &Mesh, frames: usize, p: &ClothParams,
                           opts: &ClothSimOptions) -> Vec<Vec<V3>> {
    let thickness = if opts.thickness.is_finite() {
        opts.thickness.max(0.0)
    } else { 0.0 };
    let half = thickness * 0.5;
    let self_collision = if thickness > 0.0 {
        let base = opts.self_collision
            .unwrap_or_else(SelfCollisionParams::auto);
        Some(SelfCollisionParams {
            // min_dist 0 = auto; lantai `thickness` diterapkan
            // setelah constraint diketahui (di bawah), supaya
            // nilai auto yang lebih besar tetap menang.
            min_dist: base.min_dist,
            iterations: base.iterations.max(2),
        })
    } else {
        opts.self_collision
    };
    let n = mesh.vertices.len();
    let mut pos = mesh.vertices.clone();
    let mut prev = pos.clone();
    let pinned: Vec<bool> = (0..n).map(|i| p.pinned.contains(&i)).collect();
    // Constraint dari edge unik mesh.
    let mut cons: Vec<(usize, usize, f64)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for f in &mesh.faces {
        for i in 0..3 {
            let (a, b) = (f[i] as usize, f[(i + 1) % 3] as usize);
            let key = (a.min(b), a.max(b));
            if seen.insert(key) {
                cons.push((a, b, len(sub(pos[a], pos[b]))));
            }
        }
    }
    let collider = self_collision.and_then(|mut sc| {
        if thickness > 0.0 {
            // Jarak antar-lapis = max(min_dist diminta/auto,
            // thickness): dua permukaan tengah kain tebal
            // `thickness` tidak boleh lebih dekat dari itu.
            let diminta = if sc.min_dist > 0.0 {
                sc.min_dist
            } else if cons.is_empty() {
                0.0
            } else {
                let mut lens: Vec<f64> =
                    cons.iter().map(|c| c.2).collect();
                lens.sort_by(|a, b| a.partial_cmp(b).unwrap());
                0.65 * lens[lens.len() / 2]
            };
            sc.min_dist = diminta.max(thickness);
        }
        SelfCollider::new(n, &cons, &sc)
    });
    let dt = 1.0 / p.fps.max(1.0);
    let nsub = 2;
    let h = dt / nsub as f64;
    let accel = add([0.0, 0.0, p.gravity], p.wind);
    let mut out = Vec::with_capacity(frames);
    for _ in 0..frames {
        out.push(pos.clone());
        for _ in 0..nsub {
            for i in 0..n {
                if pinned[i] { continue; }
                let vel = scale(sub(pos[i], prev[i]), 1.0 - p.damping);
                prev[i] = pos[i];
                pos[i] = add(add(pos[i], vel), scale(accel, h * h));
            }
            for it in 0..12 {
                for &(a, b, rest) in &cons {
                    let delta = sub(pos[b], pos[a]);
                    let dist = len(delta).max(1e-12);
                    let diff = (dist - rest) / dist;
                    let (wa, wb) = (if pinned[a] { 0.0 } else { 1.0 },
                                    if pinned[b] { 0.0 } else { 1.0 });
                    let wsum = wa + wb;
                    if wsum == 0.0 { continue; }
                    pos[a] = add(pos[a], scale(delta, diff * wa / wsum));
                    pos[b] = sub(pos[b], scale(delta, diff * wb / wsum));
                }
                // Self-collision tiap 3 iterasi (cukup untuk lipatan
                // kasar, hemat spatial hash), sebelum clamp
                // lantai/bola supaya clamp tetap yang terakhir.
                if it % 3 == 2 {
                    if let Some(c) = &collider {
                        c.resolve(&mut pos, &pinned, &mut prev);
                    }
                }
                for i in 0..n {
                    if pinned[i] { continue; }
                    // Offset ketebalan: permukaan tengah berhenti
                    // `half` di atas lantai / di luar bola, jadi
                    // kulit kain (mid-surface +/- half) tepat
                    // menyentuh rintangan. half=0 = perilaku lama.
                    if let Some(fl) = p.floor {
                        if pos[i][2] < fl + half {
                            pos[i][2] = fl + half;
                        }
                    }
                    if let Some((c, r)) = p.sphere {
                        let d = sub(pos[i], c);
                        let dist = len(d);
                        if dist < r + half {
                            pos[i] = if dist > 1e-12 {
                                add(c, scale(d, (r + half) / dist))
                            } else {
                                // Tepat di pusat bola: dorong ke atas.
                                add(c, [0.0, 0.0, r + half])
                            };
                        }
                    }
                }
            }
        }
    }
    out
}

/// Jalan pintas [`simulate_cloth_opts`] dengan self-collision
/// auto + ketebalan `thickness` (lihat [`ClothSimOptions`]).
pub fn simulate_cloth_thick(mesh: &Mesh, frames: usize,
                            p: &ClothParams, thickness: f64)
    -> Vec<Vec<V3>> {
    simulate_cloth_opts(mesh, frames, p, &ClothSimOptions {
        self_collision: Some(SelfCollisionParams::auto()),
        thickness,
    })
}

// ---------------------------------------------------------- soft body

pub struct SoftParams {
    pub gravity: f64,
    pub floor: f64,
    pub bounce: f64,
    /// Kekakuan pegas edge 0..1 (fraksi koreksi per iterasi).
    pub stiffness: f64,
    /// Tekanan volume: gaya keluar sebanding kekurangan volume.
    pub pressure: f64,
    pub fps: f64,
}

/// Soft body massa-pegas: vertex + pegas edge mesh + tekanan volume
/// (menjaga volume awal), tabrakan lantai, self-collision otomatis
/// (sisi berlawanan tidak saling menembus saat badan tertekan
/// pipih/terlipat). Vertex per frame.
pub fn simulate_soft(mesh: &Mesh, frames: usize,
                     p: &SoftParams) -> Vec<Vec<V3>> {
    simulate_soft_ex(mesh, frames, p,
                     Some(SelfCollisionParams::auto()))
}

/// Seperti [`simulate_soft`], dengan opsi self-collision eksplisit
/// (`None` = mati, perilaku lama). Titik sambung untuk opsi DSL
/// `softbody ... self-collision <jarak>|off` di `dsl.rs`.
pub fn simulate_soft_ex(mesh: &Mesh, frames: usize, p: &SoftParams,
                        self_collision: Option<SelfCollisionParams>)
    -> Vec<Vec<V3>> {
    let n = mesh.vertices.len();
    let mut pos = mesh.vertices.clone();
    let mut prev = pos.clone();
    let rest_volume = mesh.volume().abs().max(1e-9);
    let mut cons: Vec<(usize, usize, f64)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for f in &mesh.faces {
        for i in 0..3 {
            let (a, b) = (f[i] as usize, f[(i + 1) % 3] as usize);
            if seen.insert((a.min(b), a.max(b))) {
                cons.push((a, b, len(sub(pos[a], pos[b]))));
            }
        }
    }
    let collider = self_collision
        .and_then(|sc| SelfCollider::new(n, &cons, &sc));
    let unpinned = vec![false; n];
    let dt = 1.0 / p.fps.max(1.0);
    let nsub = 2;
    let h = dt / nsub as f64;
    let mut out = Vec::with_capacity(frames);
    let mut tmp = mesh.clone();
    for _ in 0..frames {
        out.push(pos.clone());
        for _ in 0..nsub {
            // Tekanan: dorong vertex keluar sepanjang normal bila
            // volume menyusut di bawah volume awal.
            tmp.vertices.copy_from_slice(&pos);
            let vol = tmp.volume().abs();
            let normals = tmp.vertex_normals();
            let press = p.pressure * (rest_volume - vol) / rest_volume;
            for i in 0..n {
                let vel = scale(sub(pos[i], prev[i]), 0.995);
                prev[i] = pos[i];
                let acc = add([0.0, 0.0, p.gravity],
                              scale(normals[i], press));
                pos[i] = add(add(pos[i], vel), scale(acc, h * h));
            }
            for it in 0..8 {
                for &(a, b, rest) in &cons {
                    let delta = sub(pos[b], pos[a]);
                    let dist = len(delta).max(1e-12);
                    let diff = (dist - rest) / dist * 0.5
                        * p.stiffness.clamp(0.0, 1.0);
                    pos[a] = add(pos[a], scale(delta, diff));
                    pos[b] = sub(pos[b], scale(delta, diff));
                }
                // Self-collision tiap 2 iterasi, sebelum clamp lantai.
                if it % 2 == 1 {
                    if let Some(c) = &collider {
                        c.resolve(&mut pos, &unpinned, &mut prev);
                    }
                }
                for i in 0..n {
                    if pos[i][2] < p.floor {
                        pos[i][2] = p.floor;
                        // Pantulan sederhana: cerminkan kecepatan z.
                        let vz = (pos[i][2] - prev[i][2]) / h;
                        if vz < 0.0 {
                            prev[i][2] = pos[i][2] + vz * p.bounce * h;
                        }
                    }
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------- particles

/// Mesh partikel: oktahedron kecil per partikel (manifold tertutup
/// per partikel), posisi awal = `centers`.
pub fn particle_mesh(name: &str, centers: &[V3], radius: f64) -> Mesh {
    let mut m = Mesh::new(name);
    for c in centers {
        let base = m.vertices.len() as u32;
        for d in [[radius,0.0,0.0],[-radius,0.0,0.0],[0.0,radius,0.0],
                  [0.0,-radius,0.0],[0.0,0.0,radius],[0.0,0.0,-radius]] {
            m.push_vert(add(*c, d));
        }
        // 8 face oktahedron (winding keluar).
        for tri in [[4,0,2],[4,2,1],[4,1,3],[4,3,0],
                    [5,2,0],[5,1,2],[5,3,1],[5,0,3]] {
            m.push_face(base + tri[0], base + tri[1], base + tri[2], 0);
        }
    }
    m
}

/// Vertex frame partikel dari pusat-pusatnya (partikel mati =
/// runtuh ke titik, tidak terlihat).
pub fn particle_frame(centers: &[V3], alive: &[bool], radius: f64)
    -> Vec<V3> {
    let mut verts = Vec::with_capacity(centers.len() * 6);
    for (i, c) in centers.iter().enumerate() {
        let r = if alive.get(i).copied().unwrap_or(true) { radius }
                else { 0.0 };
        for d in [[r,0.0,0.0],[-r,0.0,0.0],[0.0,r,0.0],
                  [0.0,-r,0.0],[0.0,0.0,r],[0.0,0.0,-r]] {
            verts.push(add(*c, d));
        }
    }
    verts
}

pub struct ParticleParams {
    pub count: usize,
    pub origin: V3,
    pub velocity: V3,
    pub spread: f64,
    pub gravity: f64,
    pub life: f64,
    pub floor: Option<f64>,
    pub bounce: f64,
    pub fps: f64,
    pub seed: u64,
    /// Frame emisi tersebar: partikel i lahir di frame
    /// i * emit_span / count. 0 = semua sekaligus.
    pub emit_span: f64,
}

/// Particle system balistik: emisi, gravitasi, umur, pantulan lantai.
/// Mengembalikan (pusat per frame, hidup per frame).
pub fn simulate_particles(frames: usize, p: &ParticleParams)
    -> (Vec<Vec<V3>>, Vec<Vec<bool>>) {
    let mut rng = Rng::new(p.seed);
    let mut pos = vec![p.origin; p.count];
    let mut vel: Vec<V3> = (0..p.count).map(|_| {
        add(p.velocity, [rng.range(-p.spread, p.spread),
                         rng.range(-p.spread, p.spread),
                         rng.range(-p.spread, p.spread)])
    }).collect();
    let birth: Vec<f64> = (0..p.count).map(|i| {
        if p.count > 1 { p.emit_span * i as f64 / (p.count - 1) as f64 }
        else { 0.0 }
    }).collect();
    let dt = 1.0 / p.fps.max(1.0);
    let mut out_pos = Vec::with_capacity(frames);
    let mut out_alive = Vec::with_capacity(frames);
    for f in 0..frames {
        let t = f as f64 * dt;
        let alive: Vec<bool> = (0..p.count)
            .map(|i| f as f64 >= birth[i] && t - birth[i] * dt < p.life)
            .collect();
        out_pos.push(pos.clone());
        out_alive.push(alive);
        for i in 0..p.count {
            if (f as f64) < birth[i] { continue; }
            vel[i][2] += p.gravity * dt;
            pos[i] = add(pos[i], scale(vel[i], dt));
            if let Some(fl) = p.floor {
                if pos[i][2] < fl {
                    pos[i][2] = fl;
                    vel[i][2] = -vel[i][2] * p.bounce;
                    vel[i][0] *= 0.8;
                    vel[i][1] *= 0.8;
                }
            }
        }
    }
    (out_pos, out_alive)
}

// -------------------------------------------------------------- fluid

pub struct FluidParams {
    pub count: usize,
    /// Kotak awal partikel (pusat, ukuran): blok air / dam.
    pub origin: V3,
    pub size: V3,
    pub gravity: f64,
    pub floor: f64,
    /// Batas dinding x/y (setengah lebar domain dari origin x/y).
    pub bounds: [f64; 2],
    pub viscosity: f64,
    pub fps: f64,
    pub seed: u64,
}

/// Spacing partikel fluid dari volume blok awal / count.
pub fn fluid_spacing(p: &FluidParams) -> f64 {
    let vol = (p.size[0] * p.size[1] * p.size[2]).max(1e-9);
    (vol / p.count.max(1) as f64).cbrt()
}

/// Posisi awal partikel fluid: grid di kotak awal (+ jitter
/// kecil deterministik dari `seed`). Dipakai bersama SPH dan
/// FLIP/PIC supaya keduanya mulai dari blok yang sama persis.
/// Mengembalikan (posisi, spacing).
pub fn fluid_initial_particles(p: &FluidParams) -> (Vec<V3>, f64) {
    let mut rng = Rng::new(p.seed);
    let spacing = fluid_spacing(p);
    let mut pos: Vec<V3> = Vec::new();
    let nx = (p.size[0] / spacing).floor().max(1.0) as usize;
    let ny = (p.size[1] / spacing).floor().max(1.0) as usize;
    'fill: for k in 0..100 {
        for j in 0..ny {
            for i in 0..nx {
                if pos.len() >= p.count { break 'fill; }
                pos.push([
                    p.origin[0] - p.size[0] / 2.0 + (i as f64 + 0.5) * spacing
                        + rng.range(-0.01, 0.01) * spacing,
                    p.origin[1] - p.size[1] / 2.0 + (j as f64 + 0.5) * spacing
                        + rng.range(-0.01, 0.01) * spacing,
                    p.origin[2] - p.size[2] / 2.0 + (k as f64 + 0.5) * spacing,
                ]);
            }
        }
    }
    (pos, spacing)
}

/// Fluid SPH skala kecil (kernel poly6/spiky sederhana, tekanan
/// dari densitas, viskositas, dinding+lantai). Mengembalikan pusat
/// partikel per frame. Untuk mesh permukaan halus (bukan bola per
/// partikel) pakai [`simulate_fluid_surface`].
///
/// Penilaian jujur SPH ini (alasan mode FLIP/PIC ditambah di
/// perbaikan 4): O(n^2) tanpa spatial hash di jalur ini, tekanan
/// hanya positif (`max(rho/rho0-1, 0)`, tanpa tegangan/kohesi),
/// `rho0` dikalibrasi ulang tiap substep dari persentil densitas
/// saat itu sehingga kompresi absolut tersamarkan, tidak ada
/// XSPH, dan yang paling menjaga volume justru koreksi posisi
/// anti-tumpang-tindih gaya PBD + clamp dinding — bukan
/// inkompresibilitas sungguhan. Mode [`FluidMode::Flip`] memakai
/// proyeksi tekanan Poisson di grid MAC untuk itu.
pub fn simulate_fluid(frames: usize, p: &FluidParams) -> Vec<Vec<V3>> {
    let (mut pos, spacing) = fluid_initial_particles(p);
    let n = pos.len();
    let h = spacing * 1.8; // radius kernel
    let rest_density = 1.0 / (spacing * spacing * spacing);
    let stiffness = 60.0;
    let mut vel = vec![[0.0; 3]; n];
    let dt = 1.0 / p.fps.max(1.0);
    let nsub = 4;
    let sh = dt / nsub as f64;
    let mut out = Vec::with_capacity(frames);
    for _ in 0..frames {
        out.push(pos.clone());
        for _ in 0..nsub {
            // Densitas (kernel poly6 ternormalisasi kasar).
            let mut density = vec![0.0; n];
            for i in 0..n {
                let mut rho = 0.0;
                for j in 0..n {
                    let d2 = dot(sub(pos[i], pos[j]), sub(pos[i], pos[j]));
                    if d2 < h * h {
                        let t = 1.0 - d2 / (h * h);
                        rho += t * t * t;
                    }
                }
                density[i] = rho;
            }
            // Kalibrasi: densitas grid diam ~ nilai tengah; pakai
            // rasio terhadap densitas awal partikel interior.
            let rho0 = {
                let mut sorted = density.clone();
                sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
                sorted[(n as f64 * 0.75) as usize].max(1e-9)
            };
            let _ = rest_density;
            let pressure: Vec<f64> = density.iter()
                .map(|r| stiffness * (r / rho0 - 1.0).max(0.0))
                .collect();
            let mut acc = vec![[0.0, 0.0, p.gravity]; n];
            for i in 0..n {
                for j in 0..n {
                    if i == j { continue; }
                    let delta = sub(pos[i], pos[j]);
                    let dist = len(delta);
                    if dist < h && dist > 1e-9 {
                        let dir = scale(delta, 1.0 / dist);
                        // Gradien spiky: dorong menjauh saat bertekanan.
                        let grad = (h - dist) * (h - dist);
                        let fpress = (pressure[i] + pressure[j]) * 0.5
                            * grad;
                        acc[i] = add(acc[i], scale(dir, fpress * 8.0));
                        // Viskositas: samakan kecepatan tetangga.
                        let lap = h - dist;
                        acc[i] = add(acc[i], scale(
                            sub(vel[j], vel[i]),
                            p.viscosity * lap * 0.5));
                    }
                }
            }
            for i in 0..n {
                vel[i] = add(vel[i], scale(acc[i], sh));
                // Redaman global kecil supaya menetap.
                vel[i] = scale(vel[i], 0.995);
                pos[i] = add(pos[i], scale(vel[i], sh));
                // Lantai + dinding.
                if pos[i][2] < p.floor + spacing * 0.5 {
                    pos[i][2] = p.floor + spacing * 0.5;
                    if vel[i][2] < 0.0 { vel[i][2] *= -0.2; }
                }
            }
            // Koreksi posisi anti-tumpang-tindih (gaya PBD): partikel
            // lebih dekat dari 0,9*spacing didorong berpisah, supaya
            // volume air terjaga dan tidak runtuh jadi satu lapis.
            for _ in 0..2 {
                for i in 0..n {
                    for j in i + 1..n {
                        let delta = sub(pos[j], pos[i]);
                        let dist = len(delta);
                        let min_d = spacing * 0.9;
                        if dist > 1e-9 && dist < min_d {
                            let push = scale(delta,
                                (min_d - dist) / dist * 0.5);
                            pos[i] = sub(pos[i], push);
                            pos[j] = add(pos[j], push);
                        }
                    }
                }
                for i in 0..n {
                if pos[i][2] < p.floor + spacing * 0.5 {
                    pos[i][2] = p.floor + spacing * 0.5;
                }
                for ax in 0..2 {
                    let lo = p.origin[ax] - p.bounds[ax];
                    let hi = p.origin[ax] + p.bounds[ax];
                    if pos[i][ax] < lo + spacing * 0.5 {
                        pos[i][ax] = lo + spacing * 0.5;
                        if vel[i][ax] < 0.0 { vel[i][ax] *= -0.2; }
                    }
                    if pos[i][ax] > hi - spacing * 0.5 {
                        pos[i][ax] = hi - spacing * 0.5;
                        if vel[i][ax] > 0.0 { vel[i][ax] *= -0.2; }
                    }
                }
                }
            }
        }
    }
    out
}

// ------------------------------------------------- fluid permukaan

/// Parameter permukaan fluid halus. Nilai 0 = otomatis dari
/// `spacing` partikel (jarak antar partikel saat diam).
/// - `cell`: ukuran sel grid marching tetrahedra (auto 0,6*spacing;
///   lebih kecil = permukaan lebih halus, vertex lebih banyak).
/// - `radius`: radius kernel densitas (auto 1,8*spacing, sama
///   dengan radius kernel SPH di [`simulate_fluid`]).
/// - `iso`: ambang densitas permukaan (auto: setengah densitas
///   interior teoretis kernel (1-(d/R)^2)^2, yaitu
///   0,478*(radius/spacing)^3 — permukaan di tempat densitas
///   turun ke separuh, volume tertutup ~ volume partikel).
/// - `smooth`: iterasi penghalusan Laplacian vertex permukaan.
#[derive(Clone, Copy, Debug)]
pub struct FluidSurfaceParams {
    pub cell: f64,
    pub radius: f64,
    pub iso: f64,
    pub smooth: usize,
}

impl FluidSurfaceParams {
    pub fn auto(spacing: f64) -> Self {
        FluidSurfaceParams { cell: 0.6 * spacing,
                             radius: 1.8 * spacing,
                             iso: 0.0, smooth: 2 }
    }
    fn resolved(&self, spacing: f64) -> (f64, f64, f64) {
        let cell = if self.cell > 0.0 { self.cell }
                   else { 0.6 * spacing };
        let radius = if self.radius > 0.0 { self.radius }
                     else { 1.8 * spacing };
        let iso = if self.iso > 0.0 { self.iso }
                  else { 0.478 * (radius / spacing).powi(3) };
        (cell, radius, iso)
    }
}

/// Grid untuk medan densitas: bbox semua pusat + pad radius,
/// sel diperbesar bila grid melebihi batas node (jujur: permukaan
/// jadi lebih kasar, bukan gagal).
fn surface_grid(frames: &[Vec<V3>], cell: f64, radius: f64)
    -> (V3, [usize; 3], f64) {
    let (mut lo, mut hi) = ([f64::INFINITY; 3],
                            [f64::NEG_INFINITY; 3]);
    for fr in frames {
        for c in fr {
            for i in 0..3 {
                lo[i] = lo[i].min(c[i]);
                hi[i] = hi[i].max(c[i]);
            }
        }
    }
    let pad = radius * 1.05;
    let origin = [lo[0] - pad, lo[1] - pad, lo[2] - pad];
    let mut cell = cell;
    loop {
        let dims: [usize; 3] = [0, 1, 2].map(|i| {
            (((hi[i] - lo[i]) + 2.0 * pad) / cell).ceil() as usize + 1
        });
        if dims.iter().product::<usize>() <= 500_000
            || dims.iter().all(|d| *d <= 8) {
            return (origin, dims, cell);
        }
        cell *= 1.25;
    }
}

/// Medan densitas partikel di node grid: tiap partikel menyumbang
/// kernel (1-(d/R)^2)^2 ke node dalam radiusnya (splat, bukan
/// query per node — jauh lebih murah untuk ratusan partikel).
fn density_field(centers: &[V3], origin: V3, cell: f64,
                 dims: [usize; 3], radius: f64) -> Vec<f64> {
    let mut field = vec![0.0f64; dims[0] * dims[1] * dims[2]];
    let r2 = radius * radius;
    for c in centers {
        let mut range = [(0usize, 0usize); 3];
        for ax in 0..3 {
            let a = ((c[ax] - radius - origin[ax]) / cell).floor();
            let b = ((c[ax] + radius - origin[ax]) / cell).ceil();
            range[ax] = (a.max(0.0) as usize,
                         (b.max(0.0) as usize).min(dims[ax] - 1));
        }
        for k in range[2].0..=range[2].1 {
            for j in range[1].0..=range[1].1 {
                for i in range[0].0..=range[0].1 {
                    let node = grid_node(origin, cell, i, j, k);
                    let d2 = dot(sub(node, *c), sub(node, *c));
                    if d2 < r2 {
                        let t = 1.0 - d2 / r2;
                        field[(k * dims[1] + j) * dims[0] + i] += t * t;
                    }
                }
            }
        }
    }
    field
}

/// Tetangga vertex dari face (untuk penghalusan Laplacian).
fn vertex_adjacency(mesh: &Mesh) -> Vec<Vec<u32>> {
    let mut adj = vec![Vec::new(); mesh.vertices.len()];
    for f in &mesh.faces {
        for i in 0..3 {
            let (a, b) = (f[i], f[(i + 1) % 3]);
            if !adj[a as usize].contains(&b) {
                adj[a as usize].push(b);
            }
            if !adj[b as usize].contains(&a) {
                adj[b as usize].push(a);
            }
        }
    }
    adj
}

/// Haluskan posisi vertex (Laplacian, lambda 0,35) tanpa mengubah
/// topologi — manifold tetap, gerigi marching tetrahedra berkurang.
fn smooth_positions(pos: &mut [V3], adj: &[Vec<u32>], iterations: usize) {
    for _ in 0..iterations {
        let orig: Vec<V3> = pos.to_vec();
        for i in 0..pos.len() {
            if adj[i].is_empty() { continue; }
            let mut acc = [0.0; 3];
            for &j in &adj[i] { acc = add(acc, orig[j as usize]); }
            let avg = scale(acc, 1.0 / adj[i].len() as f64);
            pos[i] = lerp(orig[i], avg, 0.35);
        }
    }
}

/// Mesh permukaan halus satu frame fluid: marching tetrahedra pada
/// medan densitas partikel (bukan bola/oktahedron per partikel).
/// `spacing` jarak antar partikel saat diam. Hasil manifold
/// tertutup (medan di batas grid nol), volume ~ jumlah partikel
/// x spacing^3. Tetesan terpisah menjadi komponen terpisah.
pub fn fluid_surface_mesh(name: &str, centers: &[V3], spacing: f64)
    -> Result<Mesh, String> {
    fluid_surface_mesh_ex(name, centers, spacing,
                          &FluidSurfaceParams::auto(spacing))
}

/// Seperti [`fluid_surface_mesh`] dengan parameter eksplisit.
pub fn fluid_surface_mesh_ex(name: &str, centers: &[V3], spacing: f64,
                             p: &FluidSurfaceParams)
    -> Result<Mesh, String> {
    if centers.is_empty() {
        return Err("fluid surface: tidak ada partikel".into());
    }
    if spacing <= 0.0 {
        return Err("fluid surface: spacing harus > 0".into());
    }
    let (cell, radius, iso) = p.resolved(spacing);
    let (origin, dims, cell) =
        surface_grid(&[centers.to_vec()], cell, radius);
    let field = density_field(centers, origin, cell, dims, radius);
    let mut mesh = marching_tetrahedra(origin, cell, dims, &field,
                                       iso, name).mesh;
    if mesh.faces.is_empty() {
        return Err("fluid surface: permukaan kosong \
                    (iso terlalu tinggi / partikel terlalu jarang)"
            .into());
    }
    let adj = vertex_adjacency(&mesh);
    smooth_positions(&mut mesh.vertices, &adj, p.smooth);
    if mesh.volume() < 0.0 { mesh.flip(); }
    Ok(mesh)
}

/// Permukaan halus untuk rangkaian frame pusat partikel, siap
/// di-bake sebagai shape key ([`bake_vertex_frames`]): topologi
/// diambil dari frame terakhir (paling menetap), vertex tiap frame
/// digeser mengikuti perpotongan iso pada edge grid yang sama
/// (di-clamp ke ujung edge bila frame itu tidak memotong iso di
/// sana — jujur: frame awal yang bentuknya jauh berbeda dari
/// frame akhir jadi pendekatan kasar, tapi tetap manifold
/// tertutup dan jumlah vertex tetap). Mengembalikan
/// (mesh basis = posisi frame pertama, vertex per frame).
pub fn fluid_surface_frames(name: &str, centers_frames: &[Vec<V3>],
                            spacing: f64, p: &FluidSurfaceParams)
    -> Result<(Mesh, Vec<Vec<V3>>), String> {
    if centers_frames.is_empty()
        || centers_frames.iter().any(|f| f.is_empty()) {
        return Err("fluid surface: frame partikel kosong".into());
    }
    if spacing <= 0.0 {
        return Err("fluid surface: spacing harus > 0".into());
    }
    let (cell, radius, iso) = p.resolved(spacing);
    let (origin, dims, cell) =
        surface_grid(centers_frames, cell, radius);
    let node_pos = |id: usize| -> V3 {
        let i = id % dims[0];
        let j = (id / dims[0]) % dims[1];
        let k = id / (dims[0] * dims[1]);
        grid_node(origin, cell, i, j, k)
    };
    // Topologi referensi dari frame terakhir.
    let last = centers_frames.last().unwrap();
    let field = density_field(last, origin, cell, dims, radius);
    let marching = marching_tetrahedra(origin, cell, dims, &field,
                                       iso, name);
    let mut mesh = marching.mesh;
    if mesh.faces.is_empty() {
        return Err("fluid surface: permukaan frame akhir kosong \
                    (iso terlalu tinggi / partikel terlalu jarang)"
            .into());
    }
    let adj = vertex_adjacency(&mesh);
    let mut frames: Vec<Vec<V3>> = Vec::with_capacity(centers_frames.len());
    for centers in centers_frames {
        let field = density_field(centers, origin, cell, dims, radius);
        let mut pos: Vec<V3> = marching.edge_keys.iter().map(|&(ia, ib)| {
            let (va, vb) = (field[ia], field[ib]);
            let t = if (vb - va).abs() < 1e-12 { 0.5 }
                    else { ((iso - va) / (vb - va)).clamp(0.0, 1.0) };
            lerp(node_pos(ia), node_pos(ib), t)
        }).collect();
        smooth_positions(&mut pos, &adj, p.smooth);
        frames.push(pos);
    }
    // Orientasi winding dari frame referensi (terakhir).
    mesh.vertices = frames.last().unwrap().clone();
    if mesh.volume() < 0.0 { mesh.flip(); }
    mesh.vertices = frames[0].clone();
    Ok((mesh, frames))
}

/// Simulasi fluid SPH + permukaan halus siap bake shape key:
/// gabungan [`simulate_fluid`] dan [`fluid_surface_frames`].
/// Ini titik sambung untuk opsi DSL `fluid ... surface [cell <x>]`
/// di `dsl.rs` (parser di sana; dari file ini hanya API-nya).
/// Spacing diturunkan seperti di dalam `simulate_fluid`.
pub fn simulate_fluid_surface(frames: usize, p: &FluidParams,
                              surf: &FluidSurfaceParams)
    -> Result<(Mesh, Vec<Vec<V3>>), String> {
    if frames == 0 {
        return Err("fluid surface: frames harus >= 1".into());
    }
    let centers = simulate_fluid(frames, p);
    let vol = (p.size[0] * p.size[1] * p.size[2]).max(1e-9);
    let spacing = (vol / p.count.max(1) as f64).cbrt();
    fluid_surface_frames("fluid", &centers, spacing, surf)
}

// ------------------------------------------- perbaikan 4: fluid FLIP/PIC
//
// Mode grid untuk fluid: partikel membawa posisi/kecepatan,
// kecepatan diproyeksikan tak-termampatkan di grid MAC
// (marker-and-cell, kecepatan di muka sel) dengan tekanan
// Poisson iteratif, lalu kecepatan partikel diperbarui blend
// PIC/FLIP. Ini inkompresibilitas sungguhan (divergensi medan
// grid ditekan ke ~0 tiap substep), bukan tekanan densitas SPH.
//
// Keterbatasan jujur: rintangan hanya kotak domain (lantai,
// dinding x/y dari `bounds`, tutup atas domain), tanpa tegangan
// permukaan, tanpa solid mesh, permukaan bebas bertekanan 0
// (Dirichlet), viskositas difusi eksplisit di grid (aproksimasi),
// dan penggerombolan partikel diredam koreksi pisah posisi
// sederhana (bukan reseeding/shifting penuh ala produksi).

/// Mode solver fluid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluidMode {
    /// SPH lama ([`simulate_fluid`]).
    Sph,
    /// FLIP/PIC blend (rasio dari [`FlipParams::flip_ratio`],
    /// default 0,95 = dominan FLIP, sedikit PIC untuk redaman).
    Flip,
    /// PIC murni (rasio FLIP 0): lebih redam/licin, lebih
    /// disipatif (detail pusaran cepat hilang).
    Pic,
}

impl FluidMode {
    pub fn parse(s: &str) -> Option<FluidMode> {
        match s.to_lowercase().as_str() {
            "sph" => Some(FluidMode::Sph),
            "flip" => Some(FluidMode::Flip),
            "pic" => Some(FluidMode::Pic),
            _ => None,
        }
    }
    pub fn name(&self) -> &'static str {
        match self {
            FluidMode::Sph => "sph",
            FluidMode::Flip => "flip",
            FluidMode::Pic => "pic",
        }
    }
}

/// Parameter mode FLIP/PIC. Nilai 0 = otomatis.
#[derive(Clone, Copy, Debug)]
pub struct FlipParams {
    /// Ukuran sel grid target (0 = auto 2x spacing partikel,
    /// ~8 partikel per sel). Sel sebenarnya per sumbu disesuaikan
    /// supaya dinding persis di `bounds`/`floor`.
    pub cell: f64,
    /// Blend FLIP 0..1 (1 = FLIP murni, 0 = PIC murni).
    /// Diabaikan untuk [`FluidMode::Pic`] (dipaksa 0).
    pub flip_ratio: f64,
    /// Batas iterasi conjugate-gradient Poisson per substep.
    pub pressure_iterations: usize,
    /// Substep per frame (0 = auto dari CFL: partikel bergerak
    /// maks ~0,4 sel per substep).
    pub substeps: usize,
    /// Fraksi kecepatan tangensial yang dibuang per substep saat
    /// partikel menyentuh lantai/dinding (gesekan dinding).
    pub wall_friction: f64,
}

impl Default for FlipParams {
    fn default() -> Self {
        FlipParams { cell: 0.0, flip_ratio: 0.95,
                     pressure_iterations: 200, substeps: 0,
                     wall_friction: 0.1 }
    }
}

/// Diagnostik hasil FLIP/PIC (untuk log DSL + tes).
#[derive(Clone, Debug)]
pub struct FlipReport {
    pub particles: usize,
    pub grid_dims: [usize; 3],
    /// Ukuran sel sebenarnya per sumbu.
    pub cell: [f64; 3],
    pub substeps_total: usize,
    pub pressure_iterations_total: usize,
    pub pressure_iterations_max: usize,
    /// |divergensi| maksimum medan grid sesudah proyeksi,
    /// sepanjang simulasi (satuan 1/detik; ~0 = tak termampatkan).
    pub max_divergence_after: f64,
    pub final_mean_speed: f64,
    pub final_max_speed: f64,
}

/// Grid MAC: sel `dims`, kecepatan komponen c di muka sel
/// (offset setengah sel di sumbu lain).
struct MacGrid {
    lo: V3,
    d: [f64; 3],
    dims: [usize; 3],
}

impl MacGrid {
    fn cell_id(&self, i: usize, j: usize, k: usize) -> usize {
        (k * self.dims[1] + j) * self.dims[0] + i
    }
    fn face_dims(&self, comp: usize) -> [usize; 3] {
        let mut fd = self.dims;
        fd[comp] += 1;
        fd
    }
    fn face_id(&self, comp: usize, i: usize, j: usize, k: usize)
        -> usize {
        let fd = self.face_dims(comp);
        (k * fd[1] + j) * fd[0] + i
    }
    fn face_count(&self, comp: usize) -> usize {
        self.face_dims(comp).iter().product()
    }
    /// Koordinat kontinu partikel di lattice muka komponen `comp`
    /// (bilangan bulat = tepat di muka).
    fn face_coords(&self, comp: usize, pos: V3) -> [f64; 3] {
        [0, 1, 2].map(|ax| {
            (pos[ax] - self.lo[ax]) / self.d[ax]
                - if ax == comp { 0.0 } else { 0.5 }
        })
    }
    /// Splat trilinear nilai ke muka-muka sekitar partikel.
    fn splat(&self, comp: usize, field: &mut [f64],
             weight: &mut [f64], pos: V3, value: f64) {
        let fd = self.face_dims(comp);
        let g = self.face_coords(comp, pos);
        let base: [i64; 3] = g.map(|x| x.floor() as i64);
        let frac: [f64; 3] = [0, 1, 2].map(|ax| g[ax] - base[ax] as f64);
        for dz in 0..2 { for dy in 0..2 { for dx in 0..2 {
            let idx = [base[0] + dx, base[1] + dy, base[2] + dz];
            if idx.iter().enumerate()
                .any(|(ax, &v)| v < 0 || v as usize >= fd[ax]) {
                continue;
            }
            let w = [dx, dy, dz].iter().enumerate().map(|(ax, &o)| {
                if o == 0 { 1.0 - frac[ax] } else { frac[ax] }
            }).product::<f64>();
            if w <= 0.0 { continue; }
            let id = self.face_id(comp, idx[0] as usize,
                                  idx[1] as usize, idx[2] as usize);
            field[id] += w * value;
            weight[id] += w;
        }}}
    }
    /// Sampel trilinear medan muka di posisi partikel.
    fn sample(&self, comp: usize, field: &[f64], pos: V3) -> f64 {
        let fd = self.face_dims(comp);
        let g = self.face_coords(comp, pos);
        let mut sum = 0.0;
        let base: [i64; 3] = g.map(|x| x.floor() as i64);
        let frac: [f64; 3] = [0, 1, 2].map(|ax| g[ax] - base[ax] as f64);
        for dz in 0..2 { for dy in 0..2 { for dx in 0..2 {
            let idx = [base[0] + dx, base[1] + dy, base[2] + dz];
            // Di luar lattice: jepit ke muka tepi (nilai dinding).
            let c: [usize; 3] = [0, 1, 2].map(|ax| {
                idx[ax].clamp(0, fd[ax] as i64 - 1) as usize
            });
            let w = [dx, dy, dz].iter().enumerate().map(|(ax, &o)| {
                if o == 0 { 1.0 - frac[ax] } else { frac[ax] }
            }).product::<f64>();
            sum += w * field[self.face_id(comp, c[0], c[1], c[2])];
        }}}
        sum
    }
    /// Muka dinding (tegak lurus sumbu komponen di batas domain).
    fn is_boundary_face(&self, comp: usize, i: usize, j: usize,
                        k: usize) -> bool {
        [i, j, k][comp] == 0 || [i, j, k][comp] == self.dims[comp]
    }
    /// Ekstrapolasi kecepatan ke pita muka tak dikenal di sekitar
    /// muka dikenal (supaya permukaan bebas tidak tersedot oleh
    /// muka bernilai 0). Mengembalikan mask dikenal+pita.
    fn extrapolate(&self, comp: usize, field: &mut [f64],
                   known: &[bool], layers: usize) -> Vec<bool> {
        let fd = self.face_dims(comp);
        let mut mask = known.to_vec();
        for _ in 0..layers {
            let mut fills: Vec<(usize, f64)> = Vec::new();
            for k in 0..fd[2] { for j in 0..fd[1] { for i in 0..fd[0] {
                let id = self.face_id(comp, i, j, k);
                if mask[id] { continue; }
                let (mut sum, mut cnt) = (0.0, 0usize);
                for (di, dj, dk) in [(1i64,0,0),(-1,0,0),(0,1,0),
                                     (0,-1,0),(0,0,1),(0,0,-1)] {
                    let n = [i as i64 + di, j as i64 + dj,
                             k as i64 + dk];
                    if n.iter().enumerate().any(|(ax, &v)| {
                        v < 0 || v as usize >= fd[ax]
                    }) { continue; }
                    let nid = self.face_id(comp, n[0] as usize,
                                           n[1] as usize,
                                           n[2] as usize);
                    if mask[nid] { sum += field[nid]; cnt += 1; }
                }
                if cnt > 0 { fills.push((id, sum / cnt as f64)); }
            }}}
            if fills.is_empty() { break; }
            for (id, v) in fills {
                field[id] = v;
                mask[id] = true;
            }
        }
        mask
    }
}

/// Fluid FLIP/PIC di grid MAC + proyeksi tekanan Poisson
/// (conjugate gradient berpreconditioner Jacobi, permukaan bebas
/// p=0, dinding Neumann + kecepatan muka dinding 0).
/// Mengembalikan (pusat partikel per frame, diagnostik).
/// Jumlah partikel tetap; partikel dijepit di dalam domain
/// (lantai `p.floor`, dinding x/y `origin +/- bounds`, tutup
/// atas domain) dengan offset radius spacing/2 seperti SPH.
pub fn simulate_fluid_flip(frames: usize, p: &FluidParams,
                           fp: &FlipParams)
    -> Result<(Vec<Vec<V3>>, FlipReport), String> {
    simulate_fluid_flip_ratio(frames, p, fp, fp.flip_ratio)
}

fn simulate_fluid_flip_ratio(frames: usize, p: &FluidParams,
                             fp: &FlipParams, flip_ratio: f64)
    -> Result<(Vec<Vec<V3>>, FlipReport), String> {
    if frames == 0 { return Err("fluid flip: frames harus >= 1".into()); }
    if p.count == 0 { return Err("fluid flip: count harus >= 1".into()); }
    if p.size.iter().any(|s| !s.is_finite() || *s <= 0.0) {
        return Err("fluid flip: size harus > 0".into());
    }
    if p.bounds.iter().any(|b| !b.is_finite() || *b <= 0.0) {
        return Err("fluid flip: bounds harus > 0".into());
    }
    if !(0.0..=1.0).contains(&flip_ratio) {
        return Err("fluid flip: flip_ratio harus 0..1".into());
    }
    if fp.cell < 0.0 || (fp.cell > 0.0 && !fp.cell.is_finite()) {
        return Err("fluid flip: cell harus >= 0 (0 = auto)".into());
    }
    let (mut pos, spacing) = fluid_initial_particles(p);
    let radius = spacing * 0.5;
    // Domain: dinding persis bounds, lantai persis floor, tutup
    // atas cukup tinggi untuk cipratan (tapi tetap dinding).
    let lo = [p.origin[0] - p.bounds[0],
              p.origin[1] - p.bounds[1], p.floor];
    let block_top = p.origin[2] + p.size[2] * 0.5;
    let hi = [p.origin[0] + p.bounds[0],
              p.origin[1] + p.bounds[1],
              (block_top + p.bounds[0].max(p.bounds[1]) * 0.5)
                  .max(p.floor + p.size[2] * 1.5)];
    if hi[2] <= lo[2] {
        return Err("fluid flip: domain z kosong (floor di atas blok?)"
            .into());
    }
    let target = if fp.cell > 0.0 { fp.cell } else { spacing * 2.0 };
    let dims: [usize; 3] = [0, 1, 2].map(|ax| {
        (((hi[ax] - lo[ax]) / target).round() as usize).clamp(3, 96)
    });
    if dims.iter().product::<usize>() > 262_144 {
        return Err(format!(
            "fluid flip: grid {:?} terlalu besar; pakai cell lebih besar",
            dims));
    }
    let grid = MacGrid {
        lo,
        d: [0, 1, 2].map(|ax| (hi[ax] - lo[ax]) / dims[ax] as f64),
        dims,
    };
    let clamp_particle = |pos: &mut V3, vel: &mut V3| {
        for ax in 0..3 {
            let (a, b) = (lo[ax] + radius, hi[ax] - radius);
            if pos[ax] < a {
                pos[ax] = a;
                if vel[ax] < 0.0 { vel[ax] = 0.0; }
                // Gesekan dinding: redam kecepatan tangensial.
                let keep = 1.0 - fp.wall_friction.clamp(0.0, 1.0);
                for t in 0..3 { if t != ax { vel[t] *= keep; } }
            } else if pos[ax] > b {
                pos[ax] = b;
                if vel[ax] > 0.0 { vel[ax] = 0.0; }
                let keep = 1.0 - fp.wall_friction.clamp(0.0, 1.0);
                for t in 0..3 { if t != ax { vel[t] *= keep; } }
            }
        }
    };
    let n = pos.len();
    let mut vel = vec![[0.0; 3]; n];
    for i in 0..n { clamp_particle(&mut pos[i], &mut vel[i]); }
    let dt_frame = 1.0 / p.fps.max(1.0);
    let dmin = grid.d.iter().copied().fold(f64::INFINITY, f64::min);
    let ncells = dims.iter().product::<usize>();
    // Tekanan substep sebelumnya (warm start CG).
    let mut prev_pressure = vec![0.0f64; ncells];
    let mut report = FlipReport {
        particles: n, grid_dims: dims, cell: grid.d,
        substeps_total: 0, pressure_iterations_total: 0,
        pressure_iterations_max: 0, max_divergence_after: 0.0,
        final_mean_speed: 0.0, final_max_speed: 0.0,
    };
    let mut out = Vec::with_capacity(frames);
    for _frame in 0..frames {
        out.push(pos.clone());
        // Jumlah substep dari CFL kecepatan saat ini (+ gravitasi
        // selama satu frame), kecuali diminta eksplisit.
        let vmax = vel.iter().map(|v| len(*v))
            .fold(0.0f64, f64::max);
        let nsub = if fp.substeps > 0 {
            fp.substeps.min(64)
        } else {
            let vest = vmax + p.gravity.abs() * dt_frame;
            ((dt_frame * vest / (0.4 * dmin)).ceil() as usize)
                .clamp(1, 24)
        };
        let dt = dt_frame / nsub as f64;
        for _sub in 0..nsub {
            report.substeps_total += 1;
            // --- P2G: splat kecepatan partikel ke muka MAC.
            let mut u: [Vec<f64>; 3] = [0, 1, 2].map(|c| {
                vec![0.0; grid.face_count(c)]
            });
            let mut known: [Vec<bool>; 3] = [0, 1, 2].map(|c| {
                vec![false; grid.face_count(c)]
            });
            for c in 0..3 {
                let mut weight = vec![0.0f64; grid.face_count(c)];
                for i in 0..n {
                    grid.splat(c, &mut u[c], &mut weight, pos[i],
                               vel[i][c]);
                }
                let fd = grid.face_dims(c);
                for k in 0..fd[2] { for j in 0..fd[1] {
                    for i in 0..fd[0] {
                        let id = grid.face_id(c, i, j, k);
                        if weight[id] > 1e-12 {
                            u[c][id] /= weight[id];
                            known[c][id] = true;
                        }
                        if grid.is_boundary_face(c, i, j, k) {
                            u[c][id] = 0.0;
                            known[c][id] = true;
                        }
                    }
                }}
            }
            // Ekstrapolasi ke pita permukaan bebas, simpan u lama
            // (sebelum gaya) untuk delta FLIP.
            let mut band: [Vec<bool>; 3] = [vec![], vec![], vec![]];
            for c in 0..3 {
                band[c] = grid.extrapolate(c, &mut u[c], &known[c], 2);
            }
            let u_old = u.clone();
            // --- Gaya: gravitasi (komponen z) + difusi viskositas
            // eksplisit di pita aktif.
            for id in 0..u[2].len() {
                if band[2][id] { u[2][id] += p.gravity * dt; }
            }
            if p.viscosity > 0.0 {
                let alpha = (p.viscosity * dt / (dmin * dmin))
                    .clamp(0.0, 0.12);
                for c in 0..3 {
                    let fd = grid.face_dims(c);
                    let src = u[c].clone();
                    for k in 0..fd[2] { for j in 0..fd[1] {
                        for i in 0..fd[0] {
                            let id = grid.face_id(c, i, j, k);
                            if !band[c][id]
                                || grid.is_boundary_face(c, i, j, k) {
                                continue;
                            }
                            let mut lap = 0.0;
                            for (di, dj, dk) in
                                [(1i64,0,0),(-1,0,0),(0,1,0),
                                 (0,-1,0),(0,0,1),(0,0,-1)] {
                                let m = [i as i64 + di,
                                         j as i64 + dj,
                                         k as i64 + dk];
                                let nv = if m.iter().enumerate().any(
                                    |(ax, &v)| v < 0
                                        || v as usize >= fd[ax]) {
                                    src[id] // Neumann di tepi lattice
                                } else {
                                    src[grid.face_id(c, m[0] as usize,
                                                     m[1] as usize,
                                                     m[2] as usize)]
                                };
                                lap += nv - src[id];
                            }
                            u[c][id] = src[id] + alpha * lap;
                        }
                    }}
                }
            }
            // Muka dinding tetap 0 sesudah gaya.
            for c in 0..3 {
                let fd = grid.face_dims(c);
                for k in 0..fd[2] { for j in 0..fd[1] {
                    for i in 0..fd[0] {
                        if grid.is_boundary_face(c, i, j, k) {
                            let id = grid.face_id(c, i, j, k);
                            u[c][id] = 0.0;
                        }
                    }
                }}
            }
            // --- Sel fluid dari posisi partikel.
            let mut fluid = vec![false; ncells];
            for q in &pos {
                let c: [usize; 3] = [0, 1, 2].map(|ax| {
                    (((q[ax] - lo[ax]) / grid.d[ax]).floor() as i64)
                        .clamp(0, dims[ax] as i64 - 1) as usize
                });
                fluid[grid.cell_id(c[0], c[1], c[2])] = true;
            }
            // --- Poisson: A p = -div/dt, A = Laplacian negatif
            // diskret (udara p=0, dinding Neumann).
            let mut unknown = vec![usize::MAX; ncells];
            let mut cells: Vec<(usize, usize, usize)> = Vec::new();
            for k in 0..dims[2] { for j in 0..dims[1] {
                for i in 0..dims[0] {
                    let id = grid.cell_id(i, j, k);
                    if fluid[id] {
                        unknown[id] = cells.len();
                        cells.push((i, j, k));
                    }
                }
            }}
            let nu = cells.len();
            let div_of = |u: &[Vec<f64>; 3], i: usize, j: usize,
                          k: usize| -> f64 {
                (u[0][grid.face_id(0, i + 1, j, k)]
                    - u[0][grid.face_id(0, i, j, k)]) / grid.d[0]
                + (u[1][grid.face_id(1, i, j + 1, k)]
                    - u[1][grid.face_id(1, i, j, k)]) / grid.d[1]
                + (u[2][grid.face_id(2, i, j, k + 1)]
                    - u[2][grid.face_id(2, i, j, k)]) / grid.d[2]
            };
            // Tetangga per unknown: (unknown tetangga, 1/d_ax^2);
            // diag menjumlah semua tetangga bukan-dinding.
            let mut diag = vec![0.0f64; nu];
            let mut nbrs: Vec<Vec<(usize, f64)>> = vec![Vec::new(); nu];
            let mut rhs = vec![0.0f64; nu];
            for (ui, &(i, j, k)) in cells.iter().enumerate() {
                rhs[ui] = -div_of(&u, i, j, k) / dt;
                for ax in 0..3 {
                    for sgn in [-1i64, 1] {
                        let mut m = [i as i64, j as i64, k as i64];
                        m[ax] += sgn;
                        if m[ax] < 0 || m[ax] as usize >= dims[ax] {
                            continue; // dinding: Neumann, tanpa suku
                        }
                        let w = 1.0 / (grid.d[ax] * grid.d[ax]);
                        diag[ui] += w;
                        let nid = grid.cell_id(m[0] as usize,
                                               m[1] as usize,
                                               m[2] as usize);
                        if fluid[nid] {
                            nbrs[ui].push((unknown[nid], w));
                        }
                        // Tetangga udara: p=0, hanya masuk diag.
                    }
                }
            }
            let apply_a = |x: &[f64]| -> Vec<f64> {
                (0..nu).map(|ui| {
                    diag[ui] * x[ui]
                        - nbrs[ui].iter()
                            .map(|&(v, w)| w * x[v]).sum::<f64>()
                }).collect()
            };
            // PCG (preconditioner Jacobi), warm start tekanan lama.
            let mut pres: Vec<f64> = cells.iter()
                .map(|&(i, j, k)| prev_pressure[grid.cell_id(i, j, k)])
                .collect();
            let ax0 = apply_a(&pres);
            let mut r: Vec<f64> = rhs.iter().zip(&ax0)
                .map(|(b, a)| b - a).collect();
            let mut z: Vec<f64> = r.iter().zip(&diag)
                .map(|(rv, dv)| rv / dv.max(1e-12)).collect();
            let mut dirv = z.clone();
            let mut rz: f64 = r.iter().zip(&z).map(|(a, b)| a * b).sum();
            let rhs_norm = rhs.iter().map(|b| b * b).sum::<f64>()
                .sqrt().max(1.0);
            let tol = 1e-7 * rhs_norm;
            let mut iters = 0usize;
            while r.iter().map(|v| v * v).sum::<f64>().sqrt() > tol
                && iters < fp.pressure_iterations.max(1) {
                let ad = apply_a(&dirv);
                let dad: f64 = dirv.iter().zip(&ad)
                    .map(|(a, b)| a * b).sum();
                if dad.abs() < 1e-18 { break; }
                let alpha = rz / dad;
                for ui in 0..nu {
                    pres[ui] += alpha * dirv[ui];
                    r[ui] -= alpha * ad[ui];
                }
                iters += 1;
                if r.iter().map(|v| v * v).sum::<f64>().sqrt() <= tol {
                    break;
                }
                for ui in 0..nu { z[ui] = r[ui] / diag[ui].max(1e-12); }
                let rz_new: f64 =
                    r.iter().zip(&z).map(|(a, b)| a * b).sum();
                let beta = rz_new / rz.max(1e-300);
                for ui in 0..nu {
                    dirv[ui] = z[ui] + beta * dirv[ui];
                }
                rz = rz_new;
            }
            report.pressure_iterations_total += iters;
            report.pressure_iterations_max =
                report.pressure_iterations_max.max(iters);
            let mut pressure = vec![0.0f64; ncells];
            for (ui, &(i, j, k)) in cells.iter().enumerate() {
                pressure[grid.cell_id(i, j, k)] = pres[ui];
            }
            prev_pressure = pressure.clone();
            // --- Koreksi gradien tekanan di muka interior yang
            // menyentuh sel fluid.
            for c in 0..3 {
                let fd = grid.face_dims(c);
                for k in 0..fd[2] { for j in 0..fd[1] {
                    for i in 0..fd[0] {
                        if grid.is_boundary_face(c, i, j, k) {
                            continue;
                        }
                        // Sel kiri muka ini dan sel kanan
                        // ([i,j,k] dengan sumbu c = indeks sel kanan).
                        let mut left = [i, j, k];
                        left[c] -= 1;
                        let lid = grid.cell_id(left[0], left[1],
                                               left[2]);
                        let rid = grid.cell_id(i, j, k);
                        if !fluid[lid] && !fluid[rid] { continue; }
                        let id = grid.face_id(c, i, j, k);
                        u[c][id] -= dt / grid.d[c]
                            * (pressure[rid] - pressure[lid]);
                    }
                }}
            }
            // Divergensi sesudah proyeksi (diagnostik jujur).
            for &(i, j, k) in &cells {
                report.max_divergence_after = report
                    .max_divergence_after
                    .max(div_of(&u, i, j, k).abs());
            }
            // Ekstrapolasi u baru ke pita luar muka aktif supaya
            // sampel G2P dekat permukaan tidak membaca 0.
            for c in 0..3 {
                let fd = grid.face_dims(c);
                let mut active = vec![false; grid.face_count(c)];
                for k in 0..fd[2] { for j in 0..fd[1] {
                    for i in 0..fd[0] {
                        let id = grid.face_id(c, i, j, k);
                        if grid.is_boundary_face(c, i, j, k) {
                            active[id] = true;
                            continue;
                        }
                        let mut left = [i, j, k];
                        left[c] -= 1;
                        let lid = grid.cell_id(left[0], left[1],
                                               left[2]);
                        let rid = grid.cell_id(i, j, k);
                        active[id] = fluid[lid] || fluid[rid];
                    }
                }}
                grid.extrapolate(c, &mut u[c], &active, 2);
            }
            // --- G2P blend PIC/FLIP + advect (RK2 untuk posisi).
            let delta: [Vec<f64>; 3] = [0, 1, 2].map(|c| {
                u[c].iter().zip(&u_old[c]).map(|(a, b)| a - b)
                    .collect()
            });
            for i in 0..n {
                let mut v_new = [0.0; 3];
                for c in 0..3 {
                    let v_pic = grid.sample(c, &u[c], pos[i]);
                    let v_flip = vel[i][c]
                        + grid.sample(c, &delta[c], pos[i]);
                    v_new[c] = flip_ratio * v_flip
                        + (1.0 - flip_ratio) * v_pic;
                }
                vel[i] = v_new;
                let mid = add(pos[i], scale(vel[i], dt * 0.5));
                let v_mid = [0, 1, 2].map(|c| {
                    grid.sample(c, &u[c], mid)
                });
                // Posisi memakai kecepatan grid di titik tengah,
                // tapi dicampur kecepatan partikel supaya momentum
                // FLIP tidak hilang di advect.
                let v_adv = lerp(vel[i], v_mid, 0.5);
                pos[i] = add(pos[i], scale(v_adv, dt));
                clamp_particle(&mut pos[i], &mut vel[i]);
            }
            // --- Koreksi pisah anti-penggumpalan (spatial hash):
            // pasangan < 0,85 spacing didorong berpisah separuh
            // koreksi, 2 pass. Menjaga volume visual partikel.
            let min_d = spacing * 0.85;
            for _ in 0..2 {
                let mut hash: HashMap<(i64, i64, i64), Vec<usize>> =
                    HashMap::new();
                for (i, q) in pos.iter().enumerate() {
                    let key = [0, 1, 2].map(|ax| {
                        (q[ax] / spacing).floor() as i64
                    });
                    hash.entry((key[0], key[1], key[2]))
                        .or_default().push(i);
                }
                let mut pairs: Vec<(usize, usize)> = Vec::new();
                for (i, q) in pos.iter().enumerate() {
                    let c = [0, 1, 2].map(|ax| {
                        (q[ax] / spacing).floor() as i64
                    });
                    for dx in -1..=1 { for dy in -1..=1 {
                        for dz in -1..=1 {
                            if let Some(ids) = hash.get(
                                &(c[0] + dx, c[1] + dy, c[2] + dz)) {
                                for &j in ids {
                                    if j > i && len(sub(pos[j], pos[i]))
                                        < min_d {
                                        pairs.push((i, j));
                                    }
                                }
                            }
                        }
                    }}
                }
                if pairs.is_empty() { break; }
                pairs.sort_unstable();
                pairs.dedup();
                for (i, j) in pairs {
                    let delta = sub(pos[j], pos[i]);
                    let dist = len(delta);
                    if dist < 1e-12 || dist >= min_d { continue; }
                    let push = scale(delta,
                        (min_d - dist) / dist * 0.25);
                    pos[i] = sub(pos[i], push);
                    pos[j] = add(pos[j], push);
                }
                for i in 0..n {
                    clamp_particle(&mut pos[i], &mut vel[i]);
                }
            }
        }
    }
    if n > 0 {
        report.final_mean_speed =
            vel.iter().map(|v| len(*v)).sum::<f64>() / n as f64;
        report.final_max_speed =
            vel.iter().map(|v| len(*v)).fold(0.0f64, f64::max);
    }
    Ok((out, report))
}

/// Fluid menurut mode: `Sph` = [`simulate_fluid`] lama,
/// `Flip`/`Pic` = grid MAC. Titik sambung DSL yang disarankan:
/// `fluid ... flip|pic [cell <x>] [flip-ratio <r>]`.
pub fn simulate_fluid_mode(frames: usize, p: &FluidParams,
                           mode: FluidMode, fp: &FlipParams)
    -> Result<Vec<Vec<V3>>, String> {
    match mode {
        FluidMode::Sph => Ok(simulate_fluid(frames, p)),
        FluidMode::Flip => Ok(simulate_fluid_flip(frames, p, fp)?.0),
        FluidMode::Pic => Ok(simulate_fluid_flip_ratio(
            frames, p, fp, 0.0)?.0),
    }
}

/// Seperti [`simulate_fluid_surface`] tapi solver menurut mode
/// (permukaan halus marching tetrahedra yang sama).
pub fn simulate_fluid_surface_mode(frames: usize, p: &FluidParams,
                                   surf: &FluidSurfaceParams,
                                   mode: FluidMode, fp: &FlipParams)
    -> Result<(Mesh, Vec<Vec<V3>>), String> {
    if frames == 0 {
        return Err("fluid surface: frames harus >= 1".into());
    }
    let centers = simulate_fluid_mode(frames, p, mode, fp)?;
    fluid_surface_frames("fluid", &centers, fluid_spacing(p), surf)
}

// ------------------------------------------ perbaikan 4: sculpt dyntopo

/// Parameter subdivisi adaptif lokal (dyntopo sederhana).
#[derive(Clone, Copy, Debug)]
pub struct DyntopoParams {
    /// Panjang edge maksimum yang dipertahankan di dalam radius
    /// brush; edge lebih panjang dibelah. 0 = auto (radius/5).
    pub detail: f64,
    /// Batas jumlah vertex mesh (0 = auto 30.000). Pembelahan
    /// berhenti di batas ini (dilaporkan lewat `hit_cap`).
    pub max_vertices: usize,
}

impl Default for DyntopoParams {
    fn default() -> Self {
        DyntopoParams { detail: 0.0, max_vertices: 0 }
    }
}

impl DyntopoParams {
    pub fn new(detail: f64) -> Self {
        DyntopoParams { detail, max_vertices: 0 }
    }
}

/// Laporan hasil [`sculpt_dyntopo`]/[`dyntopo_refine`].
#[derive(Clone, Copy, Debug, Default)]
pub struct DyntopoReport {
    pub vertices_before: usize,
    pub vertices_after: usize,
    pub faces_before: usize,
    pub faces_after: usize,
    /// Jumlah edge yang dibelah (= vertex baru).
    pub splits: usize,
    /// Vertex tersentuh brush (0 untuk refine saja).
    pub touched: usize,
    /// Pembelahan berhenti karena `max_vertices`.
    pub hit_cap: bool,
}

/// Belah edge terpanjang yang titik tengahnya di dalam `radius`
/// dari `center` dan panjangnya > `detail`, berulang sampai
/// tidak ada lagi / batas vertex tercapai. Pembelahan edge
/// (edge split) pada semua face yang berbagi edge itu menjaga
/// manifold: mesh tertutup tetap tertutup, volume tidak berubah
/// oleh refine saja (vertex baru tepat di tengah edge lama).
/// UV/warna vertex diinterpolasi, grup/warna face diwariskan.
///
/// Jujur: ini hanya subdivisi adaptif — tanpa collapse edge
/// pendek, edge flip, atau perataan topologi seperti dyntopo
/// Blender penuh; segitiga bisa jadi ramping di batas daerah
/// refine. Titik sambung DSL: `sculpt ... dyntopo <detail>`.
pub fn dyntopo_refine(mesh: &mut Mesh, center: V3, radius: f64,
                      params: &DyntopoParams)
    -> Result<DyntopoReport, String> {
    if radius <= 0.0 || !radius.is_finite() {
        return Err("dyntopo: radius harus > 0".into());
    }
    let detail = if params.detail > 0.0 { params.detail }
                 else { radius / 5.0 };
    if !detail.is_finite() || detail <= 0.0 {
        return Err("dyntopo: detail harus > 0".into());
    }
    let max_vertices = if params.max_vertices > 0 {
        params.max_vertices
    } else { 30_000 };
    let mut report = DyntopoReport {
        vertices_before: mesh.vertices.len(),
        faces_before: mesh.faces.len(),
        ..Default::default()
    };
    loop {
        // Kandidat: edge unik -> face pemilik; pilih terpanjang
        // yang memenuhi syarat (deterministik: seri -> edge
        // terkecil leksikografis).
        let mut edge_faces: HashMap<(u32, u32), Vec<usize>> =
            HashMap::new();
        for (fi, f) in mesh.faces.iter().enumerate() {
            for e in 0..3 {
                let (a, b) = (f[e], f[(e + 1) % 3]);
                edge_faces.entry((a.min(b), a.max(b)))
                    .or_default().push(fi);
            }
        }
        let mut best: Option<((u32, u32), f64)> = None;
        for (&edge, faces) in &edge_faces {
            if faces.len() > 2 { continue; } // non-manifold: lewati
            let (pa, pb) = (mesh.vertices[edge.0 as usize],
                            mesh.vertices[edge.1 as usize]);
            let length = len(sub(pb, pa));
            if length <= detail { continue; }
            let mid = lerp(pa, pb, 0.5);
            if len(sub(mid, center)) > radius { continue; }
            let better = match best {
                None => true,
                Some((be, bl)) => length > bl + 1e-15
                    || ((length - bl).abs() <= 1e-15 && edge < be),
            };
            if better { best = Some((edge, length)); }
        }
        let Some((edge, _)) = best else { break; };
        if mesh.vertices.len() >= max_vertices {
            report.hit_cap = true;
            break;
        }
        let faces = edge_faces[&edge].clone();
        let (a, b) = (edge.0 as usize, edge.1 as usize);
        let mid_pos = lerp(mesh.vertices[a], mesh.vertices[b], 0.5);
        let has_uv = mesh.uvs.len() == mesh.vertices.len();
        let has_vc = mesh.vertex_colors.len() == mesh.vertices.len();
        let has_fc = mesh.face_colors.len() == mesh.faces.len();
        let mid_uv = if has_uv {
            [(mesh.uvs[a][0] + mesh.uvs[b][0]) * 0.5,
             (mesh.uvs[a][1] + mesh.uvs[b][1]) * 0.5]
        } else { [0.0; 2] };
        let mid_vc = if has_vc {
            lerp(mesh.vertex_colors[a], mesh.vertex_colors[b], 0.5)
        } else { [0.0; 3] };
        let m = mesh.push_vert(mid_pos);
        if has_uv { mesh.uvs.push(mid_uv); }
        if has_vc { mesh.vertex_colors.push(mid_vc); }
        // Tiap face pemilik (x->y searah winding, o lawan):
        // (x,y,o) -> (x,m,o) + (m,y,o), winding sama.
        for fi in faces {
            let f = mesh.faces[fi];
            let e = (0..3).find(|&e| {
                let (x, y) = (f[e], f[(e + 1) % 3]);
                (x.min(y), x.max(y)) == edge
            }).expect("face pemilik pasti memuat edge");
            let (x, y, o) = (f[e], f[(e + 1) % 3], f[(e + 2) % 3]);
            mesh.faces[fi] = [x, m, o];
            mesh.faces.push([m, y, o]);
            let g = mesh.face_group[fi];
            mesh.face_group.push(g);
            if has_fc {
                let fc = mesh.face_colors[fi];
                mesh.face_colors.push(fc);
            }
        }
        report.splits += 1;
    }
    report.vertices_after = mesh.vertices.len();
    report.faces_after = mesh.faces.len();
    Ok(report)
}

/// Sculpt dengan dyntopo: refine lokal di radius brush dulu
/// (lihat [`dyntopo_refine`]), baru brush [`sculpt`] biasa,
/// sehingga detail brush tidak dibatasi kerapatan mesh awal.
/// Brush/radius divalidasi sebelum mesh diubah.
pub fn sculpt_dyntopo(mesh: &mut Mesh, brush: &str, center: V3,
                      radius: f64, strength: f64, dir: Option<V3>,
                      params: &DyntopoParams)
    -> Result<DyntopoReport, String> {
    if !matches!(brush, "draw" | "clay" | "smooth" | "flatten"
                 | "inflate" | "pinch" | "grab") {
        return Err(format!(
            "brush '{}' tidak dikenal (draw|clay|smooth|flatten|inflate|pinch|grab)",
            brush));
    }
    if radius <= 0.0 || !radius.is_finite() {
        return Err("sculpt dyntopo: radius harus > 0".into());
    }
    // Pastikan brush akan menyentuh sesuatu sebelum refine
    // mengubah mesh (vertex dalam radius, atau edge panjang
    // yang titik tengahnya dalam radius akan menambah vertex).
    let detail = if params.detail > 0.0 { params.detail }
                 else { radius / 5.0 };
    let any_vertex = mesh.vertices.iter()
        .any(|v| len(sub(*v, center)) < radius);
    let any_edge = !any_vertex && mesh.faces.iter().any(|f| {
        (0..3).any(|e| {
            let (pa, pb) = (mesh.vertices[f[e] as usize],
                            mesh.vertices[f[(e + 1) % 3] as usize]);
            len(sub(pb, pa)) > detail
                && len(sub(lerp(pa, pb, 0.5), center)) <= radius
        })
    });
    if !any_vertex && !any_edge {
        return Err(format!(
            "sculpt dyntopo: tidak ada vertex/edge dalam radius {} dari titik sikat",
            radius));
    }
    let mut report = dyntopo_refine(mesh, center, radius, params)?;
    report.touched = sculpt(mesh, brush, center, radius, strength,
                            dir)?;
    Ok(report)
}
