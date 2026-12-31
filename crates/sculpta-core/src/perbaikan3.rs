//! Perbaikan kekurangan putaran 3 (inti): volumetrik heterogen
//! densitas noise 3D, denoise berbasis AOV albedo+normal, caustics
//! photon grid radius adaptif, ketebalan cloth/soft (`thicken`),
//! fluid skala besar spatial-hash, UV island pack, paint titik
//! permukaan 3D, fcurve copy/mirror, bundle adjustment sederhana,
//! TTF kerning tabel `kern` + ligature umum, USD animasi material
//! + kamera lengkap, dan boolean fitur tipis yang dipusatkan.
//! Std saja, clean-room. Keterbatasan jujur dicatat per fungsi.
use crate::anim::{Animation, Ease};
use crate::csg::{boolean, BoolOp};
use crate::mesh::*;
use crate::render::Image;
use crate::sim::{FluidParams, Rng};
use std::collections::HashMap;

// ------------------------------------------- volumetrik heterogen

fn hash_lattice(x: i64, y: i64, z: i64) -> f64 {
    // Hash integer deterministik (splitmix-style) -> [0,1).
    let mut h = (x as u64).wrapping_mul(0x9E3779B97F4A7C15)
        ^ (y as u64).wrapping_mul(0xBF58476D1CE4E5B9)
        ^ (z as u64).wrapping_mul(0x94D049BB133111EB);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58476D1CE4E5B9);
    h ^= h >> 32;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

fn smoothstep(t: f64) -> f64 { t * t * (3.0 - 2.0 * t) }

/// Value noise 3D deterministik di titik `p` (koordinat sudah
/// diskala pemanggil): interpolasi trilinear smoothstep nilai
/// hash kisi integer. Hasil 0..1, kontinu, tanpa tabel acak.
pub fn noise3(p: V3) -> f64 {
    let base = [p[0].floor(), p[1].floor(), p[2].floor()];
    let f = [p[0] - base[0], p[1] - base[1], p[2] - base[2]];
    let s = [smoothstep(f[0]), smoothstep(f[1]), smoothstep(f[2])];
    let (x0, y0, z0) = (base[0] as i64, base[1] as i64, base[2] as i64);
    let mut acc = 0.0;
    for dz in 0..2 {
        for dy in 0..2 {
            for dx in 0..2 {
                let w = (if dx == 1 { s[0] } else { 1.0 - s[0] })
                    * (if dy == 1 { s[1] } else { 1.0 - s[1] })
                    * (if dz == 1 { s[2] } else { 1.0 - s[2] });
                acc += w * hash_lattice(x0 + dx, y0 + dy, z0 + dz);
            }
        }
    }
    acc
}

/// fBm 3 oktaf dari [`noise3`], hasil kira-kira 0..1 (rata-rata
/// ~0,5). `scale` = frekuensi dasar per satuan dunia.
pub fn fbm3(p: V3, scale: f64) -> f64 {
    let s = scale.max(1e-6);
    let mut amp = 0.5;
    let mut freq = s;
    let mut acc = 0.0;
    let mut norm_sum = 0.0;
    for _ in 0..3 {
        acc += amp * noise3(scale_v(p, freq));
        norm_sum += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    acc / norm_sum
}

fn scale_v(p: V3, s: f64) -> V3 { [p[0] * s, p[1] * s, p[2] * s] }

/// Densitas volumetrik heterogen di titik `p`: densitas dasar
/// dimodulasi noise, `density * max(0, 1 + amp*(2*fbm-1))`.
/// `amp = 0` mengembalikan densitas homogen persis; `amp = 1`
/// membuat densitas bervariasi 0..2x dasar (gumpalan kabut/asap).
pub fn volume_density_at(density: f64, p: V3, noise_scale: f64,
                         noise_amp: f64) -> f64 {
    if density <= 0.0 { return 0.0; }
    if noise_amp <= 0.0 { return density; }
    let m = 1.0 + noise_amp * (2.0 * fbm3(p, noise_scale) - 1.0);
    density * m.max(0.0)
}

/// Transmittance sepanjang segmen sinar `o + t*d`, t di [t0, t1]
/// (d ternormalisasi): exp(-integral densitas heterogen), integral
/// dihitung numerik titik-tengah 24 langkah (atau lebih untuk
/// segmen panjang). `noise_amp = 0` memakai rumus homogen eksak.
pub fn volume_transmittance(density: f64, o: V3, d: V3, t0: f64,
                            t1: f64, noise_scale: f64,
                            noise_amp: f64) -> f64 {
    let len_seg = (t1 - t0).max(0.0);
    if density <= 0.0 || len_seg <= 0.0 { return 1.0; }
    if noise_amp <= 0.0 {
        return (-density * len_seg).exp();
    }
    let steps = ((len_seg * noise_scale.max(0.1) * 8.0) as usize)
        .clamp(16, 96);
    let dt = len_seg / steps as f64;
    let mut tau = 0.0;
    for i in 0..steps {
        let t = t0 + (i as f64 + 0.5) * dt;
        let p = add(o, scale(d, t));
        tau += volume_density_at(density, p, noise_scale, noise_amp)
            * dt;
    }
    (-tau).exp()
}

// ------------------------------------------------ denoise berbasis AOV

/// Denoise path tracer berbasis AOV: filter à-trous joint-bilateral
/// yang bobot tetangganya ditentukan buffer albedo + normal hasil
/// hit pertama (bukan warna bernoise), jadi tepi tekstur/geometri
/// dipertahankan walau warna noisy, dan area albedo+normal rata
/// diratakan kuat. `albedo`/`normal` per piksel sejajar `img`
/// (normal latar = nol). Bila ukuran AOV tidak cocok, jatuh
/// kembali ke denoiser image-space biasa. Bukan OIDN/ML — jujur.
pub fn denoise_aov(img: &Image, albedo: &[[f64; 3]],
                   normal: &[V3], strength: f64) -> Image {
    let (w, h) = (img.width, img.height);
    if w == 0 || h == 0 || albedo.len() != w * h
        || normal.len() != w * h || !strength.is_finite()
        || strength <= 0.0 {
        return crate::render::denoise(img, strength.max(0.0));
    }
    let clean = |p: [f64; 3]| [if p[0].is_finite() { p[0] } else { 0.0 },
                                if p[1].is_finite() { p[1] } else { 0.0 },
                                if p[2].is_finite() { p[2] } else { 0.0 }];
    let mut cur: Vec<[f64; 3]> = img.pixels[..w * h].iter()
        .map(|p| clean(*p)).collect();
    const K: [f64; 5] = [1.0 / 16.0, 1.0 / 4.0, 3.0 / 8.0,
                         1.0 / 4.0, 1.0 / 16.0];
    // Sigma albedo: beda albedo > ~0,1 dianggap tepi tekstur.
    // Albedo AOV adalah pola persis (bukan warna bernoise), jadi
    // sigma bisa ketat: checker abu 0,65 vs 0,35 (beda 0,3)
    // praktis tidak bocor antar sel, sedangkan area se-albedo
    // tetap diratakan penuh. Sigma lama 0,15 masih membocorkan
    // ~13% bobot melintasi tepi checker kontras sedang.
    let sigma_a = 0.10 / strength.clamp(0.05, 4.0).sqrt();
    let inv_2sa2 = 1.0 / (2.0 * sigma_a * sigma_a);
    for iter in 0..4 {
        let step = 1i64 << iter;
        let src = cur.clone();
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let ci = y as usize * w + x as usize;
                let (ca, cn) = (albedo[ci], normal[ci]);
                let mut acc = [0.0; 3];
                let mut wsum = 0.0;
                for (ky, &wy) in K.iter().enumerate() {
                    let sy = (y + (ky as i64 - 2) * step)
                        .clamp(0, h as i64 - 1) as usize;
                    for (kx, &wx) in K.iter().enumerate() {
                        let sx = (x + (kx as i64 - 2) * step)
                            .clamp(0, w as i64 - 1) as usize;
                        let si = sy * w + sx;
                        let da = albedo[si];
                        let d2 = ((ca[0] - da[0]).powi(2)
                            + (ca[1] - da[1]).powi(2)
                            + (ca[2] - da[2]).powi(2)) / 3.0;
                        // Normal: dot < 0,7 (beda >45 derajat) tepi
                        // geometri; latar (normal nol) hanya cocok
                        // dengan latar.
                        let dn = dot(cn, normal[si]);
                        let w_n = if len(cn) < 0.5 || len(normal[si]) < 0.5 {
                            if len(cn) < 0.5 && len(normal[si]) < 0.5 {
                                1.0
                            } else { 0.0 }
                        } else {
                            ((dn - 0.7) / 0.3).clamp(0.0, 1.0).powi(2)
                        };
                        let weight = wx * wy
                            * (-d2 * inv_2sa2).exp() * w_n;
                        let q = src[si];
                        for k in 0..3 { acc[k] += q[k] * weight; }
                        wsum += weight;
                    }
                }
                if wsum > 1e-12 {
                    cur[ci] = [acc[0] / wsum, acc[1] / wsum,
                               acc[2] / wsum];
                }
            }
        }
    }
    let mut out = Image { width: w, height: h, pixels: cur,
                          alpha: vec![1.0; w * h] };
    if img.alpha.len() == w * h { out.alpha = img.alpha.clone(); }
    out
}

// ------------------------------------------ caustics photon adaptif

/// Grid densitas photon caustics: photon di-splat sekali ke grid
/// 3D dengan kernel kerucut radius adaptif (diturunkan dari
/// kerapatan photon: target ~24 photon per cakram kernel, radius
/// di-clamp 0,25..1,2 satuan dunia), lalu gather per titik cukup
/// sampling trilinear O(1) — jauh lebih murah daripada memindai
/// sel hash per pantulan path tracer. Estimasi densitas
/// ternormalisasi kernel (faktor 3/(pi R^2)) sehingga skalanya
/// sebanding estimator kotak lama.
pub struct PhotonGrid {
    origin: V3,
    cell: f64,
    dims: [usize; 3],
    density: Vec<[f64; 3]>,
    count: usize,
    /// Radius kernel adaptif yang dipakai (satuan dunia).
    pub radius: f64,
}

impl PhotonGrid {
    pub fn new(photons: Vec<(V3, [f64; 3])>) -> Self {
        let count = photons.len();
        if count == 0 {
            return PhotonGrid { origin: [0.0; 3], cell: 1.0,
                                dims: [0; 3], density: Vec::new(),
                                count: 0, radius: 0.0 };
        }
        let (mut lo, mut hi) = ([f64::INFINITY; 3],
                                [f64::NEG_INFINITY; 3]);
        for (p, _) in &photons {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        // Kerapatan permukaan kasar: luas dua sisi bbox terbesar.
        let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let area = (ext[0] * ext[1]).max(ext[0] * ext[2])
            .max(ext[1] * ext[2]).max(1e-6);
        let per_area = count as f64 / area;
        // Photon lebih sedikit dari target kernel: radius maksimum.
        let radius = if count < 24 { 1.2 } else {
            (24.0 / (std::f64::consts::PI * per_area))
                .sqrt().clamp(0.25, 1.2)
        };
        let cell = radius / 2.0;
        let origin = [lo[0] - radius, lo[1] - radius,
                      lo[2] - radius];
        let mut dims = [0usize; 3];
        for k in 0..3 {
            dims[k] = (((hi[k] + radius - origin[k]) / cell).ceil()
                       as usize + 1).clamp(1, 512);
        }
        let mut density = vec![[0.0; 3]; dims[0] * dims[1] * dims[2]];
        let norm_f = 3.0 / (std::f64::consts::PI * radius * radius);
        let span = (radius / cell).ceil() as i64;
        for (p, w) in &photons {
            let c = [((p[0] - origin[0]) / cell).round() as i64,
                     ((p[1] - origin[1]) / cell).round() as i64,
                     ((p[2] - origin[2]) / cell).round() as i64];
            for dz in -span..=span {
                for dy in -span..=span {
                    for dx in -span..=span {
                        let idx = [c[0] + dx, c[1] + dy, c[2] + dz];
                        if idx.iter().enumerate().any(|(k, &i)| {
                            i < 0 || i as usize >= dims[k]
                        }) { continue; }
                        let node = [origin[0] + idx[0] as f64 * cell,
                                    origin[1] + idx[1] as f64 * cell,
                                    origin[2] + idx[2] as f64 * cell];
                        let d = len(sub(node, *p));
                        if d < radius {
                            let kw = norm_f * (1.0 - d / radius);
                            let di = (idx[2] as usize * dims[1]
                                      + idx[1] as usize) * dims[0]
                                + idx[0] as usize;
                            for k in 0..3 {
                                density[di][k] += w[k] * kw;
                            }
                        }
                    }
                }
            }
        }
        PhotonGrid { origin, cell, dims, density, count, radius }
    }
    pub fn is_empty(&self) -> bool { self.count == 0 }
    pub fn len(&self) -> usize { self.count }

    /// Densitas irradiance caustics di titik `p` (RGB): sampling
    /// trilinear grid densitas hasil splat kernel adaptif.
    pub fn gather(&self, p: V3) -> [f64; 3] {
        if self.count == 0 { return [0.0; 3]; }
        let mut base = [0i64; 3];
        let mut frac = [0.0f64; 3];
        for k in 0..3 {
            let g = (p[k] - self.origin[k]) / self.cell;
            base[k] = g.floor() as i64;
            frac[k] = g - base[k] as f64;
            if base[k] < -1 || base[k] as usize >= self.dims[k] {
                return [0.0; 3];
            }
        }
        let mut out = [0.0; 3];
        for dz in 0..2 {
            for dy in 0..2 {
                for dx in 0..2 {
                    let idx = [base[0] + dx, base[1] + dy,
                               base[2] + dz];
                    if idx.iter().enumerate().any(|(k, &i)| {
                        i < 0 || i as usize >= self.dims[k]
                    }) { continue; }
                    let w = (if dx == 1 { frac[0] } else { 1.0 - frac[0] })
                        * (if dy == 1 { frac[1] } else { 1.0 - frac[1] })
                        * (if dz == 1 { frac[2] } else { 1.0 - frac[2] });
                    let di = (idx[2] as usize * self.dims[1]
                              + idx[1] as usize) * self.dims[0]
                        + idx[0] as usize;
                    for k in 0..3 { out[k] += self.density[di][k] * w; }
                }
            }
        }
        out
    }
}

// --------------------------------------------- ketebalan cloth/soft

/// Beri ketebalan pada mesh (hasil bake cloth terbuka / soft body
/// tertutup): kulit belakang digeser sejauh `thickness` melawan
/// normal vertex, face belakang dibalik, edge batas dijahit,
/// sehingga hasil manifold tertutup (cloth terbuka menjadi solid;
/// mesh tertutup menjadi kulit berongga bervolume selisih).
/// UV & warna vertex diduplikasi ke kulit belakang (beda dengan
/// `ops::solidify` yang membuang UV). Error bila tebal <= 0 atau
/// mesh kosong. Ketebalan lebih besar dari fitur terkecil bisa
/// membuat kulit belakang menembus dirinya — tidak dicek, jujur.
pub fn thicken_mesh(mesh: &Mesh, thickness: f64)
    -> Result<Mesh, String> {
    if !thickness.is_finite() || thickness <= 0.0 {
        return Err("thicken: ketebalan harus > 0".into());
    }
    if mesh.vertices.is_empty() || mesh.faces.is_empty() {
        return Err("thicken: mesh kosong".into());
    }
    let normals = mesh.vertex_normals();
    let base = mesh.vertices.len() as u32;
    let mut out = mesh.clone();
    for (i, v) in mesh.vertices.iter().enumerate() {
        out.vertices.push(sub(*v, scale(normals[i], thickness)));
    }
    if mesh.uvs.len() == mesh.vertices.len() {
        let uvs = mesh.uvs.clone();
        out.uvs.extend_from_slice(&uvs);
    }
    if mesh.vertex_colors.len() == mesh.vertices.len() {
        let cols = mesh.vertex_colors.clone();
        out.vertex_colors.extend_from_slice(&cols);
    }
    let has_fc = mesh.face_colors.len() == mesh.faces.len();
    let orig: Vec<([u32; 3], u32)> = mesh.faces.iter().copied()
        .zip(mesh.face_group.iter().copied()).collect();
    let has_fu = mesh.has_face_uvs();
    for (fi, (f, g)) in orig.iter().enumerate() {
        out.faces.push([f[0] + base, f[2] + base, f[1] + base]);
        out.face_group.push(*g);
        if has_fc { out.face_colors.push(mesh.face_colors[fi]); }
        if has_fu {
            let fu = mesh.face_uvs[fi];
            out.face_uvs.push([fu[0], fu[2], fu[1]]);
        }
    }
    // Jahit edge batas (edge berarah tanpa pasangan).
    let mut directed: std::collections::HashSet<(u32, u32)> =
        std::collections::HashSet::new();
    for (f, _) in &orig {
        for i in 0..3 { directed.insert((f[i], f[(i + 1) % 3])); }
    }
    let g = out.group_id("thicken");
    let mut boundary: Vec<(u32, u32)> = directed.iter().copied()
        .filter(|e| !directed.contains(&(e.1, e.0))).collect();
    boundary.sort_unstable();
    for (a, b) in boundary {
        out.push_quad(b, a, a + base, b + base, g);
        if has_fc {
            // Warna jahitan: rata-rata abu; face_colors harus
            // sejajar jumlah face.
            out.face_colors.push([0.8, 0.8, 0.8]);
            out.face_colors.push([0.8, 0.8, 0.8]);
        }
    }
    Ok(out)
}

/// Posisi kulit depan+belakang untuk satu frame vertex (topologi
/// sama dengan [`thicken_mesh`]): dipakai membake ulang shape key.
fn thicken_positions(faces: &[[u32; 3]], verts: &[V3],
                     thickness: f64) -> Vec<V3> {
    let mut tmp = Mesh::default();
    tmp.vertices = verts.to_vec();
    tmp.faces = faces.to_vec();
    tmp.face_group = vec![0; faces.len()];
    tmp.groups = vec!["thicken".to_string()];
    let normals = tmp.vertex_normals();
    let mut out = verts.to_vec();
    for (i, v) in verts.iter().enumerate() {
        out.push(sub(*v, scale(normals[i], thickness)));
    }
    out
}

/// `thicken` pada objek scene termasuk hasil bake-nya: mesh,
/// basis + semua frame shape key (cloth/soft/fluid bake), dan
/// bobot skinning diduplikasi ke kulit belakang, jadi animasi
/// bake tetap jalan dengan topologi baru yang manifold tertutup.
pub fn thicken_object(scene: &mut Scene, name: &str, thickness: f64)
    -> Result<String, String> {
    let obj = scene.get_mut(name)
        .ok_or_else(|| format!("thicken: objek '{}' tidak ada", name))?;
    let old_faces = obj.mesh.faces.clone();
    let old_n = obj.mesh.vertices.len();
    obj.mesh = thicken_mesh(&obj.mesh, thickness)?;
    let summary = audit(&obj.mesh).summary();
    for set in scene.anim.shape_keys.iter_mut()
        .filter(|s| s.object == name) {
        if set.basis.len() == old_n {
            set.basis = thicken_positions(&old_faces, &set.basis,
                                          thickness);
        }
        for (_, verts) in set.keys.iter_mut() {
            if verts.len() == old_n {
                *verts = thicken_positions(&old_faces, verts,
                                           thickness);
            }
        }
    }
    for (obj_name, _, w) in scene.anim.weights.iter_mut() {
        if obj_name == name && w.len() == old_n {
            let dup = w.clone();
            w.extend_from_slice(&dup);
        }
    }
    Ok(summary)
}

// ------------------------------------------------ fluid skala besar

/// Pasangan tetangga (i<j, jarak < radius) via spatial hash
/// sel = radius, cek 27 sel tetangga. Deterministik terurut.
fn neighbor_pairs(pos: &[V3], radius: f64) -> Vec<(usize, usize)> {
    let cell = radius.max(1e-9);
    let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (i, p) in pos.iter().enumerate() {
        grid.entry(((p[0] / cell).floor() as i64,
                    (p[1] / cell).floor() as i64,
                    (p[2] / cell).floor() as i64))
            .or_default().push(i);
    }
    let r2 = radius * radius;
    let mut pairs = Vec::new();
    for (i, p) in pos.iter().enumerate() {
        let c = ((p[0] / cell).floor() as i64,
                 (p[1] / cell).floor() as i64,
                 (p[2] / cell).floor() as i64);
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(ids) = grid.get(&(c.0 + dx, c.1 + dy,
                                                  c.2 + dz)) {
                        for &j in ids {
                            if j > i {
                                let d = sub(pos[j], *p);
                                if dot(d, d) < r2 { pairs.push((i, j)); }
                            }
                        }
                    }
                }
            }
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    pairs
}

/// Fluid SPH skala besar: fisika sama dengan `sim::simulate_fluid`
/// (kernel poly6/spiky, tekanan, viskositas, koreksi anti-tumpang
/// PBD, lantai+dinding) tetapi pencarian tetangga spatial-hash
/// O(n) per substep alih-alih O(n^2), sehingga 8000-10000 partikel
/// beberapa frame selesai wajar. Pasangan tetangga dihitung sekali
/// per substep dan dipakai ulang untuk densitas+gaya. Hasil tidak
/// bit-identik dengan versi O(n^2) (urutan penjumlahan beda),
/// perilaku kualitatif sama. Tetap SPH sederhana: bukan FLIP/PIC,
/// tanpa tegangan permukaan.
pub fn simulate_fluid_fast(frames: usize, p: &FluidParams)
    -> Vec<Vec<V3>> {
    let mut rng = Rng::new(p.seed);
    let vol = (p.size[0] * p.size[1] * p.size[2]).max(1e-9);
    let spacing = (vol / p.count.max(1) as f64).cbrt();
    let mut pos: Vec<V3> = Vec::new();
    let nx = (p.size[0] / spacing).floor().max(1.0) as usize;
    let ny = (p.size[1] / spacing).floor().max(1.0) as usize;
    'fill: for k in 0..1000 {
        for j in 0..ny {
            for i in 0..nx {
                if pos.len() >= p.count { break 'fill; }
                pos.push([
                    p.origin[0] - p.size[0] / 2.0
                        + (i as f64 + 0.5) * spacing
                        + rng.range(-0.01, 0.01) * spacing,
                    p.origin[1] - p.size[1] / 2.0
                        + (j as f64 + 0.5) * spacing
                        + rng.range(-0.01, 0.01) * spacing,
                    p.origin[2] - p.size[2] / 2.0
                        + (k as f64 + 0.5) * spacing,
                ]);
            }
        }
    }
    let n = pos.len();
    if n == 0 { return vec![Vec::new(); frames]; }
    let h = spacing * 1.8;
    let h2 = h * h;
    let stiffness = 60.0;
    let mut vel = vec![[0.0; 3]; n];
    let dt = 1.0 / p.fps.max(1.0);
    let nsub = 4;
    let sh = dt / nsub as f64;
    let clamp_walls = |pos: &mut [V3], vel: &mut [V3]| {
        for i in 0..pos.len() {
            if pos[i][2] < p.floor + spacing * 0.5 {
                pos[i][2] = p.floor + spacing * 0.5;
                if vel[i][2] < 0.0 { vel[i][2] *= -0.2; }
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
    };
    let mut out = Vec::with_capacity(frames);
    for _ in 0..frames {
        out.push(pos.clone());
        for _ in 0..nsub {
            let pairs = neighbor_pairs(&pos, h);
            // Densitas poly6 (termasuk diri sendiri t=1).
            let mut density = vec![1.0f64; n];
            for &(i, j) in &pairs {
                let d = sub(pos[i], pos[j]);
                let t = 1.0 - dot(d, d) / h2;
                let w = t * t * t;
                density[i] += w;
                density[j] += w;
            }
            let rho0 = {
                let mut sorted = density.clone();
                sorted.sort_by(|a, b| a.partial_cmp(b)
                    .unwrap_or(std::cmp::Ordering::Equal));
                sorted[(n as f64 * 0.75) as usize].max(1e-9)
            };
            let pressure: Vec<f64> = density.iter()
                .map(|r| stiffness * (r / rho0 - 1.0).max(0.0))
                .collect();
            let mut acc = vec![[0.0, 0.0, p.gravity]; n];
            for &(i, j) in &pairs {
                let delta = sub(pos[i], pos[j]);
                let dist = len(delta);
                if dist <= 1e-9 { continue; }
                let dir = scale(delta, 1.0 / dist);
                let grad = (h - dist) * (h - dist);
                let fpress = (pressure[i] + pressure[j]) * 0.5
                    * grad * 8.0;
                let f = scale(dir, fpress);
                acc[i] = add(acc[i], f);
                acc[j] = sub(acc[j], f);
                let lap = (h - dist) * p.viscosity * 0.5;
                let fv = scale(sub(vel[j], vel[i]), lap);
                acc[i] = add(acc[i], fv);
                acc[j] = sub(acc[j], fv);
            }
            for i in 0..n {
                vel[i] = scale(add(vel[i], scale(acc[i], sh)), 0.995);
                pos[i] = add(pos[i], scale(vel[i], sh));
            }
            clamp_walls(&mut pos, &mut vel);
            // Koreksi posisi anti-tumpang-tindih (PBD), pasangan
            // dicari ulang karena posisi sudah bergerak.
            let min_d = spacing * 0.9;
            for _ in 0..2 {
                for (i, j) in neighbor_pairs(&pos, min_d) {
                    let delta = sub(pos[j], pos[i]);
                    let dist = len(delta);
                    if dist > 1e-9 && dist < min_d {
                        let push = scale(delta,
                            (min_d - dist) / dist * 0.5);
                        pos[i] = sub(pos[i], push);
                        pos[j] = add(pos[j], push);
                    }
                }
                clamp_walls(&mut pos, &mut vel);
            }
        }
    }
    out
}

// ------------------------------------------------ UV pack + paint3d

/// Pack UV island ke kotak 0..1 menghormati UV per-corner:
/// island = komponen face yang terhubung lewat vertex bersama
/// DENGAN UV corner yang sama di vertex itu (seam memisah
/// island; kubus unwrap box per-corner = 6 island). UV
/// per-vertex lama diperluas ke per-corner dulu. Tiap island
/// diskala seragam (aspek dipertahankan), shelf-packing urut
/// tinggi, margin antar-island, skala global biner supaya muat
/// 0..1. Hasil di face_uvs + fallback per-vertex tersinkron.
/// Mengembalikan jumlah island.
pub fn uv_pack(mesh: &mut Mesh, margin: f64) -> Result<usize, String> {
    if !mesh.has_face_uvs() && !mesh.sync_face_uvs_from_vertex() {
        return Err("uvpack: objek belum punya UV \
                    (jalankan `uv <nama> box` dulu)".into());
    }
    if mesh.faces.is_empty() {
        return Err("uvpack: mesh tanpa face".into());
    }
    // Union-find face: gabung bila berbagi EDGE dengan UV
    // corner sama di kedua ujungnya (seam memisah; vertex
    // tunggal ber-UV sama secara kebetulan tidak menggabung).
    let nf = mesh.faces.len();
    let mut parent: Vec<usize> = (0..nf).collect();
    fn find(parent: &mut [usize], mut x: usize) -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    }
    let q = |uv: [f64; 2]| {
        ((uv[0] * 1e9).round() as i64,
         (uv[1] * 1e9).round() as i64)
    };
    // edge (vmin, vmax) -> (face, uv di vmin, uv di vmax)
    let mut edge_map: HashMap<(u32, u32),
        Vec<(usize, (i64, i64), (i64, i64))>> = HashMap::new();
    for (fi, f) in mesh.faces.iter().enumerate() {
        for e in 0..3 {
            let (va, vb) = (f[e], f[(e + 1) % 3]);
            let (ua, ub) = (q(mesh.face_uvs[fi][e]),
                            q(mesh.face_uvs[fi][(e + 1) % 3]));
            let (key, u_lo, u_hi) = if va < vb {
                ((va, vb), ua, ub)
            } else {
                ((vb, va), ub, ua)
            };
            let entry = edge_map.entry(key).or_default();
            for &(other, o_lo, o_hi) in entry.iter() {
                if o_lo == u_lo && o_hi == u_hi {
                    let (ra, rb) = (find(&mut parent, fi),
                                    find(&mut parent, other));
                    if ra != rb { parent[ra] = rb; }
                }
            }
            entry.push((fi, u_lo, u_hi));
        }
    }
    let mut islands: HashMap<usize, Vec<usize>> = HashMap::new();
    for fi in 0..nf {
        let r = find(&mut parent, fi);
        islands.entry(r).or_default().push(fi);
    }
    struct Island {
        faces: Vec<usize>,
        lo: [f64; 2],
        size: [f64; 2],
    }
    let mut list: Vec<Island> = Vec::new();
    for faces in islands.values() {
        let (mut lo, mut hi) = ([f64::INFINITY; 2],
                                [f64::NEG_INFINITY; 2]);
        for &fi in faces {
            for uv in &mesh.face_uvs[fi] {
                for k in 0..2 {
                    lo[k] = lo[k].min(uv[k]);
                    hi[k] = hi[k].max(uv[k]);
                }
            }
        }
        list.push(Island { faces: faces.clone(), lo,
                           size: [(hi[0] - lo[0]).max(1e-9),
                                  (hi[1] - lo[1]).max(1e-9)] });
    }
    let margin = margin.clamp(0.0, 0.1);
    list.sort_by(|a, b| b.size[1].partial_cmp(&a.size[1])
        .unwrap_or(std::cmp::Ordering::Equal));
    let pack = |s: f64| -> Option<Vec<[f64; 2]>> {
        let mut pos = Vec::with_capacity(list.len());
        let (mut x, mut y, mut shelf_h) = (margin, margin, 0.0f64);
        for isl in &list {
            let (w, h) = (isl.size[0] * s, isl.size[1] * s);
            if w > 1.0 - 2.0 * margin || h > 1.0 - 2.0 * margin {
                return None;
            }
            if x + w > 1.0 - margin && x > margin {
                y += shelf_h + margin;
                x = margin;
                shelf_h = 0.0;
            }
            if y + h > 1.0 - margin { return None; }
            pos.push([x, y]);
            x += w + margin;
            shelf_h = shelf_h.max(h);
        }
        Some(pos)
    };
    let max_dim = list.iter()
        .map(|i| i.size[0].max(i.size[1]))
        .fold(0.0f64, f64::max).max(1e-9);
    let (mut lo_s, mut hi_s) = (0.0f64, 1.0 / max_dim);
    for _ in 0..48 {
        let mid = 0.5 * (lo_s + hi_s);
        if pack(mid).is_some() { lo_s = mid; } else { hi_s = mid; }
    }
    let positions = pack(lo_s)
        .ok_or("uvpack: island tidak muat dipack")?;
    for (isl, pos) in list.iter().zip(&positions) {
        for &fi in &isl.faces {
            for uv in &mut mesh.face_uvs[fi] {
                *uv = [pos[0] + (uv[0] - isl.lo[0]) * lo_s,
                       pos[1] + (uv[1] - isl.lo[1]) * lo_s];
            }
        }
    }
    mesh.sync_vertex_uvs_from_corners();
    Ok(list.len())
}

/// Paint brush ruang UV menghormati per-corner: kekuatan cat
/// vertex = falloff terkuat di antara semua corner-nya (vertex
/// di seam bisa terjangkau dari island mana pun). Warna tetap
/// per-vertex (model cat proyek), jadi cat tidak bisa beda per
/// corner — keterbatasan jujur. Semantik falloff sama
/// `perbaikan2::paint_brush_uv`.
pub fn paint_brush_uv_corners(mesh: &mut Mesh, uv_center: [f64; 2],
                              radius: f64, color: [f64; 3],
                              base: [f64; 3], strength: f64)
    -> Result<usize, String> {
    if !mesh.has_face_uvs() && !mesh.sync_face_uvs_from_vertex() {
        return Err("paintbrush: mesh belum punya UV \
                    (uv <obj> box)".into());
    }
    if radius <= 0.0 {
        return Err("paintbrush: radius harus > 0".into());
    }
    if mesh.vertex_colors.len() != mesh.vertices.len() {
        mesh.vertex_colors = vec![base; mesh.vertices.len()];
    }
    // Falloff terbaik per vertex dari corner-cornernya.
    let mut best = vec![0.0f64; mesh.vertices.len()];
    for (fi, f) in mesh.faces.iter().enumerate() {
        for c in 0..3 {
            let uv = mesh.face_uvs[fi][c];
            let d = ((uv[0] - uv_center[0]).powi(2)
                     + (uv[1] - uv_center[1]).powi(2)).sqrt();
            if d < radius {
                let fall = 0.5 + 0.5
                    * (std::f64::consts::PI * d / radius).cos();
                let vi = f[c] as usize;
                if vi < best.len() && fall > best[vi] {
                    best[vi] = fall;
                }
            }
        }
    }
    let mut count = 0;
    for i in 0..mesh.vertices.len() {
        if best[i] > 0.0 {
            let a = (best[i] * strength).clamp(0.0, 1.0);
            for k in 0..3 {
                mesh.vertex_colors[i][k] =
                    mesh.vertex_colors[i][k] * (1.0 - a)
                        + color[k] * a;
            }
            count += 1;
        }
    }
    Ok(count)
}

/// Paint titik permukaan 3D: cat warna vertex dalam `radius` dari
/// titik dunia `center` (titik di permukaan) dengan falloff halus
/// (1-(d/r)^2)^2 dikali `strength`. Warna vertex diinisialisasi
/// dari cat face (dirata-rata per vertex) atau `base` bila belum
/// ada; cat face dibersihkan supaya hasil paint3d terlihat
/// (cat face menimpa cat vertex saat render). Mengembalikan
/// jumlah vertex tersentuh.
pub fn paint3d(mesh: &mut Mesh, center: V3, radius: f64,
               color: [f64; 3], base: [f64; 3], strength: f64)
    -> Result<usize, String> {
    if radius <= 0.0 || !radius.is_finite() {
        return Err("paint3d: radius harus > 0".into());
    }
    if mesh.vertex_colors.len() != mesh.vertices.len() {
        if mesh.face_colors.len() == mesh.faces.len()
            && !mesh.faces.is_empty() {
            let mut acc = vec![[0.0; 3]; mesh.vertices.len()];
            let mut cnt = vec![0.0f64; mesh.vertices.len()];
            for (fi, f) in mesh.faces.iter().enumerate() {
                for &v in f {
                    for k in 0..3 {
                        acc[v as usize][k] += mesh.face_colors[fi][k];
                    }
                    cnt[v as usize] += 1.0;
                }
            }
            mesh.vertex_colors = acc.iter().zip(&cnt).map(|(a, c)| {
                if *c > 0.0 { [a[0] / c, a[1] / c, a[2] / c] }
                else { base }
            }).collect();
        } else {
            mesh.vertex_colors = vec![base; mesh.vertices.len()];
        }
    }
    mesh.face_colors.clear();
    let strength = strength.clamp(0.0, 1.0);
    let mut touched = 0usize;
    for (i, v) in mesh.vertices.iter().enumerate() {
        let d = len(sub(*v, center));
        if d < radius {
            let t = 1.0 - (d / radius) * (d / radius);
            let w = t * t * strength;
            for k in 0..3 {
                mesh.vertex_colors[i][k] =
                    mesh.vertex_colors[i][k] * (1.0 - w)
                        + color[k] * w;
            }
            touched += 1;
        }
    }
    Ok(touched)
}

// ------------------------------------------------ fcurve copy/mirror

/// Salin keyframe semua kanal (atau satu `channel`) dari target
/// `src` ke `dst`, digeser `frame_offset` frame. Keyframe dst
/// pada frame yang sama ditimpa. Mengembalikan jumlah keyframe
/// tersalin; error bila src tidak punya keyframe cocok.
pub fn fcurve_copy(anim: &mut Animation, src: &str, dst: &str,
                   channel: Option<&str>, frame_offset: f64)
    -> Result<usize, String> {
    let copied: Vec<(String, f64, Vec<f64>, Ease)> = anim.tracks
        .iter()
        .filter(|t| t.target == src
            && channel.map(|c| c == t.channel).unwrap_or(true))
        .flat_map(|t| t.keys.iter().map(move |k| {
            (t.channel.clone(), k.frame + frame_offset,
             k.values.clone(), k.ease)
        }))
        .collect();
    if copied.is_empty() {
        return Err(format!(
            "fcurve copy: target '{}' tidak punya keyframe{}", src,
            channel.map(|c| format!(" kanal {}", c))
                .unwrap_or_default()));
    }
    let n = copied.len();
    for (ch, frame, values, ease) in copied {
        anim.set_key(dst, &ch, frame, values, ease);
    }
    Ok(n)
}

/// Mirror keyframe target dalam rentang [f0, f1] terhadap titik
/// tengah rentang (waktu dibalik, nilai tetap): key di frame f
/// pindah ke f0+f1-f. Key di luar rentang tidak disentuh; key
/// hasil mirror menimpa key lama di frame tujuan dalam rentang.
/// Mengembalikan jumlah keyframe yang dimirror.
pub fn fcurve_mirror(anim: &mut Animation, target: &str,
                     channel: Option<&str>, f0: f64, f1: f64)
    -> Result<usize, String> {
    if f1 < f0 {
        return Err("fcurve mirror: f1 < f0".into());
    }
    let mut total = 0usize;
    for track in anim.tracks.iter_mut() {
        if track.target != target { continue; }
        if let Some(c) = channel {
            if c != track.channel { continue; }
        }
        let inside: Vec<(f64, Vec<f64>, Ease)> = track.keys.iter()
            .filter(|k| k.frame >= f0 - 1e-9 && k.frame <= f1 + 1e-9)
            .map(|k| (f0 + f1 - k.frame, k.values.clone(), k.ease))
            .collect();
        if inside.is_empty() { continue; }
        total += inside.len();
        track.keys.retain(|k| k.frame < f0 - 1e-9
            || k.frame > f1 + 1e-9);
        for (frame, values, ease) in inside {
            track.set_key(frame, values, ease);
        }
        track.keys.sort_by(|a, b| a.frame.partial_cmp(&b.frame)
            .unwrap_or(std::cmp::Ordering::Equal));
    }
    if total == 0 {
        return Err(format!(
            "fcurve mirror: tidak ada keyframe '{}' di {}..{}",
            target, f0, f1));
    }
    Ok(total)
}

// ------------------------------------------- bundle adjustment

/// Pose kamera bundle: titik dunia X -> kamera `R*X + t`
/// (x kanan, y bawah, z depan), proyeksi u = cx + f*x/z.
#[derive(Clone, Debug)]
pub struct BundleCamera {
    pub r: [[f64; 3]; 3],
    pub t: V3,
}

impl BundleCamera {
    /// Pose awal dari posisi + target look-at (up dunia +Z).
    pub fn from_look_at(position: V3, target: V3) -> Self {
        let fwd = norm(sub(target, position));
        let fwd = if len(fwd) == 0.0 { [0.0, 1.0, 0.0] } else { fwd };
        let mut right = norm(cross(fwd, [0.0, 0.0, 1.0]));
        if len(right) == 0.0 { right = [1.0, 0.0, 0.0]; }
        let down = cross(fwd, right);
        let r = [right, down, fwd];
        let t = scale(mat_vec3(r, position), -1.0);
        BundleCamera { r, t }
    }
    pub fn position(&self) -> V3 {
        // -R^T t
        let rt = transpose3(self.r);
        scale(mat_vec3(rt, self.t), -1.0)
    }
    pub fn project(&self, p: V3, focal: f64, cx: f64, cy: f64)
        -> [f64; 2] {
        let c = add(mat_vec3(self.r, p), self.t);
        let z = c[2].max(1e-9);
        [cx + focal * c[0] / z, cy + focal * c[1] / z]
    }
}

fn mat_vec3(m: [[f64; 3]; 3], v: V3) -> V3 {
    [dot(m[0], v), dot(m[1], v), dot(m[2], v)]
}
fn transpose3(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    [[m[0][0], m[1][0], m[2][0]],
     [m[0][1], m[1][1], m[2][1]],
     [m[0][2], m[1][2], m[2][2]]]
}
fn mat_mul3(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut o = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            o[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j]
                + a[i][2] * b[2][j];
        }
    }
    o
}
fn rodrigues3(w: V3) -> [[f64; 3]; 3] {
    let th = len(w);
    if th < 1e-12 {
        return [[1.0, -w[2], w[1]], [w[2], 1.0, -w[0]],
                [-w[1], w[0], 1.0]];
    }
    let k = scale(w, 1.0 / th);
    let (s, c) = th.sin_cos();
    let v = 1.0 - c;
    [[c + k[0] * k[0] * v, k[0] * k[1] * v - k[2] * s,
      k[0] * k[2] * v + k[1] * s],
     [k[1] * k[0] * v + k[2] * s, c + k[1] * k[1] * v,
      k[1] * k[2] * v - k[0] * s],
     [k[2] * k[0] * v - k[1] * s, k[2] * k[1] * v + k[0] * s,
      c + k[2] * k[2] * v]]
}

/// Selesaikan (J^T J + lambda I) x = -J^T r (Gauss elimination).
fn solve_normal(jac: &[Vec<f64>], res: &[f64], lambda: f64)
    -> Option<Vec<f64>> {
    let n = jac.first().map(|r| r.len()).unwrap_or(0);
    if n == 0 { return None; }
    let mut a = vec![vec![0.0; n + 1]; n];
    for (row, &r) in jac.iter().zip(res) {
        for i in 0..n {
            for j in 0..n { a[i][j] += row[i] * row[j]; }
            a[i][n] -= row[i] * r;
        }
    }
    for i in 0..n { a[i][i] += lambda; }
    for col in 0..n {
        let piv = (col..n).max_by(|&x, &y| {
            a[x][col].abs().partial_cmp(&a[y][col].abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })?;
        if a[piv][col].abs() < 1e-14 { return None; }
        a.swap(col, piv);
        for row in 0..n {
            if row != col {
                let f = a[row][col] / a[col][col];
                for k in col..=n {
                    let v = a[col][k] * f;
                    a[row][k] -= v;
                }
            }
        }
    }
    Some((0..n).map(|i| a[i][n] / a[i][i]).collect())
}

/// Hasil bundle adjustment.
#[derive(Clone, Debug)]
pub struct BundleResult {
    pub cameras: Vec<BundleCamera>,
    pub points: Vec<V3>,
    /// RMS reproyeksi (piksel) sebelum optimasi.
    pub rms_before: f64,
    /// RMS reproyeksi (piksel) sesudah optimasi.
    pub rms_after: f64,
    pub rounds: usize,
}

/// Bundle adjustment sederhana dengan optimasi bergantian
/// (alternating minimization): pose tiap kamera (kecuali kamera
/// pertama, ditahan sebagai jangkar gauge) dioptimasi Gauss-Newton
/// Levenberg terhadap titik tetap, lalu tiap titik 3D dioptimasi
/// terhadap kamera tetap, diulang `rounds` putaran. Jacobian
/// numerik beda-hingga. `observations` = (indeks kamera, indeks
/// titik, piksel u v). Intrinsik focal+pusat tetap (tidak ikut
/// dioptimasi), tanpa distorsi lensa, tanpa robust loss — outlier
/// besar bisa menarik hasil; tebakan awal harus cukup dekat.
pub fn bundle_adjust(cameras: &[BundleCamera], points: &[V3],
                     observations: &[(usize, usize, [f64; 2])],
                     focal: f64, cx: f64, cy: f64, rounds: usize)
    -> Result<BundleResult, String> {
    if cameras.len() < 2 {
        return Err("bundle: butuh >=2 kamera".into());
    }
    if points.is_empty() || observations.len() < 6 {
        return Err("bundle: butuh titik + >=6 observasi".into());
    }
    if focal <= 0.0 {
        return Err("bundle: focal harus > 0".into());
    }
    for &(ci, pi, _) in observations {
        if ci >= cameras.len() || pi >= points.len() {
            return Err("bundle: indeks observasi di luar rentang"
                .into());
        }
    }
    let mut cams = cameras.to_vec();
    let mut pts = points.to_vec();
    let rms = |cams: &[BundleCamera], pts: &[V3]| -> f64 {
        let mut s = 0.0;
        for &(ci, pi, uv) in observations {
            let q = cams[ci].project(pts[pi], focal, cx, cy);
            s += (q[0] - uv[0]).powi(2) + (q[1] - uv[1]).powi(2);
        }
        (s / observations.len() as f64).sqrt()
    };
    let rms_before = rms(&cams, &pts);
    let rounds = rounds.clamp(1, 200);
    let mut prev = rms_before;
    for _round in 0..rounds {
        // 1) Optimasi pose kamera 1.. (kamera 0 jangkar).
        for ci in 1..cams.len() {
            let obs: Vec<(usize, [f64; 2])> = observations.iter()
                .filter(|o| o.0 == ci)
                .map(|o| (o.1, o.2)).collect();
            if obs.len() < 3 { continue; }
            for _ in 0..8 {
                let cam = cams[ci].clone();
                let residual = |c: &BundleCamera| -> Vec<f64> {
                    obs.iter().flat_map(|&(pi, uv)| {
                        let q = c.project(pts[pi], focal, cx, cy);
                        [q[0] - uv[0], q[1] - uv[1]]
                    }).collect()
                };
                let res = residual(&cam);
                let eps = 1e-6;
                let mut jac = vec![vec![0.0; 6]; res.len()];
                for k in 0..6 {
                    let mut c2 = cam.clone();
                    if k < 3 {
                        let mut w = [0.0; 3];
                        w[k] = eps;
                        c2.r = mat_mul3(rodrigues3(w), cam.r);
                    } else {
                        c2.t[k - 3] += eps;
                    }
                    let r2 = residual(&c2);
                    for i in 0..res.len() {
                        jac[i][k] = (r2[i] - res[i]) / eps;
                    }
                }
                let Some(step) = solve_normal(&jac, &res, 1e-6)
                    else { break };
                let w = [step[0], step[1], step[2]];
                cams[ci].r = mat_mul3(rodrigues3(w), cam.r);
                cams[ci].t = add(cam.t,
                                 [step[3], step[4], step[5]]);
                if step.iter().all(|s| s.abs() < 1e-10) { break; }
            }
        }
        // 2) Optimasi tiap titik 3D.
        for pi in 0..pts.len() {
            let obs: Vec<(usize, [f64; 2])> = observations.iter()
                .filter(|o| o.1 == pi)
                .map(|o| (o.0, o.2)).collect();
            if obs.len() < 2 { continue; }
            for _ in 0..8 {
                let p = pts[pi];
                let residual = |q: V3| -> Vec<f64> {
                    obs.iter().flat_map(|&(ci, uv)| {
                        let pr = cams[ci].project(q, focal, cx, cy);
                        [pr[0] - uv[0], pr[1] - uv[1]]
                    }).collect()
                };
                let res = residual(p);
                let eps = 1e-6;
                let mut jac = vec![vec![0.0; 3]; res.len()];
                for k in 0..3 {
                    let mut q = p;
                    q[k] += eps;
                    let r2 = residual(q);
                    for i in 0..res.len() {
                        jac[i][k] = (r2[i] - res[i]) / eps;
                    }
                }
                let Some(step) = solve_normal(&jac, &res, 1e-9)
                    else { break };
                pts[pi] = add(p, [step[0], step[1], step[2]]);
                if step.iter().all(|s| s.abs() < 1e-10) { break; }
            }
        }
        let now = rms(&cams, &pts);
        if (prev - now).abs() < 1e-9 { prev = now; break; }
        prev = now;
    }
    Ok(BundleResult { cameras: cams, points: pts,
                      rms_before, rms_after: prev, rounds })
}

// --------------------------------------- TTF kerning + ligature

fn be_u16(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*d.get(o)?, *d.get(o + 1)?]))
}
fn be_i16(d: &[u8], o: usize) -> Option<i16> {
    be_u16(d, o).map(|v| v as i16)
}
fn be_u32(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes([*d.get(o)?, *d.get(o + 1)?,
                             *d.get(o + 2)?, *d.get(o + 3)?]))
}

/// Tabel font yang dibutuhkan layout kerning: cmap, kern format 0,
/// advance hmtx, unitsPerEm.
struct TtfLayout {
    units_per_em: f64,
    cmap: HashMap<u32, u16>,
    kern: HashMap<(u16, u16), i32>,
    advances: Vec<f64>,
}

impl TtfLayout {
    fn parse(font: &[u8]) -> Result<Self, String> {
        // TTC: pakai font pertama.
        let base = if font.get(0..4) == Some(b"ttcf") {
            be_u32(font, 12).ok_or("ttf: header TTC rusak")? as usize
        } else { 0 };
        let n_tables = be_u16(font, base + 4)
            .ok_or("ttf: header rusak")? as usize;
        let mut tables: HashMap<[u8; 4], (usize, usize)> =
            HashMap::new();
        for i in 0..n_tables {
            let o = base + 12 + i * 16;
            let tag = [*font.get(o).ok_or("ttf: direktori rusak")?,
                       *font.get(o + 1).ok_or("ttf: direktori rusak")?,
                       *font.get(o + 2).ok_or("ttf: direktori rusak")?,
                       *font.get(o + 3).ok_or("ttf: direktori rusak")?];
            let off = be_u32(font, o + 8).unwrap_or(0) as usize;
            let len = be_u32(font, o + 12).unwrap_or(0) as usize;
            tables.insert(tag, (off, len));
        }
        let table = |tag: &[u8; 4]| tables.get(tag).copied();
        let (head_off, _) = table(b"head")
            .ok_or("ttf: tabel head tidak ada")?;
        let units_per_em = be_u16(font, head_off + 18)
            .ok_or("ttf: unitsPerEm rusak")? as f64;
        if units_per_em <= 0.0 {
            return Err("ttf: unitsPerEm nol".into());
        }
        let (maxp_off, _) = table(b"maxp")
            .ok_or("ttf: tabel maxp tidak ada")?;
        let num_glyphs = be_u16(font, maxp_off + 4).unwrap_or(0)
            as usize;
        let (hhea_off, _) = table(b"hhea")
            .ok_or("ttf: tabel hhea tidak ada")?;
        let n_hmetrics = be_u16(font, hhea_off + 34).unwrap_or(0)
            as usize;
        let (hmtx_off, _) = table(b"hmtx")
            .ok_or("ttf: tabel hmtx tidak ada")?;
        let mut advances = vec![0.0; num_glyphs.max(1)];
        for gid in 0..num_glyphs {
            let idx = gid.min(n_hmetrics.saturating_sub(1));
            advances[gid] = be_u16(font, hmtx_off + idx * 4)
                .unwrap_or(0) as f64;
        }
        // cmap: pilih subtable format 12, else format 4.
        let (cmap_off, _) = table(b"cmap")
            .ok_or("ttf: tabel cmap tidak ada")?;
        let n_sub = be_u16(font, cmap_off + 2).unwrap_or(0) as usize;
        let mut chosen: Option<(usize, u16)> = None;
        for i in 0..n_sub {
            let rec = cmap_off + 4 + i * 8;
            let sub_off = be_u32(font, rec + 4).unwrap_or(0) as usize;
            let fmt = be_u16(font, cmap_off + sub_off).unwrap_or(0);
            if fmt == 12 {
                chosen = Some((cmap_off + sub_off, 12));
                break;
            }
            if fmt == 4 && chosen.is_none() {
                chosen = Some((cmap_off + sub_off, 4));
            }
        }
        let (sub, fmt) = chosen
            .ok_or("ttf: cmap format 4/12 tidak ada")?;
        let mut cmap = HashMap::new();
        if fmt == 12 {
            let n_groups = be_u32(font, sub + 12).unwrap_or(0) as usize;
            for g in 0..n_groups.min(100_000) {
                let o = sub + 16 + g * 12;
                let (start, end, gid0) = (
                    be_u32(font, o).unwrap_or(0),
                    be_u32(font, o + 4).unwrap_or(0),
                    be_u32(font, o + 8).unwrap_or(0));
                // Batasi rentang raksasa (mis. CJK) agar peta
                // tidak meledak; karakter di luar tetap .notdef.
                if end.saturating_sub(start) > 20_000 { continue; }
                for cp in start..=end {
                    cmap.insert(cp, (gid0 + (cp - start)) as u16);
                }
            }
        } else {
            let seg_x2 = be_u16(font, sub + 6).unwrap_or(0) as usize;
            let seg = seg_x2 / 2;
            let end_off = sub + 14;
            let start_off = end_off + seg_x2 + 2;
            let delta_off = start_off + seg_x2;
            let range_off = delta_off + seg_x2;
            for s in 0..seg {
                let end = be_u16(font, end_off + s * 2).unwrap_or(0)
                    as u32;
                let start = be_u16(font, start_off + s * 2)
                    .unwrap_or(0) as u32;
                let delta = be_i16(font, delta_off + s * 2)
                    .unwrap_or(0) as i32;
                let ro = be_u16(font, range_off + s * 2).unwrap_or(0)
                    as usize;
                if start > end || end - start > 20_000 { continue; }
                for cp in start..=end.min(0xFFFE) {
                    let gid = if ro == 0 {
                        ((cp as i32 + delta) & 0xFFFF) as u16
                    } else {
                        let gi_off = range_off + s * 2 + ro
                            + (cp - start) as usize * 2;
                        let g = be_u16(font, gi_off).unwrap_or(0);
                        if g == 0 { 0 }
                        else { ((g as i32 + delta) & 0xFFFF) as u16 }
                    };
                    if gid != 0 { cmap.insert(cp, gid); }
                }
            }
        }
        // kern format 0 (subtable horizontal).
        let mut kern = HashMap::new();
        if let Some((kern_off, _)) = table(b"kern") {
            let n_sub_k = be_u16(font, kern_off + 2).unwrap_or(0)
                as usize;
            let mut off = kern_off + 4;
            for _ in 0..n_sub_k {
                let length = be_u16(font, off + 2).unwrap_or(0)
                    as usize;
                let coverage = be_u16(font, off + 4).unwrap_or(0);
                let format = coverage >> 8;
                if format == 0 && length >= 14 {
                    let n_pairs = be_u16(font, off + 6).unwrap_or(0)
                        as usize;
                    for i in 0..n_pairs {
                        let o = off + 14 + i * 6;
                        if let (Some(l), Some(r), Some(v)) = (
                            be_u16(font, o), be_u16(font, o + 2),
                            be_i16(font, o + 4)) {
                            kern.insert((l, r), v as i32);
                        }
                    }
                }
                if length == 0 { break; }
                off += length;
            }
        }
        Ok(TtfLayout { units_per_em, cmap, kern, advances })
    }
    fn gid(&self, ch: char) -> u16 {
        self.cmap.get(&(ch as u32)).copied().unwrap_or(0)
    }
    fn advance(&self, gid: u16) -> f64 {
        self.advances.get(gid as usize).copied().unwrap_or(0.0)
    }
}

/// Statistik layout [`text_ttf_mesh_kerned`].
#[derive(Clone, Copy, Debug, Default)]
pub struct TtfKernStats {
    pub kern_pairs_applied: usize,
    pub ligatures_applied: usize,
    /// Lebar baris terpanjang hasil layout (satuan dunia).
    pub width: f64,
}

/// Mesh teks TTF dengan kerning tabel `kern` (format 0) dan
/// ligature umum ff/fi/fl/ffi/ffl (codepoint U+FB00..FB04 bila
/// font menyediakannya di cmap; GSUB tidak diparse — jujur).
/// Layout per glyph memakai advance hmtx + nilai kern pasangan,
/// outline tiap glyph dari `perbaikan2_media::text_ttf_mesh`.
/// Font tanpa tabel kern tetap jalan (kerning nol).
pub fn text_ttf_mesh_kerned(name: &str, font: &[u8], text: &str,
                            height: f64, depth: f64)
    -> Result<(Mesh, TtfKernStats), String> {
    let layout = TtfLayout::parse(font)?;
    let scale = height / layout.units_per_em;
    let ligatures: [(&str, char); 5] = [
        ("ffi", '\u{FB03}'), ("ffl", '\u{FB04}'),
        ("ff", '\u{FB00}'), ("fi", '\u{FB01}'), ("fl", '\u{FB02}'),
    ];
    let mut stats = TtfKernStats::default();
    let mut mesh = Mesh::new(if name.is_empty() { "teks" } else { name });
    let mut pen_x = 0.0f64;
    let mut pen_y = 0.0f64;
    let mut prev_gid: Option<u16> = None;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\n' {
            stats.width = stats.width.max(pen_x);
            pen_x = 0.0;
            pen_y -= height * 1.2;
            prev_gid = None;
            i += 1;
            continue;
        }
        if ch == '\r' { i += 1; continue; }
        // Ligature terpanjang yang didukung font.
        let mut unit: String = ch.to_string();
        let mut consumed = 1usize;
        for (pat, lig) in ligatures {
            let pat_chars: Vec<char> = pat.chars().collect();
            if i + pat_chars.len() <= chars.len()
                && chars[i..i + pat_chars.len()] == pat_chars[..]
                && layout.gid(lig) != 0 {
                unit = lig.to_string();
                consumed = pat_chars.len();
                stats.ligatures_applied += 1;
                break;
            }
        }
        let unit_char = unit.chars().next().unwrap();
        let gid = if ch == '\t' { layout.gid(' ') }
                  else { layout.gid(unit_char) };
        if let Some(prev) = prev_gid {
            if let Some(&kv) = layout.kern.get(&(prev, gid)) {
                if kv != 0 {
                    pen_x += kv as f64 * scale;
                    stats.kern_pairs_applied += 1;
                }
            }
        }
        if ch != ' ' && ch != '\t' {
            match crate::perbaikan2_media::text_ttf_mesh(
                name, font, &unit, height, depth) {
                Ok(mut glyph) => {
                    glyph.translate([pen_x, pen_y, 0.0]);
                    mesh.merge(&glyph);
                }
                Err(e) if e.contains("tidak menghasilkan outline") => {}
                Err(e) => return Err(e),
            }
        }
        let adv = if ch == '\t' {
            layout.advance(gid) * scale * 4.0
        } else {
            layout.advance(gid) * scale
        };
        pen_x += adv;
        prev_gid = Some(gid);
        i += consumed;
    }
    stats.width = stats.width.max(pen_x);
    if mesh.faces.is_empty() {
        return Err("teks tidak menghasilkan outline \
                    (kosong/hanya spasi?)".into());
    }
    Ok((mesh, stats))
}

// ------------------------------------------------ USD animasi penuh

fn usd_name3(s: &str) -> String {
    let mut out: String = s.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c }
             else { '_' })
        .collect();
    if out.chars().next().map(|c| c.is_ascii_digit())
        .unwrap_or(true) {
        out = format!("_{}", out);
    }
    out
}

/// Terapkan animasi material (kanal `matcolor`, `matemission`,
/// `matroughness`, `matmetallic` dari keyframe DSL) pada scene
/// hasil `anim::evaluate` di frame tertentu.
pub fn apply_material_anim(evaluated: &mut Scene, source: &Scene,
                           frame: f64) {
    for obj in &mut evaluated.objects {
        if let Some(v) = source.anim.sample3(&obj.name, "matcolor",
                                             frame) {
            obj.color = v;
        }
        if let Some(v) = source.anim.sample3(&obj.name,
                                             "matemission", frame) {
            obj.emission = v;
        }
        if let Some(v) = source.anim.sample(&obj.name,
                                            "matroughness", frame)
            .and_then(|s| s.first().copied()) {
            obj.roughness = v.clamp(0.0, 1.0);
        }
        if let Some(v) = source.anim.sample(&obj.name,
                                            "matmetallic", frame)
            .and_then(|s| s.first().copied()) {
            obj.metallic = v.clamp(0.0, 1.0);
        }
    }
}

fn time_samples3(track: Option<&crate::anim::Track>,
                 fmt: &dyn Fn(&[f64]) -> String) -> Option<String> {
    let track = track?;
    if track.keys.is_empty() { return None; }
    let parts: Vec<String> = track.keys.iter()
        .map(|k| format!("{}: {}", k.frame, fmt(&k.values)))
        .collect();
    Some(format!("{{ {} }}", parts.join(", ")))
}

/// USDA lengkap: mesh + material UsdPreviewSurface dengan
/// timeSamples animasi material (diffuseColor/roughness/metallic/
/// emissiveColor), xform timeSamples objek (translate delta loc,
/// rotateXYZ, scale), dan kamera lengkap (translate, rotateXYZ
/// dari look-at, focalLength — semua timeSamples bila ada track).
/// Nilai statis ditulis sebelum timeSamples agar parser USDA
/// sendiri (`stage6::from_usda`) tetap membaca nilai awal.
/// USDC biner tidak ditulis (format crate biner kompleks dengan
/// kompresi + tabel string; di luar cakupan jujur proyek ini) —
/// ekspor `.usdc` ditolak jelas di DSL.
pub fn to_usda_full(scene: &Scene) -> String {
    let a = &scene.anim;
    let mut s = format!(
        "#usda 1.0\n(\n    defaultPrim = \"World\"\n    \
         upAxis = \"Z\"\n    startTimeCode = {}\n    \
         endTimeCode = {}\n    timeCodesPerSecond = {}\n)\n\n\
         def Xform \"World\"\n{{\n",
        a.frame_start, a.frame_end, a.fps);
    let v3 = |vals: &[f64]| format!("({:.6}, {:.6}, {:.6})",
        vals.first().copied().unwrap_or(0.0),
        vals.get(1).copied().unwrap_or(0.0),
        vals.get(2).copied().unwrap_or(0.0));
    for o in &scene.objects {
        let name = usd_name3(&o.name);
        s.push_str(&format!("    def Mesh \"{}\"\n    {{\n", name));
        let (lo, hi) = o.mesh.bbox();
        s.push_str(&format!(
            "        float3[] extent = [({:.4}, {:.4}, {:.4}), \
             ({:.4}, {:.4}, {:.4})]\n",
            lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]));
        s.push_str("        int[] faceVertexCounts = [");
        s.push_str(&vec!["3"; o.mesh.faces.len()].join(", "));
        s.push_str("]\n        int[] faceVertexIndices = [");
        let idx: Vec<String> = o.mesh.faces.iter()
            .flat_map(|f| f.iter().map(|i| i.to_string())).collect();
        s.push_str(&idx.join(", "));
        s.push_str("]\n        point3f[] points = [");
        let pts: Vec<String> = o.mesh.vertices.iter()
            .map(|v| format!("({:.6}, {:.6}, {:.6})",
                             v[0], v[1], v[2]))
            .collect();
        s.push_str(&pts.join(", "));
        s.push_str("]\n");
        let normals = o.mesh.vertex_normals();
        s.push_str("        normal3f[] normals = [");
        let ns: Vec<String> = normals.iter()
            .map(|v| format!("({:.6}, {:.6}, {:.6})",
                             v[0], v[1], v[2]))
            .collect();
        s.push_str(&ns.join(", "));
        s.push_str("] (\n            interpolation = \"vertex\"\n        )\n");
        if o.mesh.has_face_uvs() {
            // UV per-corner: primvar faceVarying, urutan corner
            // sejajar faceVertexIndices (seam utuh).
            s.push_str("        texCoord2f[] primvars:st = [");
            let uvs: Vec<String> = o.mesh.face_uvs.iter()
                .flat_map(|fu| fu.iter())
                .map(|u| format!("({:.6}, {:.6})", u[0], u[1]))
                .collect();
            s.push_str(&uvs.join(", "));
            s.push_str("] (\n            interpolation = \"faceVarying\"\n        )\n");
        } else if o.mesh.uvs.len() == o.mesh.vertices.len()
            && !o.mesh.uvs.is_empty() {
            s.push_str("        texCoord2f[] primvars:st = [");
            let uvs: Vec<String> = o.mesh.uvs.iter()
                .map(|u| format!("({:.6}, {:.6})", u[0], u[1]))
                .collect();
            s.push_str(&uvs.join(", "));
            s.push_str("] (\n            interpolation = \"vertex\"\n        )\n");
        }
        // Xform animasi objek: points sudah koordinat dunia rest,
        // translate = delta loc; rotate/scale mengelilingi pivot
        // centroid (xformOp:translate:pivot).
        let pivot = o.mesh.centroid();
        let mut ops: Vec<&str> = Vec::new();
        if let Some(ts) = time_samples3(a.track(&o.name, "loc"), &v3) {
            s.push_str(&format!(
                "        double3 xformOp:translate.timeSamples = {}\n",
                ts));
            ops.push("xformOp:translate");
        }
        if let Some(ts) = time_samples3(a.track(&o.name, "rot"), &v3) {
            s.push_str(&format!(
                "        float3 xformOp:rotateXYZ.timeSamples = {}\n",
                ts));
            ops.push("xformOp:rotateXYZ");
        }
        if let Some(ts) = time_samples3(a.track(&o.name, "scale"),
                                        &v3) {
            s.push_str(&format!(
                "        float3 xformOp:scale.timeSamples = {}\n", ts));
            ops.push("xformOp:scale");
        }
        if !ops.is_empty() {
            s.push_str(&format!(
                "        double3 xformOp:translate:pivot = \
                 ({:.6}, {:.6}, {:.6})\n",
                pivot[0], pivot[1], pivot[2]));
            let mut order = vec!["xformOp:translate:pivot"];
            order.extend(ops.iter().copied());
            order.push("!invert!xformOp:translate:pivot");
            s.push_str(&format!(
                "        uniform token[] xformOpOrder = [{}]\n",
                order.iter().map(|o| format!("\"{}\"", o))
                    .collect::<Vec<_>>().join(", ")));
        }
        s.push_str(&format!(
            "        rel material:binding = </World/{}_material>\n    }}\n",
            name));
        // Material + animasi material.
        s.push_str(&format!(
            "    def Material \"{}_material\"\n    {{\n        \
             token outputs:surface.connect = \
             </World/{}_material/Preview.outputs:surface>\n        \
             def Shader \"Preview\"\n        {{\n            \
             uniform token info:id = \"UsdPreviewSurface\"\n            \
             color3f inputs:diffuseColor = ({:.4}, {:.4}, {:.4})\n",
            name, name, o.color[0], o.color[1], o.color[2]));
        if let Some(ts) = time_samples3(
            a.track(&o.name, "matcolor"), &v3) {
            s.push_str(&format!(
                "            color3f inputs:diffuseColor.timeSamples \
                 = {}\n", ts));
        }
        s.push_str(&format!(
            "            float inputs:roughness = {:.4}\n",
            o.roughness));
        if let Some(ts) = time_samples3(
            a.track(&o.name, "matroughness"),
            &|vals: &[f64]| format!("{:.6}",
                vals.first().copied().unwrap_or(0.6))) {
            s.push_str(&format!(
                "            float inputs:roughness.timeSamples = {}\n",
                ts));
        }
        s.push_str(&format!(
            "            float inputs:metallic = {:.4}\n", o.metallic));
        if let Some(ts) = time_samples3(
            a.track(&o.name, "matmetallic"),
            &|vals: &[f64]| format!("{:.6}",
                vals.first().copied().unwrap_or(0.0))) {
            s.push_str(&format!(
                "            float inputs:metallic.timeSamples = {}\n",
                ts));
        }
        s.push_str(&format!(
            "            color3f inputs:emissiveColor = \
             ({:.4}, {:.4}, {:.4})\n",
            o.emission[0], o.emission[1], o.emission[2]));
        if let Some(ts) = time_samples3(
            a.track(&o.name, "matemission"), &v3) {
            s.push_str(&format!(
                "            color3f inputs:emissiveColor.timeSamples \
                 = {}\n", ts));
        }
        s.push_str("            token outputs:surface\n        }\n    }\n");
    }
    // Kamera lengkap: statis + timeSamples translate/rotate/focal.
    let c = &scene.camera;
    let focal = |fov: f64| 18.0 / (fov.to_radians() / 2.0)
        .tan().max(1e-6);
    let euler = |pos: V3, look: V3| -> V3 {
        // Basis kamera (kanan, atas, -maju) -> Euler XYZ derajat.
        let fwd = norm(sub(look, pos));
        let fwd = if len(fwd) == 0.0 { [0.0, 1.0, 0.0] } else { fwd };
        let mut right = norm(cross(fwd, c.up));
        if len(right) == 0.0 { right = [1.0, 0.0, 0.0]; }
        let up = cross(right, fwd);
        // Matriks kolom [right, up, -fwd], baris-major m[row][col].
        let m = [[right[0], up[0], -fwd[0]],
                 [right[1], up[1], -fwd[1]],
                 [right[2], up[2], -fwd[2]]];
        // R = Rx * Ry * Rz (konvensi rotateXYZ USD).
        let sy = (-m[0][2]).clamp(-1.0, 1.0);
        let y = sy.asin();
        let (x, z) = if y.cos().abs() > 1e-9 {
            (m[1][2].atan2(m[2][2]), m[0][1].atan2(m[0][0]))
        } else {
            ((-m[2][1]).atan2(m[1][1]), 0.0)
        };
        [x.to_degrees(), y.to_degrees(), z.to_degrees()]
    };
    let e0 = euler(c.position, c.target);
    s.push_str(&format!(
        "    def Camera \"Camera\"\n    {{\n        \
         float focalLength = {:.3}\n",
        focal(c.fov_deg)));
    if let Some(ts) = time_samples3(a.track("camera", "fov"),
        &|vals: &[f64]| format!("{:.4}",
            focal(vals.first().copied().unwrap_or(50.0)))) {
        s.push_str(&format!(
            "        float focalLength.timeSamples = {}\n", ts));
    }
    s.push_str(&format!(
        "        double3 xformOp:translate = ({:.6}, {:.6}, {:.6})\n",
        c.position[0], c.position[1], c.position[2]));
    if let Some(ts) = time_samples3(a.track("camera", "loc"), &v3) {
        s.push_str(&format!(
            "        double3 xformOp:translate.timeSamples = {}\n",
            ts));
    }
    s.push_str(&format!(
        "        float3 xformOp:rotateXYZ = ({:.4}, {:.4}, {:.4})\n",
        e0[0], e0[1], e0[2]));
    // Rotate timeSamples dari pasangan keyframe loc/look.
    let mut frames: Vec<f64> = Vec::new();
    for ch in ["loc", "look"] {
        if let Some(t) = a.track("camera", ch) {
            for k in &t.keys {
                if !frames.iter().any(|f| (f - k.frame).abs() < 1e-9) {
                    frames.push(k.frame);
                }
            }
        }
    }
    if !frames.is_empty() {
        frames.sort_by(|x, y| x.partial_cmp(y)
            .unwrap_or(std::cmp::Ordering::Equal));
        let parts: Vec<String> = frames.iter().map(|&f| {
            let pos = a.sample3("camera", "loc", f)
                .unwrap_or(c.position);
            let look = a.sample3("camera", "look", f)
                .unwrap_or(c.target);
            let e = euler(pos, look);
            format!("{}: ({:.4}, {:.4}, {:.4})", f, e[0], e[1], e[2])
        }).collect();
        s.push_str(&format!(
            "        float3 xformOp:rotateXYZ.timeSamples = \
             {{ {} }}\n", parts.join(", ")));
    }
    s.push_str(
        "        uniform token[] xformOpOrder = \
         [\"xformOp:translate\", \"xformOp:rotateXYZ\"]\n");
    s.push_str(&format!(
        "        # sculpta:lookAt = ({:.6}, {:.6}, {:.6}) fov = {:.3}\n    }}\n",
        c.target[0], c.target[1], c.target[2], c.fov_deg));
    s.push_str("}\n");
    s
}

// --------------------------------------------- boolean fitur tipis

/// Boolean dengan operan dipusatkan ke origin sebelum CSG lalu
/// digeser kembali. Epsilon CSG berskala diagonal model +
/// magnitudo koordinat; memusatkan menghilangkan suku magnitudo
/// sehingga fitur tipis (dinding/celah) pada model jauh dari
/// origin yang tadinya di bawah eps dan ter-snap hilang kini
/// bertahan selama ketebalannya di atas ~1e-8 x diagonal model.
/// Fitur lebih tipis dari itu tetap ter-snap (batas jujur BSP
/// f64 proyek ini) — hasil tetap manifold, volume menyimpang
/// paling besar sekitar eps x luas muka.
pub fn boolean_thin(a: &Mesh, b: &Mesh, op: BoolOp, name: &str)
    -> Mesh {
    let (alo, ahi) = a.bbox();
    let (blo, bhi) = b.bbox();
    let center = [
        (alo[0].min(blo[0]) + ahi[0].max(bhi[0])) / 2.0,
        (alo[1].min(blo[1]) + ahi[1].max(bhi[1])) / 2.0,
        (alo[2].min(blo[2]) + ahi[2].max(bhi[2])) / 2.0,
    ];
    if len(center) < 1e-12 {
        return boolean(a, b, op, name);
    }
    let mut a2 = a.clone();
    let mut b2 = b.clone();
    a2.translate(scale(center, -1.0));
    b2.translate(scale(center, -1.0));
    let mut out = boolean(&a2, &b2, op, name);
    out.translate(center);
    out
}

// --------------------------------- USDA import per-corner (p4)

/// Baca USDA dengan `primvars:st` faceVarying (UV per-corner)
/// maupun vertex: `def Mesh` -> objek, points +
/// faceVertexIndices (segitiga; poligon di-fan), st faceVarying
/// (3 per face, urutan corner) menjadi `face_uvs`, st vertex
/// menjadi `uvs` + perluasan per-corner. Transform/material/
/// animasi USDA tidak dibaca di sini (itu `stage6::from_usda`
/// untuk file tanpa faceVarying) — keterbatasan jujur.
pub fn from_usda_corners(text: &str) -> Result<Vec<Object>, String> {
    fn bracket<'a>(body: &'a str, key: &str) -> Option<&'a str> {
        let p = body.find(key)?;
        let rest = &body[p + key.len()..];
        let a = rest.find('[')?;
        let b = rest.find(']')?;
        if b < a { return None; }
        Some(&rest[a + 1..b])
    }
    fn floats(src: &str) -> Vec<f64> {
        src.split(|c: char| !(c.is_ascii_digit() || c == '-'
                              || c == '.' || c == 'e' || c == 'E'
                              || c == '+'))
            .filter(|t| !t.is_empty() && *t != "-" && *t != "+")
            .filter_map(|t| t.parse::<f64>().ok())
            .collect()
    }
    let mut objects = Vec::new();
    let mut rest = text;
    while let Some(p) = rest.find("def Mesh") {
        rest = &rest[p + "def Mesh".len()..];
        let Some(q1) = rest.find('"') else { break };
        let Some(q2) = rest[q1 + 1..].find('"') else { break };
        let name = rest[q1 + 1..q1 + 1 + q2].to_string();
        let Some(brace) = rest.find('{') else { break };
        // Badan blok: cocokkan kurung kurawal.
        let mut depth = 0i32;
        let mut end = rest.len();
        for (i, c) in rest[brace..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 { end = brace + i; break; }
                }
                _ => {}
            }
        }
        let body = &rest[brace..end];
        rest = &rest[end..];
        let pts = bracket(body, "points").map(floats)
            .unwrap_or_default();
        let idx = bracket(body, "faceVertexIndices").map(floats)
            .unwrap_or_default();
        let counts = bracket(body, "faceVertexCounts").map(floats)
            .unwrap_or_default();
        if pts.len() < 9 || idx.len() < 3 { continue; }
        let mut mesh = Mesh::new(&name);
        for c in pts.chunks_exact(3) {
            mesh.push_vert([c[0], c[1], c[2]]);
        }
        // st: faceVarying bila jumlah = corner total, vertex bila
        // jumlah = vertex.
        let st = bracket(body, "primvars:st").map(floats)
            .unwrap_or_default();
        let st_pairs: Vec<[f64; 2]> = st.chunks_exact(2)
            .map(|c| [c[0], c[1]]).collect();
        let face_varying = body.contains("faceVarying")
            || st_pairs.len() == idx.len();
        let mut face_uvs: Vec<[[f64; 2]; 3]> = Vec::new();
        let mut cursor = 0usize;
        let counts: Vec<usize> = if counts.is_empty() {
            vec![3; idx.len() / 3]
        } else {
            counts.iter().map(|c| *c as usize).collect()
        };
        for &cnt in &counts {
            if cnt < 3 || cursor + cnt > idx.len() { break; }
            let poly = &idx[cursor..cursor + cnt];
            for i in 1..cnt - 1 {
                mesh.push_face(poly[0] as u32, poly[i] as u32,
                               poly[i + 1] as u32, 0);
                if face_varying && st_pairs.len() >= cursor + cnt {
                    face_uvs.push([st_pairs[cursor],
                                   st_pairs[cursor + i],
                                   st_pairs[cursor + i + 1]]);
                }
            }
            cursor += cnt;
        }
        if mesh.faces.is_empty() { continue; }
        if face_varying && face_uvs.len() == mesh.faces.len()
            && !face_uvs.is_empty() {
            mesh.face_uvs = face_uvs;
            mesh.sync_vertex_uvs_from_corners();
        } else if st_pairs.len() == mesh.vertices.len() {
            mesh.uvs = st_pairs;
            mesh.sync_face_uvs_from_vertex();
        }
        mesh.compact();
        if mesh.has_face_uvs() {
            mesh.sync_vertex_uvs_from_corners();
        }
        objects.push(Object::new(&name, mesh));
    }
    if objects.is_empty() {
        return Err("USDA: tidak ada def Mesh terbaca".into());
    }
    Ok(objects)
}

// -------------------------------- FBX binary penuh (perbaikan4)
//
// Penulis FBX 7400 sendiri (node/properti ditulis dari nol,
// array tanpa kompresi) melengkapi `perbaikan2::to_fbx_binary`
// dengan: tekstur tertanam (Video Content PNG + Texture ->
// Material "DiffuseColor", UV layer per-corner), skinning
// (Model LimbNode tulang berorientasi Y ke tail + NodeAttribute
// Skeleton, Deformer Skin + Cluster per tulang dengan
// Transform/TransformLink/TransformAssociateModel, Pose
// BindPose), blendshape (Geometry Shape + Deformer BlendShape
// + BlendShapeChannel DeformPercent/FullWeights, animasi
// DeformPercent), dan easing kurva (KeyAttrFlags cubic/
// constant + KeyAttrDataFloat tangent dari `Ease::end_slopes`).
//
// Keterbatasan jujur: importer Blender mengasumsikan interpolasi
// linear (tangent cubic untuk pembaca FBX SDK/Maya); animasi
// kamera tidak ditulis (kamera statis); tekstur checker/noise
// dibake jadi PNG 128px (aproksimasi pola render), tekstur
// Image ditiling bulat 1..4x; bobot skin ditulis apa adanya
// (tidak dinormalisasi ulang); parenting objek didukung
// (Model bersarang), transform induk rest diasumsikan
// translasi pivot (rotasi/skala induk beranimasi ikut lewat
// hierarki Model seperti semantik evaluate).

#[derive(Clone)]
enum F4Prop {
    I32(i32),
    I64(i64),
    F64(f64),
    Str(String),
    Raw(Vec<u8>),
    F64Arr(Vec<f64>),
    F32Arr(Vec<f32>),
    I32Arr(Vec<i32>),
    I64Arr(Vec<i64>),
}

#[derive(Clone)]
struct F4Node {
    name: String,
    props: Vec<F4Prop>,
    children: Vec<F4Node>,
}

fn f4(name: &str, props: Vec<F4Prop>, children: Vec<F4Node>)
    -> F4Node {
    F4Node { name: name.into(), props, children }
}
fn f4s(s: &str) -> F4Prop { F4Prop::Str(s.into()) }
fn f4i(v: i32) -> F4Prop { F4Prop::I32(v) }
fn f4l(v: i64) -> F4Prop { F4Prop::I64(v) }
fn f4d(v: f64) -> F4Prop { F4Prop::F64(v) }
fn f4_leaf_i(name: &str, v: i32) -> F4Node {
    f4(name, vec![f4i(v)], vec![])
}
fn f4_leaf_s(name: &str, v: &str) -> F4Node {
    f4(name, vec![f4s(v)], vec![])
}
fn f4_p70(name: &str, typ: &str, label: &str, flags: &str,
          vals: Vec<F4Prop>) -> F4Node {
    let mut props = vec![f4s(name), f4s(typ), f4s(label),
                         f4s(flags)];
    props.extend(vals);
    f4("P", props, vec![])
}
fn f4_p70_v3(name: &str, typ: &str, flags: &str, v: V3) -> F4Node {
    f4_p70(name, typ, "", flags, vec![f4d(v[0]), f4d(v[1]),
                                      f4d(v[2])])
}
fn f4_props70(children: Vec<F4Node>) -> F4Node {
    f4("Properties70", vec![], children)
}
fn f4_name_class(name: &str, class: &str) -> String {
    format!("{}\0\u{1}{}", name, class)
}

fn f4_prop_bytes(p: &F4Prop, out: &mut Vec<u8>) {
    fn array_bytes(kind: u8, count: usize, raw: &[u8],
                   out: &mut Vec<u8>) {
        out.push(kind);
        out.extend_from_slice(&(count as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes()); // tanpa zlib
        out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        out.extend_from_slice(raw);
    }
    match p {
        F4Prop::I32(v) => {
            out.push(b'I');
            out.extend_from_slice(&v.to_le_bytes());
        }
        F4Prop::I64(v) => {
            out.push(b'L');
            out.extend_from_slice(&v.to_le_bytes());
        }
        F4Prop::F64(v) => {
            out.push(b'D');
            out.extend_from_slice(&v.to_le_bytes());
        }
        F4Prop::Str(s) => {
            out.push(b'S');
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        F4Prop::Raw(b) => {
            out.push(b'R');
            out.extend_from_slice(&(b.len() as u32).to_le_bytes());
            out.extend_from_slice(b);
        }
        F4Prop::F64Arr(a) => {
            let mut raw = Vec::with_capacity(a.len() * 8);
            for v in a { raw.extend_from_slice(&v.to_le_bytes()); }
            array_bytes(b'd', a.len(), &raw, out);
        }
        F4Prop::F32Arr(a) => {
            let mut raw = Vec::with_capacity(a.len() * 4);
            for v in a { raw.extend_from_slice(&v.to_le_bytes()); }
            array_bytes(b'f', a.len(), &raw, out);
        }
        F4Prop::I32Arr(a) => {
            let mut raw = Vec::with_capacity(a.len() * 4);
            for v in a { raw.extend_from_slice(&v.to_le_bytes()); }
            array_bytes(b'i', a.len(), &raw, out);
        }
        F4Prop::I64Arr(a) => {
            let mut raw = Vec::with_capacity(a.len() * 8);
            for v in a { raw.extend_from_slice(&v.to_le_bytes()); }
            array_bytes(b'l', a.len(), &raw, out);
        }
    }
}

fn f4_node_bytes(node: &F4Node, start: usize) -> Vec<u8> {
    let mut props = Vec::new();
    for p in &node.props { f4_prop_bytes(p, &mut props); }
    let header = 4 + 4 + 4 + 1 + node.name.len();
    let mut children = Vec::new();
    if !node.children.is_empty() {
        let mut off = start + header + props.len();
        for c in &node.children {
            let b = f4_node_bytes(c, off);
            off += b.len();
            children.extend_from_slice(&b);
        }
        children.extend_from_slice(&[0u8; 13]);
    }
    let end = start + header + props.len() + children.len();
    let mut out = Vec::new();
    out.extend_from_slice(&(end as u32).to_le_bytes());
    out.extend_from_slice(&(node.props.len() as u32).to_le_bytes());
    out.extend_from_slice(&(props.len() as u32).to_le_bytes());
    out.push(node.name.len() as u8);
    out.extend_from_slice(node.name.as_bytes());
    out.extend_from_slice(&props);
    out.extend_from_slice(&children);
    out
}

/// Matriks 4x4 row-major -> array FBX kolom-mayor.
fn f4_mat_array(m: &crate::anim::Mat4) -> Vec<f64> {
    let mut out = vec![0.0; 16];
    for col in 0..4 {
        for row in 0..4 { out[col * 4 + row] = m[row * 4 + col]; }
    }
    out
}
fn f4_mat_inverse(m: &crate::anim::Mat4) -> crate::anim::Mat4 {
    // Invers umum 4x4 via Gauss-Jordan (matriks affine kita).
    let mut a = [[0.0f64; 8]; 4];
    for r in 0..4 {
        for c in 0..4 { a[r][c] = m[r * 4 + c]; }
        a[r][4 + r] = 1.0;
    }
    for col in 0..4 {
        let piv = (col..4).max_by(|&x, &y| {
            a[x][col].abs().partial_cmp(&a[y][col].abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        }).unwrap_or(col);
        a.swap(col, piv);
        let d = a[col][col];
        if d.abs() < 1e-15 { continue; }
        for c in 0..8 { a[col][c] /= d; }
        for r in 0..4 {
            if r != col {
                let f = a[r][col];
                for c in 0..8 { a[r][c] -= f * a[col][c]; }
            }
        }
    }
    let mut out = [0.0; 16];
    for r in 0..4 {
        for c in 0..4 { out[r * 4 + c] = a[r][4 + c]; }
    }
    out
}
/// Euler derajat R = Rz*Ry*Rx dari matriks rotasi murni.
fn f4_euler_deg(m: &crate::anim::Mat4) -> V3 {
    let sy = (-m[8]).clamp(-1.0, 1.0);
    let y = sy.asin();
    let (x, z) = if y.cos().abs() > 1e-9 {
        (m[9].atan2(m[10]), m[4].atan2(m[0]))
    } else {
        (m[6].atan2(m[5]), 0.0)
    };
    [x.to_degrees(), y.to_degrees(), z.to_degrees()]
}
/// Matriks rest tulang: T(head) * R, kolom Y R = arah
/// head->tail (konvensi bone Blender/FBX).
fn f4_bone_rest_matrix(bone: &crate::anim::Bone)
    -> crate::anim::Mat4 {
    let dir = sub(bone.tail, bone.head);
    let y = if len(dir) < 1e-12 { [0.0, 0.0, 1.0] }
            else { norm(dir) };
    let helper = if y[2].abs() < 0.9 { [0.0, 0.0, 1.0] }
                 else { [1.0, 0.0, 0.0] };
    let x = norm(cross(y, helper));
    let z = cross(x, y);
    let mut m = crate::anim::mat_identity();
    for row in 0..3 {
        m[row * 4] = x[row];
        m[row * 4 + 1] = y[row];
        m[row * 4 + 2] = z[row];
    }
    m[3] = bone.head[0];
    m[7] = bone.head[1];
    m[11] = bone.head[2];
    m
}

fn f4_srgb_byte(v: f64) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.0031308 { v * 12.92 }
            else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0).round() as u8
}

/// Bake tekstur objek jadi PNG tertanam. None bila Texture::None.
fn f4_texture_png(o: &Object) -> Option<(String, Vec<u8>, usize, usize)> {
    let (w, h, rgb): (usize, usize, Vec<u8>) = match &o.texture {
        Texture::None => return None,
        Texture::Image { width, height, pixels, scale } => {
            if *width == 0 || *height == 0
                || pixels.len() < width * height {
                return None;
            }
            let rep = scale.round().clamp(1.0, 4.0) as usize;
            let (w, h) = (width * rep, height * rep);
            let mut rgb = Vec::with_capacity(w * h * 3);
            for row in 0..h {
                for col in 0..w {
                    let p = pixels[(row % height) * width
                                   + (col % width)];
                    rgb.extend_from_slice(&[f4_srgb_byte(p[0]),
                        f4_srgb_byte(p[1]), f4_srgb_byte(p[2])]);
                }
            }
            (w, h, rgb)
        }
        Texture::ImageAlpha { width, height, pixels, scale } => {
            // RGB di-bake seperti Image; alpha ditanam terpisah
            // di bawah sebagai PNG RGBA.
            if *width == 0 || *height == 0
                || pixels.len() < width * height {
                return None;
            }
            let rep = scale.round().clamp(1.0, 4.0) as usize;
            let (w, h) = (width * rep, height * rep);
            let mut rgb = Vec::with_capacity(w * h * 3);
            for row in 0..h {
                for col in 0..w {
                    let p = pixels[(row % height) * width
                                   + (col % width)];
                    rgb.extend_from_slice(&[f4_srgb_byte(p[0]),
                        f4_srgb_byte(p[1]), f4_srgb_byte(p[2])]);
                }
            }
            (w, h, rgb)
        }
        Texture::Checker { scale, color2 } => {
            let (w, h) = (128usize, 128usize);
            let cells = scale.round().clamp(1.0, 32.0) as usize;
            let mut rgb = Vec::with_capacity(w * h * 3);
            for row in 0..h {
                for col in 0..w {
                    let cx = col * cells / w;
                    let cy = row * cells / h;
                    let c = if (cx + cy) % 2 == 0 { o.color }
                            else { *color2 };
                    rgb.extend_from_slice(&[f4_srgb_byte(c[0]),
                        f4_srgb_byte(c[1]), f4_srgb_byte(c[2])]);
                }
            }
            (w, h, rgb)
        }
        Texture::Noise { scale, color2 } => {
            let (w, h) = (128usize, 128usize);
            let mut rgb = Vec::with_capacity(w * h * 3);
            for row in 0..h {
                for col in 0..w {
                    let n = fbm3([col as f64 / w as f64 * scale,
                                  row as f64 / h as f64 * scale,
                                  0.5], 1.0);
                    let c = [color2[0] + (o.color[0] - color2[0]) * n,
                             color2[1] + (o.color[1] - color2[1]) * n,
                             color2[2] + (o.color[2] - color2[2]) * n];
                    rgb.extend_from_slice(&[f4_srgb_byte(c[0]),
                        f4_srgb_byte(c[1]), f4_srgb_byte(c[2])]);
                }
            }
            (w, h, rgb)
        }
    };
    let png = match &o.texture {
        Texture::ImageAlpha { width, height, pixels, scale } => {
            let rep = scale.round().clamp(1.0, 4.0) as usize;
            let mut rgba = Vec::with_capacity(w * h * 4);
            for row in 0..h {
                for col in 0..w {
                    let i = (row * w + col) * 3;
                    rgba.extend_from_slice(&rgb[i..i + 3]);
                    let _ = rep;
                    let p = pixels[(row % height) * width
                                   + (col % width)];
                    rgba.push((p[3].clamp(0.0, 1.0) * 255.0).round() as u8);
                }
            }
            crate::render::encode_png_rgba(w, h, &rgba)
        }
        _ => crate::render::encode_png(w, h, &rgb),
    };
    Some((format!("{}_texture.png", o.name), png, w, h))
}

struct F4Key {
    frame: f64,
    value: f64,
    ease: Ease,
}
struct F4Channel {
    target: i64,
    prop: &'static str,
    node_name: String,
    axes: Vec<(String, Vec<F4Key>)>,
}

/// AnimationCurve dengan easing: flags cubic/constant/linear +
/// tangent data (slope kanan, slope kiri key berikut, weight
/// 1/3, 1/3) per grup key berurutan berflags sama.
fn f4_anim_curve(id: i64, keys: &[F4Key], fps: f64,
                 frame_start: f64) -> F4Node {
    const KTIME: f64 = 46186158000.0;
    let times: Vec<i64> = keys.iter().map(|k| {
        ((k.frame - frame_start) / fps * KTIME).round() as i64
    }).collect();
    let vals: Vec<f32> = keys.iter().map(|k| k.value as f32).collect();
    // Flags + tangent per key.
    let mut flags: Vec<i32> = Vec::new();
    let mut tangents: Vec<[f32; 4]> = Vec::new();
    for i in 0..keys.len() {
        let ease = keys[i].ease;
        let flag = match ease {
            Ease::Constant => 2 | 256 | 8192 | 16384,
            Ease::Linear => 4 | 256 | 8192 | 16384,
            _ => 8 | 1024 | 8192 | 16384,
        };
        flags.push(flag);
        // Slope segmen i (value/detik) di kedua ujungnya.
        let (s0, s1) = if i + 1 < keys.len() {
            let dt = ((keys[i + 1].frame - keys[i].frame) / fps)
                .max(1e-9);
            let dv = keys[i + 1].value - keys[i].value;
            let (a, b) = ease.end_slopes();
            (a * dv / dt, b * dv / dt)
        } else if i > 0 {
            let dt = ((keys[i].frame - keys[i - 1].frame) / fps)
                .max(1e-9);
            let dv = keys[i].value - keys[i - 1].value;
            let (_, b) = keys[i - 1].ease.end_slopes();
            (b * dv / dt, b * dv / dt)
        } else { (0.0, 0.0) };
        tangents.push([s0 as f32, s1 as f32, 1.0 / 3.0, 1.0 / 3.0]);
    }
    // Grup berurutan: flags sama DAN tangent sama (linear/
    // constant tangent diabaikan pembaca, jadi boleh digabung).
    let mut g_flags: Vec<i32> = Vec::new();
    let mut g_data: Vec<f32> = Vec::new();
    let mut g_ref: Vec<i32> = Vec::new();
    for i in 0..keys.len() {
        let mergeable = flags[i] != (8 | 1024 | 8192 | 16384);
        if mergeable && g_flags.last() == Some(&flags[i]) {
            *g_ref.last_mut().unwrap() += 1;
        } else {
            g_flags.push(flags[i]);
            g_data.extend_from_slice(&tangents[i]);
            g_ref.push(1);
        }
    }
    f4("AnimationCurve",
       vec![f4l(id), f4s(&f4_name_class("", "AnimCurve")), f4s("")],
       vec![
           f4("Default",
              vec![f4d(keys.first().map(|k| k.value).unwrap_or(0.0))],
              vec![]),
           f4_leaf_i("KeyVer", 4008),
           f4("KeyTime", vec![F4Prop::I64Arr(times)], vec![]),
           f4("KeyValueFloat", vec![F4Prop::F32Arr(vals)], vec![]),
           f4("KeyAttrFlags", vec![F4Prop::I32Arr(g_flags)], vec![]),
           f4("KeyAttrDataFloat",
              vec![F4Prop::F32Arr(g_data)], vec![]),
           f4("KeyAttrRefCount",
              vec![F4Prop::I32Arr(g_ref)], vec![]),
       ])
}

/// Export FBX binary penuh (lihat catatan di atas).
pub fn to_fbx_binary_full(scene: &Scene) -> Vec<u8> {
    let a = &scene.anim;
    let fps = a.fps.max(1.0);
    let frame_start = a.frame_start;
    let mut objects: Vec<F4Node> = Vec::new();
    let mut conns: Vec<F4Node> = Vec::new();
    let conn_oo = |x: i64, y: i64| {
        f4("C", vec![f4s("OO"), f4l(x), f4l(y)], vec![])
    };
    let conn_op = |x: i64, y: i64, prop: &str| {
        f4("C", vec![f4s("OP"), f4l(x), f4l(y), f4s(prop)], vec![])
    };
    let mut next_id = 1000i64;
    let mut alloc = || { let id = next_id; next_id += 1; id };

    let pivots: Vec<V3> = scene.objects.iter()
        .map(|o| o.mesh.centroid()).collect();
    let parent_idx: Vec<Option<usize>> = scene.objects.iter()
        .enumerate().map(|(i, o)| {
            a.parent_of(&o.name).and_then(|pn| {
                scene.objects.iter().position(|x| x.name == pn)
            }).filter(|&pi| pi != i)
        }).collect();

    // --- Kamera statis ---
    let cam_attr_id = alloc();
    let cam_model_id = alloc();
    let cam = &scene.camera;
    let focal = 12.0
        / (cam.fov_deg.clamp(1.0, 179.0).to_radians() / 2.0).tan();
    objects.push(f4("NodeAttribute",
        vec![f4l(cam_attr_id),
             f4s(&f4_name_class("Camera", "NodeAttribute")),
             f4s("Camera")],
        vec![
            f4_props70(vec![
                f4_p70_v3("Position", "Vector", "A", cam.position),
                f4_p70_v3("UpVector", "Vector", "A", cam.up),
                f4_p70_v3("InterestPosition", "Vector", "A",
                          cam.target),
                f4_p70("FieldOfView", "FieldOfView", "", "A",
                       vec![f4d(cam.fov_deg)]),
                f4_p70("FocalLength", "Number", "", "A",
                       vec![f4d(focal)]),
                f4_p70("NearPlane", "double", "Number", "",
                       vec![f4d(0.1)]),
                f4_p70("FarPlane", "double", "Number", "",
                       vec![f4d(1000.0)]),
            ]),
            f4_leaf_s("TypeFlags", "Camera"),
            f4_leaf_i("GeometryVersion", 124),
        ]));
    objects.push(f4("Model",
        vec![f4l(cam_model_id),
             f4s(&f4_name_class("Camera", "Model")),
             f4s("Camera")],
        vec![
            f4_leaf_i("Version", 232),
            f4_props70(vec![
                f4_p70_v3("Lcl Translation", "Lcl Translation", "A",
                          cam.position),
                f4_p70_v3("Lcl Rotation", "Lcl Rotation", "A",
                          [0.0; 3]),
                f4_p70_v3("Lcl Scaling", "Lcl Scaling", "A",
                          [1.0; 3]),
                f4_p70("DefaultAttributeIndex", "int", "Integer",
                       "", vec![f4i(0)]),
                f4_p70("InheritType", "enum", "", "", vec![f4i(1)]),
            ]),
            f4_leaf_i("MultiLayer", 0),
            f4_leaf_i("MultiTake", 0),
            f4_leaf_i("Shading", 1),
            f4_leaf_s("Culling", "CullingOff"),
        ]));
    conns.push(conn_oo(cam_model_id, 0));
    conns.push(conn_oo(cam_attr_id, cam_model_id));

    // --- Armature + tulang ---
    let has_bones = !a.bones.is_empty();
    let armature_id = if has_bones { alloc() } else { 0 };
    let bone_model_ids: Vec<i64> = a.bones.iter().map(|_| alloc())
        .collect();
    let bone_attr_ids: Vec<i64> = a.bones.iter().map(|_| alloc())
        .collect();
    let bone_rest: Vec<crate::anim::Mat4> = a.bones.iter()
        .map(f4_bone_rest_matrix).collect();
    let bone_index = |name: &str| {
        a.bones.iter().position(|b| b.name == name)
    };
    if has_bones {
        objects.push(f4("Model",
            vec![f4l(armature_id),
                 f4s(&f4_name_class("Armature", "Model")),
                 f4s("Null")],
            vec![
                f4_leaf_i("Version", 232),
                f4_props70(vec![
                    f4_p70_v3("Lcl Translation", "Lcl Translation",
                              "A", [0.0; 3]),
                    f4_p70_v3("Lcl Rotation", "Lcl Rotation", "A",
                              [0.0; 3]),
                    f4_p70_v3("Lcl Scaling", "Lcl Scaling", "A",
                              [1.0; 3]),
                    f4_p70("DefaultAttributeIndex", "int",
                           "Integer", "", vec![f4i(0)]),
                    f4_p70("InheritType", "enum", "", "",
                           vec![f4i(1)]),
                ]),
                f4_leaf_i("MultiLayer", 0),
                f4_leaf_i("MultiTake", 0),
                f4_leaf_i("Shading", 1),
                f4_leaf_s("Culling", "CullingOff"),
            ]));
        conns.push(conn_oo(armature_id, 0));
        for (bi, bone) in a.bones.iter().enumerate() {
            objects.push(f4("NodeAttribute",
                vec![f4l(bone_attr_ids[bi]),
                     f4s(&f4_name_class(&bone.name,
                                        "NodeAttribute")),
                     f4s("LimbNode")],
                vec![
                    f4_leaf_s("TypeFlags", "Skeleton"),
                    f4_props70(vec![
                        f4_p70("Size", "double", "Number", "",
                               vec![f4d(1.0)]),
                    ]),
                ]));
            // Transform lokal rest terhadap induk/armature.
            let parent_rest = bone.parent.as_deref()
                .and_then(bone_index)
                .map(|pi| bone_rest[pi])
                .unwrap_or_else(crate::anim::mat_identity);
            let local = crate::anim::mat_mul(
                &f4_mat_inverse(&parent_rest), &bone_rest[bi]);
            let lcl_t = [local[3], local[7], local[11]];
            let lcl_r = f4_euler_deg(&local);
            let animated = a.track(&format!("bone:{}", bone.name),
                                   "rot").is_some()
                || a.track(&format!("bone:{}", bone.name),
                           "boneloc").is_some();
            let flag = if animated { "A+" } else { "A" };
            objects.push(f4("Model",
                vec![f4l(bone_model_ids[bi]),
                     f4s(&f4_name_class(&bone.name, "Model")),
                     f4s("LimbNode")],
                vec![
                    f4_leaf_i("Version", 232),
                    f4_props70(vec![
                        f4_p70_v3("Lcl Translation",
                                  "Lcl Translation", flag, lcl_t),
                        f4_p70_v3("Lcl Rotation", "Lcl Rotation",
                                  flag, lcl_r),
                        f4_p70_v3("Lcl Scaling", "Lcl Scaling", "A",
                                  [1.0; 3]),
                        f4_p70("DefaultAttributeIndex", "int",
                               "Integer", "", vec![f4i(0)]),
                        f4_p70("InheritType", "enum", "", "",
                               vec![f4i(1)]),
                    ]),
                    f4_leaf_i("MultiLayer", 0),
                    f4_leaf_i("MultiTake", 0),
                    f4_leaf_i("Shading", 1),
                    f4_leaf_s("Culling", "CullingOff"),
                ]));
            let parent_model = bone.parent.as_deref()
                .and_then(bone_index)
                .map(|pi| bone_model_ids[pi])
                .unwrap_or(armature_id);
            conns.push(conn_oo(bone_model_ids[bi], parent_model));
            conns.push(conn_oo(bone_attr_ids[bi],
                               bone_model_ids[bi]));
        }
    }

    // --- Objek mesh/material/tekstur/skin/blendshape ---
    let mut model_ids: Vec<i64> = Vec::new();
    let mut channels: Vec<F4Channel> = Vec::new();
    let mut last_frame = a.frame_end;
    let (mut n_geometry, mut n_material, mut n_model) =
        (0i32, 0i32, 1i32); // model kamera
    let (mut n_texture, mut n_video, mut n_deformer, mut n_pose) =
        (0i32, 0i32, 0i32, 0i32);
    if has_bones { n_model += 1 + a.bones.len() as i32; }

    for (oi, o) in scene.objects.iter().enumerate() {
        let pivot = pivots[oi];
        let geo_id = alloc();
        let mat_id = alloc();
        let model_id = alloc();
        model_ids.push(model_id);
        n_geometry += 1;
        n_material += 1;
        n_model += 1;

        // Geometry: vertex relatif pivot, UV per-corner.
        let verts: Vec<f64> = o.mesh.vertices.iter()
            .flat_map(|v| sub(*v, pivot).into_iter()).collect();
        let mut polys: Vec<i32> = Vec::new();
        let mut normals: Vec<f32> = Vec::new();
        let mut normals_index: Vec<i32> = Vec::new();
        let mut uv_vals: Vec<f32> = Vec::new();
        let mut uv_index: Vec<i32> = Vec::new();
        let (blo, bhi) = o.mesh.bbox();
        for (fi, f) in o.mesh.faces.iter().enumerate() {
            let n = o.mesh.face_normal(*f);
            let ni = (normals.len() / 3) as i32;
            normals.extend(n.iter().map(|v| *v as f32));
            let corner_uv = o.mesh.face_corner_uvs(fi);
            for (j, &idx) in f.iter().enumerate() {
                polys.push(if j < 2 { idx as i32 }
                           else { -(idx as i32) - 1 });
                normals_index.push(ni);
                let uv = match corner_uv {
                    Some(fu) => fu[j],
                    None => {
                        let v = o.mesh.vertices[idx as usize];
                        [(v[0] - blo[0])
                             / (bhi[0] - blo[0]).max(1e-9),
                         (v[1] - blo[1])
                             / (bhi[1] - blo[1]).max(1e-9)]
                    }
                };
                uv_index.push((uv_vals.len() / 2) as i32);
                uv_vals.push(uv[0] as f32);
                uv_vals.push(uv[1] as f32);
            }
        }
        let layer_el = |kind: &str, name: &str, extra: Vec<F4Node>| {
            let mut children = vec![
                f4_leaf_i("Version", 101),
                f4_leaf_s("Name", name),
                f4_leaf_s("MappingInformationType",
                          "ByPolygonVertex"),
                f4_leaf_s("ReferenceInformationType", "IndexToDirect"),
            ];
            children.extend(extra);
            f4(kind, vec![f4i(0)], children)
        };
        let mut geo_children = vec![
            f4_props70(vec![]),
            f4_leaf_i("GeometryVersion", 124),
            f4("Vertices", vec![F4Prop::F64Arr(verts)], vec![]),
            f4("PolygonVertexIndex",
               vec![F4Prop::I32Arr(polys)], vec![]),
            layer_el("LayerElementNormal", "", vec![
                f4("Normals", vec![F4Prop::F32Arr(normals)], vec![]),
                f4("NormalsIndex",
                   vec![F4Prop::I32Arr(normals_index)], vec![]),
            ]),
            layer_el("LayerElementUV", "UVMap", vec![
                f4("UV", vec![F4Prop::F32Arr(uv_vals)], vec![]),
                f4("UVIndex", vec![F4Prop::I32Arr(uv_index)],
                   vec![]),
            ]),
            f4("LayerElementMaterial", vec![f4i(0)], vec![
                f4_leaf_i("Version", 101),
                f4_leaf_s("Name", ""),
                f4_leaf_s("MappingInformationType", "AllSame"),
                f4_leaf_s("ReferenceInformationType", "IndexToDirect"),
                f4("Materials", vec![F4Prop::I32Arr(vec![0])],
                   vec![]),
            ]),
        ];
        let mut layer_types = vec!["LayerElementNormal",
                                   "LayerElementUV",
                                   "LayerElementMaterial"];
        if o.mesh.vertex_colors.len() == o.mesh.vertices.len()
            && !o.mesh.vertex_colors.is_empty() {
            let colors: Vec<f32> = o.mesh.vertex_colors.iter()
                .flat_map(|c| [c[0] as f32, c[1] as f32,
                               c[2] as f32, 1.0]).collect();
            let color_index: Vec<i32> = o.mesh.faces.iter()
                .flat_map(|f| f.iter().map(|&i| i as i32)).collect();
            geo_children.push(layer_el("LayerElementColor", "Color",
                vec![
                    f4("Colors", vec![F4Prop::F32Arr(colors)],
                       vec![]),
                    f4("ColorIndex",
                       vec![F4Prop::I32Arr(color_index)], vec![]),
                ]));
            layer_types.push("LayerElementColor");
        }
        let mut layer_children = vec![f4_leaf_i("Version", 100)];
        for t in layer_types {
            layer_children.push(f4("LayerElement", vec![], vec![
                f4_leaf_s("Type", t),
                f4_leaf_i("TypedIndex", 0),
            ]));
        }
        geo_children.push(f4("Layer", vec![f4i(0)], layer_children));
        objects.push(f4("Geometry",
            vec![f4l(geo_id),
                 f4s(&f4_name_class(&o.name, "Geometry")),
                 f4s("Mesh")],
            geo_children));

        // Material Phong.
        let rough = o.roughness.clamp(0.0, 1.0);
        let shininess = (1.0 - rough) * (1.0 - rough) * 100.0;
        let has_emission = o.emission.iter().any(|v| *v > 0.0);
        objects.push(f4("Material",
            vec![f4l(mat_id),
                 f4s(&f4_name_class(&format!("{}_material", o.name),
                                    "Material")),
                 f4s("")],
            vec![
                f4_leaf_i("Version", 102),
                f4_leaf_s("ShadingModel", "Phong"),
                f4_leaf_i("MultiLayer", 0),
                f4_props70(vec![
                    f4_p70_v3("DiffuseColor", "Color", "A", o.color),
                    f4_p70("DiffuseFactor", "Number", "", "A",
                           vec![f4d(1.0)]),
                    f4_p70_v3("EmissiveColor", "Color", "A",
                              if has_emission { o.emission }
                              else { [1.0; 3] }),
                    f4_p70("EmissiveFactor", "Number", "", "A",
                           vec![f4d(if has_emission { 1.0 }
                                    else { 0.0 })]),
                    f4_p70_v3("AmbientColor", "Color", "A", [0.0; 3]),
                    f4_p70("AmbientFactor", "Number", "", "A",
                           vec![f4d(0.0)]),
                    f4_p70_v3("SpecularColor", "Color", "A", o.color),
                    f4_p70("SpecularFactor", "Number", "", "A",
                           vec![f4d(0.25)]),
                    f4_p70("Shininess", "Number", "", "A",
                           vec![f4d(shininess)]),
                    f4_p70("ShininessExponent", "Number", "", "A",
                           vec![f4d(shininess)]),
                    f4_p70_v3("ReflectionColor", "Color", "A",
                              o.color),
                    f4_p70("ReflectionFactor", "Number", "", "A",
                           vec![f4d(o.metallic.clamp(0.0, 1.0))]),
                    f4_p70("TransparencyFactor", "Number", "", "A",
                           vec![f4d(0.0)]),
                    f4_p70("Opacity", "Number", "", "A",
                           vec![f4d(1.0)]),
                ]),
            ]));

        // Tekstur tertanam: Video (Content PNG) + Texture.
        if let Some((fname, png, tw, th)) = f4_texture_png(o) {
            let tex_id = alloc();
            let vid_id = alloc();
            n_texture += 1;
            n_video += 1;
            let tex_name = format!("{}_texture", o.name);
            objects.push(f4("Texture",
                vec![f4l(tex_id),
                     f4s(&f4_name_class(&tex_name, "Texture")),
                     f4s("")],
                vec![
                    f4_leaf_s("Type", "TextureVideoClip"),
                    f4_leaf_i("Version", 202),
                    f4_leaf_s("TextureName",
                              &f4_name_class(&tex_name, "Texture")),
                    f4_leaf_s("Media",
                              &f4_name_class(&fname, "Video")),
                    f4_leaf_s("FileName", &fname),
                    f4_leaf_s("RelativeFilename", &fname),
                    f4_props70(vec![
                        f4_p70("CurrentMappingType", "enum", "", "",
                               vec![f4i(0)]),
                        f4_p70("UVSet", "KString", "", "",
                               vec![f4s("UVMap")]),
                        f4_p70("WrapModeU", "enum", "", "",
                               vec![f4i(0)]),
                        f4_p70("WrapModeV", "enum", "", "",
                               vec![f4i(0)]),
                        f4_p70_v3("Translation", "Vector", "",
                                  [0.0; 3]),
                        f4_p70_v3("Rotation", "Vector", "",
                                  [0.0; 3]),
                        f4_p70_v3("Scaling", "Vector", "",
                                  [1.0; 3]),
                        f4_p70("UseMaterial", "bool", "", "",
                               vec![f4i(1)]),
                    ]),
                ]));
            objects.push(f4("Video",
                vec![f4l(vid_id),
                     f4s(&f4_name_class(&fname, "Video")),
                     f4s("Clip")],
                vec![
                    f4_leaf_s("Type", "Clip"),
                    f4_props70(vec![
                        f4_p70("Path", "KString", "Url", "",
                               vec![f4s(&fname)]),
                        f4_p70("Width", "int", "Integer", "",
                               vec![f4i(tw as i32)]),
                        f4_p70("Height", "int", "Integer", "",
                               vec![f4i(th as i32)]),
                    ]),
                    f4_leaf_i("UseMipMap", 0),
                    f4_leaf_s("Filename", &fname),
                    f4_leaf_s("RelativeFilename", &fname),
                    f4("Content", vec![F4Prop::Raw(png)], vec![]),
                ]));
            conns.push(conn_op(tex_id, mat_id, "DiffuseColor"));
            conns.push(conn_oo(vid_id, tex_id));
        }

        // Model mesh (bersarang di induk parenting bila ada).
        let base_t = match parent_idx[oi] {
            Some(pi) => sub(pivot, pivots[pi]),
            None => pivot,
        };
        let sample0 = |channel: &str, default: V3| -> (V3, bool) {
            match a.track(&o.name, channel) {
                Some(t) if !t.keys.is_empty() => {
                    let v = t.sample(frame_start)
                        .unwrap_or_else(|| default.to_vec());
                    ([v.first().copied().unwrap_or(default[0]),
                      v.get(1).copied().unwrap_or(default[1]),
                      v.get(2).copied().unwrap_or(default[2])], true)
                }
                _ => (default, false),
            }
        };
        let (loc0, anim_loc) = sample0("loc", [0.0; 3]);
        let (rot0, anim_rot) = sample0("rot", [0.0; 3]);
        let (scl0, anim_scl) = sample0("scale", [1.0; 3]);
        let flag = |x: bool| if x { "A+" } else { "A" };
        objects.push(f4("Model",
            vec![f4l(model_id),
                 f4s(&f4_name_class(&o.name, "Model")),
                 f4s("Mesh")],
            vec![
                f4_leaf_i("Version", 232),
                f4_props70(vec![
                    f4_p70_v3("Lcl Translation", "Lcl Translation",
                              flag(anim_loc), add(base_t, loc0)),
                    f4_p70_v3("Lcl Rotation", "Lcl Rotation",
                              flag(anim_rot), rot0),
                    f4_p70_v3("Lcl Scaling", "Lcl Scaling",
                              flag(anim_scl), scl0),
                    f4_p70("DefaultAttributeIndex", "int",
                           "Integer", "", vec![f4i(0)]),
                    f4_p70("InheritType", "enum", "", "",
                           vec![f4i(1)]),
                ]),
                f4_leaf_i("MultiLayer", 0),
                f4_leaf_i("MultiTake", 0),
                f4_leaf_i("Shading", 1),
                f4_leaf_s("Culling", "CullingOff"),
            ]));
        let parent_model = parent_idx[oi]
            .map(|pi| model_ids[pi]).unwrap_or(0);
        // model_ids induk sudah terisi karena induk bisa sesudah?
        // Bila induk belum diproses, koneksi diperbaiki di bawah
        // lewat daftar tunda — di sini parent_model hanya benar
        // bila pi < oi; tangani dengan koneksi tunda.
        if parent_idx[oi].map(|pi| pi < oi).unwrap_or(true) {
            conns.push(conn_oo(model_id, parent_model));
        } else {
            conns.push(f4("C", vec![f4s("OO"), f4l(model_id),
                                    f4l(-(parent_idx[oi].unwrap()
                                         as i64) - 1)], vec![]));
        }
        conns.push(conn_oo(geo_id, model_id));
        conns.push(conn_oo(mat_id, model_id));

        // Kanal animasi objek (easing per key).
        for (channel, node_name, prop, default) in [
            ("loc", "T", "Lcl Translation", [0.0; 3]),
            ("rot", "R", "Lcl Rotation", [0.0; 3]),
            ("scale", "S", "Lcl Scaling", [1.0; 3]),
        ] {
            let Some(track) = a.track(&o.name, channel) else {
                continue;
            };
            if track.keys.is_empty() { continue; }
            let axes = (0..3).map(|axis| {
                (["X", "Y", "Z"][axis].to_string(),
                 track.keys.iter().map(|k| {
                     last_frame = last_frame.max(k.frame);
                     let mut v = k.values.get(axis).copied()
                         .unwrap_or(default[axis]);
                     if channel == "loc" { v += base_t[axis]; }
                     F4Key { frame: k.frame, value: v,
                             ease: k.ease }
                 }).collect())
            }).collect();
            channels.push(F4Channel { target: model_id, prop,
                                      node_name: node_name.into(),
                                      axes });
        }

        // Skinning objek ini.
        let obj_bones = a.bones_for_object(&o.name);
        if !obj_bones.is_empty() {
            let skin_id = alloc();
            n_deformer += 1;
            objects.push(f4("Deformer",
                vec![f4l(skin_id),
                     f4s(&f4_name_class("Armature", "Deformer")),
                     f4s("Skin")],
                vec![
                    f4_leaf_i("Version", 101),
                    f4("Link_DeformAcuracy", vec![f4d(50.0)],
                       vec![]),
                ]));
            conns.push(conn_oo(skin_id, geo_id));
            let mesh_world = crate::anim::mat_translation(pivot);
            for bone in &obj_bones {
                let bi = bone_index(&bone.name).unwrap();
                let cluster_id = alloc();
                n_deformer += 1;
                let (mut idxs, mut wgts) = (Vec::new(), Vec::new());
                for (obj, bname, w) in &a.weights {
                    if obj == &o.name && bname == &bone.name {
                        for (vi, &wv) in w.iter().enumerate() {
                            if wv > 0.0
                                && vi < o.mesh.vertices.len() {
                                idxs.push(vi as i32);
                                wgts.push(wv);
                            }
                        }
                    }
                }
                let transform = crate::anim::mat_mul(
                    &f4_mat_inverse(&bone_rest[bi]), &mesh_world);
                let mut children = vec![
                    f4_leaf_i("Version", 100),
                    f4("UserData", vec![f4s(""), f4s("")], vec![]),
                ];
                if !idxs.is_empty() {
                    children.push(f4("Indexes",
                        vec![F4Prop::I32Arr(idxs)], vec![]));
                    children.push(f4("Weights",
                        vec![F4Prop::F64Arr(wgts)], vec![]));
                }
                children.push(f4("Transform",
                    vec![F4Prop::F64Arr(f4_mat_array(&transform))],
                    vec![]));
                children.push(f4("TransformLink",
                    vec![F4Prop::F64Arr(
                        f4_mat_array(&bone_rest[bi]))], vec![]));
                children.push(f4("TransformAssociateModel",
                    vec![F4Prop::F64Arr(f4_mat_array(
                        &crate::anim::mat_identity()))], vec![]));
                objects.push(f4("Deformer",
                    vec![f4l(cluster_id),
                         f4s(&f4_name_class(&bone.name,
                                            "SubDeformer")),
                         f4s("Cluster")],
                    children));
                conns.push(conn_oo(cluster_id, skin_id));
                conns.push(conn_oo(bone_model_ids[bi], cluster_id));
            }
            // BindPose: mesh + armature + tulang objek ini.
            let pose_id = alloc();
            n_pose += 1;
            let mut pose_children = vec![
                f4_leaf_s("Type", "BindPose"),
                f4_leaf_i("Version", 100),
                f4_leaf_i("NbPoseNodes",
                          2 + obj_bones.len() as i32),
            ];
            let pose_node = |node: i64, m: &crate::anim::Mat4| {
                f4("PoseNode", vec![], vec![
                    f4("Node", vec![f4l(node)], vec![]),
                    f4("Matrix",
                       vec![F4Prop::F64Arr(f4_mat_array(m))],
                       vec![]),
                ])
            };
            pose_children.push(pose_node(model_id, &mesh_world));
            pose_children.push(pose_node(
                armature_id, &crate::anim::mat_identity()));
            for bone in &obj_bones {
                let bi = bone_index(&bone.name).unwrap();
                pose_children.push(pose_node(bone_model_ids[bi],
                                             &bone_rest[bi]));
            }
            objects.push(f4("Pose",
                vec![f4l(pose_id),
                     f4s(&f4_name_class(&o.name, "Pose")),
                     f4s("BindPose")],
                pose_children));
        }

        // Blendshape objek ini.
        if let Some(set) = a.shape_keys.iter()
            .find(|s| s.object == o.name
                  && s.basis.len() == o.mesh.vertices.len()) {
            let keys: Vec<&(String, Vec<V3>)> = set.keys.iter()
                .filter(|(_, v)| v.len() == set.basis.len())
                .collect();
            if !keys.is_empty() {
                let blend_id = alloc();
                n_deformer += 1;
                objects.push(f4("Deformer",
                    vec![f4l(blend_id),
                         f4s(&f4_name_class(&o.name, "Deformer")),
                         f4s("BlendShape")],
                    vec![f4_leaf_i("Version", 100)]));
                conns.push(conn_oo(blend_id, geo_id));
                for (kname, kverts) in keys {
                    // Vertex yang berubah (fallback 1 vertex).
                    let mut idxs: Vec<i32> = Vec::new();
                    let mut pos: Vec<f64> = Vec::new();
                    for (vi, kv) in kverts.iter().enumerate() {
                        if len(sub(*kv, set.basis[vi])) > 1e-12 {
                            idxs.push(vi as i32);
                            pos.extend(sub(*kv, pivot).into_iter());
                        }
                    }
                    if idxs.is_empty() && !kverts.is_empty() {
                        idxs.push(0);
                        pos.extend(sub(kverts[0], pivot).into_iter());
                    }
                    let shape_geo_id = alloc();
                    let channel_id = alloc();
                    n_geometry += 1;
                    n_deformer += 1;
                    objects.push(f4("Geometry",
                        vec![f4l(shape_geo_id),
                             f4s(&f4_name_class(kname, "Geometry")),
                             f4s("Shape")],
                        vec![
                            f4_props70(vec![]),
                            f4_leaf_i("Version", 100),
                            f4("Indexes",
                               vec![F4Prop::I32Arr(idxs.clone())],
                               vec![]),
                            f4("Vertices",
                               vec![F4Prop::F64Arr(pos)], vec![]),
                            f4("Normals",
                               vec![F4Prop::F64Arr(
                                   vec![0.0; idxs.len() * 3])],
                               vec![]),
                        ]));
                    let value0 = a.sample(
                        &o.name, &format!("shapekey:{}", kname),
                        frame_start)
                        .and_then(|v| v.first().copied())
                        .unwrap_or_else(|| set.value_of(kname));
                    objects.push(f4("Deformer",
                        vec![f4l(channel_id),
                             f4s(&f4_name_class(kname,
                                                "SubDeformer")),
                             f4s("BlendShapeChannel")],
                        vec![
                            f4_leaf_i("Version", 100),
                            f4("DeformPercent",
                               vec![f4d(value0 * 100.0)], vec![]),
                            f4("FullWeights",
                               vec![F4Prop::F64Arr(
                                   vec![100.0; idxs.len()])],
                               vec![]),
                        ]));
                    conns.push(conn_oo(channel_id, blend_id));
                    conns.push(conn_oo(shape_geo_id, channel_id));
                    // Animasi DeformPercent.
                    if let Some(track) = a.track(
                        &o.name, &format!("shapekey:{}", kname)) {
                        if !track.keys.is_empty() {
                            let keys4: Vec<F4Key> =
                                track.keys.iter().map(|k| {
                                    last_frame =
                                        last_frame.max(k.frame);
                                    F4Key {
                                        frame: k.frame,
                                        value: k.values.first()
                                            .copied().unwrap_or(0.0)
                                            * 100.0,
                                        ease: k.ease,
                                    }
                                }).collect();
                            channels.push(F4Channel {
                                target: channel_id,
                                prop: "DeformPercent",
                                node_name: kname.clone(),
                                axes: vec![("DeformPercent".into(),
                                            keys4)],
                            });
                        }
                    }
                }
            }
        }
    }
    // Perbaiki koneksi induk tunda (id negatif penanda).
    for c in &mut conns {
        if let Some(F4Prop::I64(v)) = c.props.get(2) {
            if *v < 0 {
                let pi = (-*v - 1) as usize;
                c.props[2] = f4l(model_ids[pi]);
            }
        }
    }

    // Kanal animasi tulang: rotasi lokal terkonversi orientasi
    // rest (R_lokal = R_rest_induk^T * R_pose * R_rest), Euler
    // di-unwrap 360 supaya kontinu; boneloc -> translasi lokal.
    for (bi, bone) in a.bones.iter().enumerate() {
        let target = format!("bone:{}", bone.name);
        let parent_rest_rot = bone.parent.as_deref()
            .and_then(bone_index)
            .map(|pi| bone_rest[pi])
            .unwrap_or_else(crate::anim::mat_identity);
        let parent_rest_inv = f4_mat_inverse(&parent_rest_rot);
        if let Some(track) = a.track(&target, "rot") {
            if !track.keys.is_empty() {
                let mut eulers: Vec<V3> = Vec::new();
                for k in &track.keys {
                    last_frame = last_frame.max(k.frame);
                    let pose = [k.values.first().copied()
                                    .unwrap_or(0.0),
                                k.values.get(1).copied()
                                    .unwrap_or(0.0),
                                k.values.get(2).copied()
                                    .unwrap_or(0.0)];
                    let r_local = crate::anim::mat_mul(
                        &parent_rest_inv,
                        &crate::anim::mat_mul(
                            &crate::anim::mat_rotation_deg(pose),
                            &bone_rest[bi]));
                    // Buang translasi: euler dari bagian rotasi.
                    let mut rot_only = r_local;
                    rot_only[3] = 0.0;
                    rot_only[7] = 0.0;
                    rot_only[11] = 0.0;
                    let mut e = f4_euler_deg(&rot_only);
                    if let Some(prev) = eulers.last() {
                        for axis in 0..3 {
                            while e[axis] - prev[axis] > 180.0 {
                                e[axis] -= 360.0;
                            }
                            while e[axis] - prev[axis] < -180.0 {
                                e[axis] += 360.0;
                            }
                        }
                    }
                    eulers.push(e);
                }
                let axes = (0..3).map(|axis| {
                    (["X", "Y", "Z"][axis].to_string(),
                     track.keys.iter().zip(&eulers).map(|(k, e)| {
                         F4Key { frame: k.frame, value: e[axis],
                                 ease: k.ease }
                     }).collect())
                }).collect();
                channels.push(F4Channel {
                    target: bone_model_ids[bi],
                    prop: "Lcl Rotation",
                    node_name: "R".into(), axes });
            }
        }
        if let Some(track) = a.track(&target, "boneloc") {
            if !track.keys.is_empty() {
                let local_rest = crate::anim::mat_mul(
                    &parent_rest_inv, &bone_rest[bi]);
                let base = [local_rest[3], local_rest[7],
                            local_rest[11]];
                // boneloc dunia -> lokal: R_rest_induk^T * delta.
                let axes = (0..3).map(|axis| {
                    (["X", "Y", "Z"][axis].to_string(),
                     track.keys.iter().map(|k| {
                         last_frame = last_frame.max(k.frame);
                         let d = [k.values.first().copied()
                                      .unwrap_or(0.0),
                                  k.values.get(1).copied()
                                      .unwrap_or(0.0),
                                  k.values.get(2).copied()
                                      .unwrap_or(0.0)];
                         let local_d = [
                             parent_rest_inv[0] * d[0]
                                 + parent_rest_inv[1] * d[1]
                                 + parent_rest_inv[2] * d[2],
                             parent_rest_inv[4] * d[0]
                                 + parent_rest_inv[5] * d[1]
                                 + parent_rest_inv[6] * d[2],
                             parent_rest_inv[8] * d[0]
                                 + parent_rest_inv[9] * d[1]
                                 + parent_rest_inv[10] * d[2],
                         ];
                         F4Key { frame: k.frame,
                                 value: base[axis] + local_d[axis],
                                 ease: k.ease }
                     }).collect())
                }).collect();
                channels.push(F4Channel {
                    target: bone_model_ids[bi],
                    prop: "Lcl Translation",
                    node_name: "T".into(), axes });
            }
        }
    }

    // --- AnimationStack/Layer/CurveNode/Curve ---
    let duration_kt = (((last_frame - frame_start) / fps)
        * 46186158000.0).round().max(0.0) as i64;
    let (mut n_curve_nodes, mut n_curves) = (0i32, 0i32);
    if !channels.is_empty() {
        let stack_id = alloc();
        let layer_id = alloc();
        objects.push(f4("AnimationStack",
            vec![f4l(stack_id),
                 f4s(&f4_name_class("Take 001", "AnimStack")),
                 f4s("")],
            vec![f4_props70(vec![
                f4_p70("LocalStart", "KTime", "Time", "",
                       vec![f4l(0)]),
                f4_p70("LocalStop", "KTime", "Time", "",
                       vec![f4l(duration_kt)]),
                f4_p70("ReferenceStart", "KTime", "Time", "",
                       vec![f4l(0)]),
                f4_p70("ReferenceStop", "KTime", "Time", "",
                       vec![f4l(duration_kt)]),
            ])]));
        objects.push(f4("AnimationLayer",
            vec![f4l(layer_id),
                 f4s(&f4_name_class("BaseLayer", "AnimLayer")),
                 f4s("")],
            vec![]));
        conns.push(conn_oo(layer_id, stack_id));
        for ch in &channels {
            let node_id = alloc();
            n_curve_nodes += 1;
            let defaults: Vec<F4Node> = ch.axes.iter().map(
                |(axis, keys)| {
                    f4_p70(&format!("d|{}", axis), "Number", "", "A",
                           vec![f4d(keys.first().map(|k| k.value)
                                    .unwrap_or(0.0))])
                }).collect();
            objects.push(f4("AnimationCurveNode",
                vec![f4l(node_id),
                     f4s(&f4_name_class(&ch.node_name,
                                        "AnimCurveNode")),
                     f4s("")],
                vec![f4_props70(defaults)]));
            conns.push(conn_oo(node_id, layer_id));
            conns.push(conn_op(node_id, ch.target, ch.prop));
            for (axis, keys) in &ch.axes {
                let curve_id = alloc();
                n_curves += 1;
                objects.push(f4_anim_curve(curve_id, keys, fps,
                                           frame_start));
                conns.push(conn_op(curve_id, node_id,
                                   &format!("d|{}", axis)));
            }
        }
    }

    // --- Definitions ---
    let obj_type = |name: &str, count: i32,
                    template: Option<(&str, Vec<F4Node>)>| {
        let mut children = vec![f4_leaf_i("Count", count)];
        if let Some((tname, tprops)) = template {
            children.push(f4("PropertyTemplate", vec![f4s(tname)],
                             vec![f4_props70(tprops)]));
        }
        f4("ObjectType", vec![f4s(name)], children)
    };
    let mut def_types = vec![
        obj_type("GlobalSettings", 1, None),
        obj_type("Geometry", n_geometry, Some(("FbxMesh", vec![
            f4_p70_v3("Color", "ColorRGB", "", [0.8; 3]),
            f4_p70("Primary Visibility", "bool", "", "",
                   vec![f4i(1)]),
        ]))),
        obj_type("Model", n_model, Some(("FbxNode", vec![
            f4_p70("RotationOrder", "enum", "", "", vec![f4i(0)]),
            f4_p70("InheritType", "enum", "", "", vec![f4i(1)]),
            f4_p70_v3("Lcl Translation", "Lcl Translation", "A",
                      [0.0; 3]),
            f4_p70_v3("Lcl Rotation", "Lcl Rotation", "A", [0.0; 3]),
            f4_p70_v3("Lcl Scaling", "Lcl Scaling", "A", [1.0; 3]),
            f4_p70("Visibility", "Visibility", "", "A",
                   vec![f4d(1.0)]),
            f4_p70("DefaultAttributeIndex", "int", "Integer", "",
                   vec![f4i(0)]),
        ]))),
        obj_type("Material", n_material,
                 Some(("FbxSurfacePhong", vec![
            f4_p70("ShadingModel", "KString", "", "",
                   vec![f4s("Phong")]),
            f4_p70_v3("DiffuseColor", "Color", "A", [0.8; 3]),
            f4_p70("DiffuseFactor", "Number", "", "A",
                   vec![f4d(1.0)]),
        ]))),
        obj_type("NodeAttribute",
                 1 + a.bones.len() as i32, None),
    ];
    if n_texture > 0 {
        def_types.push(obj_type("Texture", n_texture,
            Some(("FbxFileTexture", vec![
                f4_p70("TextureTypeUse", "enum", "", "",
                       vec![f4i(0)]),
                f4_p70("CurrentMappingType", "enum", "", "",
                       vec![f4i(0)]),
                f4_p70("UVSet", "KString", "", "",
                       vec![f4s("default")]),
                f4_p70("WrapModeU", "enum", "", "", vec![f4i(0)]),
                f4_p70("WrapModeV", "enum", "", "", vec![f4i(0)]),
            ]))));
        def_types.push(obj_type("Video", n_video,
            Some(("FbxVideo", vec![
                f4_p70("Path", "KString", "Url", "", vec![f4s("")]),
            ]))));
    }
    if n_deformer > 0 {
        def_types.push(obj_type("Deformer", n_deformer, None));
    }
    if n_pose > 0 {
        def_types.push(obj_type("Pose", n_pose, None));
    }
    if n_curves > 0 {
        def_types.push(obj_type("AnimationStack", 1, None));
        def_types.push(obj_type("AnimationLayer", 1, None));
        def_types.push(obj_type("AnimationCurveNode",
                                n_curve_nodes, None));
        def_types.push(obj_type("AnimationCurve", n_curves, None));
    }
    let mut definitions_children = vec![
        f4_leaf_i("Version", 100),
        f4_leaf_i("Count", def_types.len() as i32),
    ];
    definitions_children.extend(def_types);

    let creator = "sculpta replika (Rust) - FBX 7400 penuh";
    let roots = vec![
        f4("FBXHeaderExtension", vec![], vec![
            f4_leaf_i("FBXHeaderVersion", 1003),
            f4_leaf_i("FBXVersion", 7400),
            f4_leaf_i("EncryptionType", 0),
            f4("CreationTimeStamp", vec![], vec![
                f4_leaf_i("Version", 1000),
                f4_leaf_i("Year", 2026),
                f4_leaf_i("Month", 1),
                f4_leaf_i("Day", 1),
                f4_leaf_i("Hour", 0),
                f4_leaf_i("Minute", 0),
                f4_leaf_i("Second", 0),
                f4_leaf_i("Millisecond", 0),
            ]),
            f4_leaf_s("Creator", creator),
            f4("SceneInfo",
               vec![f4s(&f4_name_class("GlobalInfo", "SceneInfo")),
                    f4s("UserData")],
               vec![
                   f4_leaf_s("Type", "UserData"),
                   f4_leaf_i("Version", 100),
                   f4_props70(vec![
                       f4_p70("DocumentUrl", "KString", "Url", "",
                              vec![f4s("/scene.fbx")]),
                       f4_p70("SrcDocumentUrl", "KString", "Url",
                              "", vec![f4s("/scene.fbx")]),
                   ]),
               ]),
        ]),
        f4("FileId", vec![F4Prop::Raw(vec![
            0x73, 0x63, 0x75, 0x6C, 0x70, 0x74, 0x61, 0x2D,
            0x66, 0x62, 0x78, 0x2D, 0x70, 0x34, 0x00, 0x01])],
           vec![]),
        f4_leaf_s("CreationTime", "1970-01-01 10:00:00:000"),
        f4_leaf_s("Creator", creator),
        f4("GlobalSettings", vec![], vec![
            f4_leaf_i("Version", 1000),
            f4_props70(vec![
                f4_p70("UpAxis", "int", "Integer", "", vec![f4i(2)]),
                f4_p70("UpAxisSign", "int", "Integer", "",
                       vec![f4i(1)]),
                f4_p70("FrontAxis", "int", "Integer", "",
                       vec![f4i(1)]),
                f4_p70("FrontAxisSign", "int", "Integer", "",
                       vec![f4i(-1)]),
                f4_p70("CoordAxis", "int", "Integer", "",
                       vec![f4i(0)]),
                f4_p70("CoordAxisSign", "int", "Integer", "",
                       vec![f4i(1)]),
                f4_p70("OriginalUpAxis", "int", "Integer", "",
                       vec![f4i(-1)]),
                f4_p70("OriginalUpAxisSign", "int", "Integer", "",
                       vec![f4i(1)]),
                f4_p70("UnitScaleFactor", "double", "Number", "",
                       vec![f4d(100.0)]),
                f4_p70("OriginalUnitScaleFactor", "double",
                       "Number", "", vec![f4d(100.0)]),
                f4_p70_v3("AmbientColor", "ColorRGB", "", [0.0; 3]),
                f4_p70("DefaultCamera", "KString", "", "",
                       vec![f4s("Producer Perspective")]),
                f4_p70("TimeMode", "enum", "", "", vec![f4i(11)]),
                f4_p70("TimeSpanStart", "KTime", "Time", "",
                       vec![f4l(0)]),
                f4_p70("TimeSpanStop", "KTime", "Time", "",
                       vec![f4l(duration_kt)]),
                f4_p70("CustomFrameRate", "double", "Number", "",
                       vec![f4d(fps)]),
            ]),
        ]),
        f4("Documents", vec![], vec![
            f4_leaf_i("Count", 1),
            f4("Document",
               vec![f4l(500_000), f4s("Scene"), f4s("Scene")],
               vec![
                   f4_props70(vec![
                       f4_p70("SourceObject", "object", "", "",
                              vec![]),
                       f4_p70("ActiveAnimStackName", "KString", "",
                              "", vec![f4s("")]),
                   ]),
                   f4("RootNode", vec![f4l(0)], vec![]),
               ]),
        ]),
        f4("References", vec![], vec![]),
        f4("Definitions", vec![], definitions_children),
        f4("Objects", vec![], objects),
        f4("Connections", vec![], conns),
        f4("Takes", vec![], vec![f4_leaf_s("Current", "")]),
    ];
    let mut out = b"Kaydara FBX Binary  \x00\x1a\x00".to_vec();
    out.extend_from_slice(&7400u32.to_le_bytes());
    for node in &roots {
        let start = out.len();
        out.extend_from_slice(&f4_node_bytes(node, start));
    }
    out.extend_from_slice(&[0u8; 13]);
    while out.len() % 16 != 0 { out.push(0); }
    out
}
