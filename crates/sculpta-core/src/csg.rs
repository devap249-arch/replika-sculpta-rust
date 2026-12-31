//! Boolean CSG via BSP tree (polygon clipping klasik, ditulis dari nol).
//! Bekerja untuk mesh tertutup (winding keluar).
//!
//! Ketahanan kasus koplanar degenerat:
//! - Satu epsilon konsisten untuk semua tahap, berskala ukuran model:
//!   `eps = 1e-8 * diagonal bbox gabungan + 1e-12 * magnitudo koordinat`.
//!   Titik yang jaraknya ke bidang pemotong `<= eps` diklasifikasikan
//!   koplanar DAN di-snap tepat ke bidang itu, jadi muka yang "hampir
//!   rata" (selisih di bawah eps, mis. kulit/celah ~1e-7 pada model
//!   satuan) diperlakukan persis rata alih-alih menghasilkan serpihan
//!   (sliver) yang membuat BSP rekursi tak berujung / mesh rusak.
//!   Perubahan volume akibat snap terukur: paling besar sekitar
//!   `eps * luas muka` (model satuan: ~1e-7), jauh di bawah toleransi
//!   volume wajar. Fitur yang lebih tebal dari eps dipertahankan apa
//!   adanya (tidak di-perturbasi).
//! - Bidang poligon dihitung dengan normal Newell (tahan terhadap tiga
//!   vertex pertama yang kolinear hasil pemotongan), poligon degenerat
//!   (luas ~0) dibuang.
//! - Post-proses sendiri dengan toleransi seorde eps (bukan toleransi
//!   tetap 1e-7 milik `Mesh::weld`/`repair_t_junctions`, yang dulu
//!   melebur lapisan tipis sah dan bisa berputar tak berujung pada
//!   T-junction sangat dekat ujung edge): las vertex, buang face
//!   duplikat/berlawanan arah (muka internal koplanar), perbaiki
//!   T-junction dengan margin ujung, pisahkan vertex antar-kulit yang
//!   hanya bersentuhan di rusuk/titik (kontak non-manifold menjadi
//!   kulit-kulit tertutup terpisah), normalisasi winding per kulit,
//!   dan buang kulit bervolume nol (lembaran sisa) supaya hasil kosong
//!   benar-benar kosong, bukan mesh rusak diam-diam.
//! - Pohon BSP benda cembung adalah rantai sedalam jumlah face-nya,
//!   jadi BSP dijalankan di thread dengan stack besar (berskala
//!   jumlah face) alih-alih membatasi kedalaman — batas kedalaman
//!   justru merusak hasil benda berface banyak seperti bola. Snap eps
//!   di atas menghilangkan rekursi serpihan tak berujung yang dulu
//!   menyebabkan stack overflow pada muka hampir rata.
//! - Bila hasil satu urutan bidang pembelah BSP tidak manifold
//!   tertutup, dicoba urutan bidang lain (terbesar/terakhir) dan
//!   disimpan hasil dengan skor audit terbaik; tidak ada satu urutan
//!   yang menang di semua kasus koplanar.
use crate::mesh::*;
use std::collections::HashMap;

/// Pengaman terakhir kedalaman rekursi BSP; jauh di atas kedalaman
/// wajar (rantai face benda cembung) dan hanya tercapai bila ada
/// degenerasi yang lolos dari snap eps. Stack thread BSP diskalakan
/// untuk menampung kedalaman ini tanpa overflow.
const MAX_DEPTH: usize = 200_000;

#[derive(Clone)]
struct Plane {
    n: V3,
    w: f64,
    /// Tiga titik pendefinisi bidang (orientasi sama dengan `n`)
    /// untuk klasifikasi eksak rasional; None bila poligon asal
    /// tidak punya tiga vertex tak-kolinear yang jelas.
    def: Option<[V3; 3]>,
}

impl Plane {
    fn flip(&mut self) {
        self.n = scale(self.n, -1.0);
        self.w = -self.w;
        if let Some(d) = &mut self.def { d.swap(1, 2); }
    }
    fn dist(&self, p: V3) -> f64 { dot(self.n, p) - self.w }
    /// Proyeksikan titik tepat ke bidang (snap koplanar).
    fn snap(&self, p: V3) -> V3 { sub(p, scale(self.n, self.dist(p))) }
}

#[derive(Clone)]
struct Polygon { verts: Vec<V3>, group: String, plane: Plane }

impl Polygon {
    /// Buat poligon; `None` bila degenerat (kurang dari 3 vertex unik
    /// atau luas sangat kecil relatif eps). Vertex berurutan yang
    /// berimpit (jarak <= eps/2) dibuang.
    fn new(mut verts: Vec<V3>, group: String, eps: f64) -> Option<Polygon> {
        let tol = eps * 0.5;
        verts.dedup_by(|a, b| len(sub(*a, *b)) <= tol);
        if verts.len() > 1 && len(sub(verts[0], *verts.last().unwrap())) <= tol {
            verts.pop();
        }
        if verts.len() < 3 { return None; }
        // Normal Newell: robust walau sebagian vertex kolinear.
        let mut n = [0.0; 3];
        for i in 0..verts.len() {
            let a = verts[i];
            let b = verts[(i + 1) % verts.len()];
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        let twice_area = len(n);
        // Ambang luas jauh di bawah serpihan setebal eps yang sah
        // (panjang ~diag, tebal ~eps): hanya buang yang benar-benar nol.
        if twice_area <= eps * eps * 1e-6 { return None; }
        let n = scale(n, 1.0 / twice_area);
        // Segitiga pendefinisi untuk klasifikasi eksak: tiga vertex
        // pertama yang tidak kolinear, orientasi disamakan dengan n.
        let mut def = None;
        'cari_def: for i in 1..verts.len() {
            for j in i + 1..verts.len() {
                let cr = cross(sub(verts[i], verts[0]),
                               sub(verts[j], verts[0]));
                if len(cr) > 0.0 {
                    def = Some(if dot(cr, n) > 0.0 {
                        [verts[0], verts[i], verts[j]]
                    } else {
                        [verts[0], verts[j], verts[i]]
                    });
                    break 'cari_def;
                }
            }
        }
        let plane = Plane { n, w: dot(n, verts[0]), def };
        Some(Polygon { verts, group, plane })
    }
    fn flip(&mut self) {
        self.verts.reverse();
        self.plane.flip();
    }
    /// Luas poligon (untuk strategi bidang terbesar).
    fn luas(&self) -> f64 {
        let mut n = [0.0; 3];
        for i in 0..self.verts.len() {
            let a = self.verts[i];
            let b = self.verts[(i + 1) % self.verts.len()];
            n[0] += (a[1] - b[1]) * (a[2] + b[2]);
            n[1] += (a[2] - b[2]) * (a[0] + b[0]);
            n[2] += (a[0] - b[0]) * (a[1] + b[1]);
        }
        len(n) * 0.5
    }
    /// Bagi polygon oleh plane: (koplanar depan, koplanar belakang,
    /// depan, belakang). Vertex dalam eps dari bidang di-snap ke bidang.
    fn split(&self, plane: &Plane, eps: f64, exact: bool)
        -> (Vec<Polygon>, Vec<Polygon>, Vec<Polygon>, Vec<Polygon>)
    {
        let (mut coplanar_front, mut coplanar_back, mut front, mut back) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        const COPLANAR: i32 = 0;
        const FRONT: i32 = 1;
        const BACK: i32 = 2;
        let mut ptype = 0;
        let mut types = Vec::with_capacity(self.verts.len());
        let mut snapped = Vec::with_capacity(self.verts.len());
        for v in &self.verts {
            // Jalur eksak: tanda jarak ditentukan aritmetika
            // rasional i128 terhadap segitiga pendefinisi bidang,
            // tanpa epsilon: fitur setebal 1e-9 pun terklasifikasi
            // benar selama tidak overflow (lihat orient3d_exact_sign).
            // Overflow / bidang tanpa def = fallback epsilon f64,
            // dihitung di EXACT_FALLBACKS supaya terdeteksi, bukan
            // diam-diam. Tanpa snap: vertex koplanar eksak memang
            // sudah tepat di bidang.
            let ty = if exact {
                match plane.def.and_then(|d| {
                    orient3d_exact_sign(d[0], d[1], d[2], *v)
                }) {
                    Some(1) => FRONT,
                    Some(-1) => BACK,
                    Some(_) => COPLANAR,
                    None => {
                        EXACT_FALLBACKS.with(|c| c.set(c.get() + 1));
                        let t = plane.dist(*v);
                        if t < -eps { BACK }
                        else if t > eps { FRONT }
                        else { COPLANAR }
                    }
                }
            } else {
                let t = plane.dist(*v);
                if t < -eps { BACK }
                else if t > eps { FRONT }
                else { COPLANAR }
            };
            ptype |= ty;
            types.push(ty);
            snapped.push(if ty == COPLANAR && !exact {
                plane.snap(*v)
            } else { *v });
        }
        match ptype {
            COPLANAR => {
                // Seluruh poligon rata dengan bidang: snap semua vertex
                // dan sesuaikan bidangnya, supaya muka koplanar dari
                // kedua operan benar-benar sebidang persis.
                let mut p = self.clone();
                p.verts = snapped;
                p.plane = if dot(plane.n, self.plane.n) > 0.0 {
                    plane.clone()
                } else {
                    let mut q = plane.clone();
                    q.flip();
                    q
                };
                if dot(plane.n, self.plane.n) > 0.0 { coplanar_front.push(p); }
                else { coplanar_back.push(p); }
            }
            FRONT => front.push(self.clone()),
            BACK => back.push(self.clone()),
            _ => {
                let mut f: Vec<V3> = Vec::new();
                let mut b: Vec<V3> = Vec::new();
                for i in 0..self.verts.len() {
                    let j = (i + 1) % self.verts.len();
                    let (ti, tj) = (types[i], types[j]);
                    let (vi, vj) = (snapped[i], snapped[j]);
                    if ti != BACK { f.push(vi); }
                    if ti != FRONT { b.push(vi); }
                    if (ti | tj) == (FRONT | BACK) {
                        let t = (plane.w - dot(plane.n, vi)) / dot(plane.n, sub(vj, vi));
                        let raw = lerp(vi, vj, t.clamp(0.0, 1.0));
                        let v = if exact { raw } else { plane.snap(raw) };
                        f.push(v);
                        b.push(v);
                    }
                }
                if let Some(p) = Polygon::new(f, self.group.clone(), eps) { front.push(p); }
                if let Some(p) = Polygon::new(b, self.group.clone(), eps) { back.push(p); }
            }
        }
        (coplanar_front, coplanar_back, front, back)
    }
}

/// Strategi memilih bidang pembelah BSP. Tidak ada satu urutan yang
/// menang di semua kasus koplanar (bidang pertama rapi untuk kubus
/// tumpang tindih tipis, bidang terbesar rapi untuk silinder hampir
/// rata), jadi `boolean` mencoba strategi berikutnya bila hasil
/// strategi sebelumnya tidak manifold tertutup.
#[derive(Clone, Copy, PartialEq)]
enum Strategi { Pertama, Terbesar, Terakhir }

#[derive(Default)]
struct Node {
    plane: Option<Plane>,
    front: Option<Box<Node>>,
    back: Option<Box<Node>>,
    polygons: Vec<Polygon>,
}

impl Node {
    fn build(&mut self, polygons: Vec<Polygon>, eps: f64, depth: usize, strategi: Strategi, exact: bool) {
        if polygons.is_empty() { return; }
        if depth >= MAX_DEPTH {
            // Pengaman: simpan sebagai daun tanpa membelah lagi.
            self.polygons.extend(polygons);
            return;
        }
        if self.plane.is_none() {
            let idx = match strategi {
                Strategi::Pertama => 0,
                Strategi::Terakhir => polygons.len() - 1,
                Strategi::Terbesar => {
                    let mut best = 0;
                    for i in 1..polygons.len() {
                        if polygons[i].luas() > polygons[best].luas() { best = i; }
                    }
                    best
                }
            };
            self.plane = Some(polygons[idx].plane.clone());
        }
        let plane = self.plane.clone().unwrap();
        let mut front = Vec::new();
        let mut back = Vec::new();
        for p in polygons {
            let (cf, cb, f, b) = p.split(&plane, eps, exact);
            self.polygons.extend(cf);
            self.polygons.extend(cb);
            front.extend(f);
            back.extend(b);
        }
        if !front.is_empty() {
            self.front.get_or_insert_with(Default::default).build(front, eps, depth + 1, strategi, exact);
        }
        if !back.is_empty() {
            self.back.get_or_insert_with(Default::default).build(back, eps, depth + 1, strategi, exact);
        }
    }
    fn clip_polygons(&self, polygons: Vec<Polygon>, eps: f64, exact: bool) -> Vec<Polygon> {
        let plane = match &self.plane {
            None => return polygons,
            Some(p) => p,
        };
        let mut front = Vec::new();
        let mut back = Vec::new();
        for p in polygons {
            let (cf, cb, f, b) = p.split(plane, eps, exact);
            front.extend(cf);
            back.extend(cb);
            front.extend(f);
            back.extend(b);
        }
        let mut out = match &self.front {
            Some(n) => n.clip_polygons(front, eps, exact),
            None => front,
        };
        if let Some(n) = &self.back {
            out.extend(n.clip_polygons(back, eps, exact));
        }
        // Tanpa node belakang: polygon di belakang plane = di dalam solid,
        // dibuang.
        out
    }
    fn clip_to(&mut self, other: &Node, eps: f64, exact: bool) {
        self.polygons = other.clip_polygons(
            std::mem::take(&mut self.polygons), eps, exact);
        if let Some(n) = &mut self.front { n.clip_to(other, eps, exact); }
        if let Some(n) = &mut self.back { n.clip_to(other, eps, exact); }
    }
    fn invert(&mut self) {
        for p in &mut self.polygons { p.flip(); }
        if let Some(p) = &mut self.plane { p.flip(); }
        if let Some(n) = &mut self.front { n.invert(); }
        if let Some(n) = &mut self.back { n.invert(); }
        std::mem::swap(&mut self.front, &mut self.back);
    }
    fn all_polygons(&self, out: &mut Vec<Polygon>) {
        out.extend(self.polygons.iter().cloned());
        if let Some(n) = &self.front { n.all_polygons(out); }
        if let Some(n) = &self.back { n.all_polygons(out); }
    }
}

fn mesh_to_polygons(mesh: &Mesh, eps: f64) -> Vec<Polygon> {
    mesh.faces.iter().enumerate().filter_map(|(i, f)| {
        Polygon::new(
            f.iter().map(|&vi| mesh.vertices[vi as usize]).collect(),
            mesh.groups[mesh.face_group[i] as usize].clone(), eps)
    }).collect()
}

/// Las vertex berjarak <= tol (grid hash), buang face degenerat.
fn weld_tol(m: &mut Mesh, tol: f64) {
    let cell = tol.max(1e-300);
    let mut grid: HashMap<(i64, i64, i64), Vec<u32>> = HashMap::new();
    let mut verts: Vec<V3> = Vec::new();
    let mut remap: Vec<u32> = Vec::with_capacity(m.vertices.len());
    for v in &m.vertices {
        let c = [(v[0] / cell).floor() as i64,
                 (v[1] / cell).floor() as i64,
                 (v[2] / cell).floor() as i64];
        let mut found = None;
        'cari: for dx in -1..=1 { for dy in -1..=1 { for dz in -1..=1 {
            if let Some(ids) = grid.get(&(c[0] + dx, c[1] + dy, c[2] + dz)) {
                for &id in ids {
                    if len(sub(*v, verts[id as usize])) <= tol {
                        found = Some(id);
                        break 'cari;
                    }
                }
            }
        } } }
        let id = match found {
            Some(i) => i,
            None => {
                verts.push(*v);
                let id = (verts.len() - 1) as u32;
                grid.entry((c[0], c[1], c[2])).or_default().push(id);
                id
            }
        };
        remap.push(id);
    }
    let mut faces = Vec::new();
    let mut fg = Vec::new();
    for (i, f) in m.faces.iter().enumerate() {
        let nf = [remap[f[0] as usize], remap[f[1] as usize], remap[f[2] as usize]];
        if nf[0] != nf[1] && nf[1] != nf[2] && nf[0] != nf[2] {
            faces.push(nf);
            fg.push(m.face_group[i]);
        }
    }
    m.vertices = verts;
    m.faces = faces;
    m.face_group = fg;
    m.uvs.clear();
    m.vertex_colors.clear();
    m.face_colors.clear();
}

/// Buang face duplikat searah (simpan satu) dan pasangan face identik
/// berlawanan arah (muka internal koplanar: buang keduanya).
fn buang_face_duplikat(m: &mut Mesh) {
    // Kunci: himpunan vertex terurut; nilai: (indeks, arah tanda).
    let mut seen: HashMap<[u32; 3], Vec<usize>> = HashMap::new();
    let mut kill = vec![false; m.faces.len()];
    for i in 0..m.faces.len() {
        if kill[i] { continue; }
        let f = m.faces[i];
        let mut key = f;
        key.sort_unstable();
        let mut matched = false;
        if let Some(prev) = seen.get(&key) {
            for &j in prev {
                if kill[j] { continue; }
                let g = m.faces[j];
                let searah = g == f
                    || g == [f[1], f[2], f[0]]
                    || g == [f[2], f[0], f[1]];
                if searah {
                    kill[i] = true; // duplikat persis: simpan yang pertama
                } else {
                    kill[i] = true; // berlawanan arah: muka internal
                    kill[j] = true;
                }
                matched = true;
                break;
            }
        }
        if !matched {
            seen.entry(key).or_default().push(i);
        }
    }
    if kill.iter().any(|k| *k) {
        let mut faces = Vec::new();
        let mut fg = Vec::new();
        for (i, f) in m.faces.iter().enumerate() {
            if !kill[i] { faces.push(*f); fg.push(m.face_group[i]); }
        }
        m.faces = faces;
        m.face_group = fg;
    }
}

/// Perbaiki T-junction: vertex yang terletak pada edge face lain
/// (jarak <= tol, dan cukup jauh dari kedua ujung edge) membelah face
/// itu. Semua T-junction dikumpulkan dalam satu lintasan lalu face
/// dibelah sekaligus lewat kipas dari centroidnya (setiap sub-edge
/// batas dipakai tepat sekali), jadi tidak ada pemindaian ulang per
/// belahan dan tidak ada putaran belahan serpihan tak berujung.
/// Margin ujung mencegah belahan sangat dekat vertex sudut.
fn repair_t_junctions_tol(m: &mut Mesh, tol: f64) {
    // Vertex centroid buatan repair sendiri tidak boleh menjadi
    // kandidat T-junction lintasan berikutnya: pada serpihan setebal
    // ~eps centroidnya berjarak < tol dari edge tetangga dan akan
    // memicu belahan berantai yang meledakkan jumlah face.
    let mut buatan = vec![false; m.vertices.len()];
    for _lintasan in 0..8 {
        if m.faces.len() > 2_000_000 { break; }
        // Pengaman: lintasan yang memperburuk audit (edge terbuka +
        // rusak) dibatalkan. T-junction palsu di dekat sudut serpihan
        // bisa membuat belahan justru merusak mesh.
        let skor_awal = { let a = audit(m); a.open_edges + a.bad_edges };
        if skor_awal == 0 { break; }
        let cadangan = (m.vertices.clone(), m.faces.clone(), m.face_group.clone());
        // splits[fi] = daftar (indeks edge, parameter t, vertex).
        let mut splits: Vec<Vec<(usize, f64, u32)>> = vec![Vec::new(); m.faces.len()];
        let mut ada = false;
        for fi in 0..m.faces.len() {
            let f = m.faces[fi];
            let mut lo = [f64::INFINITY; 3];
            let mut hi = [f64::NEG_INFINITY; 3];
            for &vi in &f {
                let v = m.vertices[vi as usize];
                for i in 0..3 { lo[i] = lo[i].min(v[i]); hi[i] = hi[i].max(v[i]); }
            }
            for vi in 0..m.vertices.len() {
                if buatan[vi] { continue; }
                let v = vi as u32;
                if v == f[0] || v == f[1] || v == f[2] { continue; }
                let pv = m.vertices[vi];
                if pv[0] < lo[0] - tol || pv[0] > hi[0] + tol
                    || pv[1] < lo[1] - tol || pv[1] > hi[1] + tol
                    || pv[2] < lo[2] - tol || pv[2] > hi[2] + tol { continue; }
                for e in 0..3 {
                    let (a, b) = (f[e], f[(e + 1) % 3]);
                    let (pa, pb) = (m.vertices[a as usize], m.vertices[b as usize]);
                    let ab = sub(pb, pa);
                    let ab_len2 = dot(ab, ab);
                    if ab_len2 <= tol * tol { continue; }
                    let t = dot(sub(pv, pa), ab) / ab_len2;
                    let margin = tol / ab_len2.sqrt();
                    if t <= margin || t >= 1.0 - margin { continue; }
                    let proj = add(pa, scale(ab, t));
                    if len(sub(pv, proj)) <= tol {
                        splits[fi].push((e, t, v));
                        ada = true;
                    }
                }
            }
        }
        if !ada { break; }
        let mut faces: Vec<[u32; 3]> = Vec::with_capacity(m.faces.len());
        let mut fg: Vec<u32> = Vec::with_capacity(m.faces.len());
        for fi in 0..m.faces.len() {
            let f = m.faces[fi];
            let g = m.face_group[fi];
            if splits[fi].is_empty() {
                faces.push(f);
                fg.push(g);
                continue;
            }
            // Titik batas berurutan: sudut lalu vertex T di tiap edge.
            let mut batas: Vec<u32> = Vec::new();
            for e in 0..3 {
                batas.push(f[e]);
                let mut di_edge: Vec<(f64, u32)> = splits[fi].iter()
                    .filter(|(edge, _, _)| *edge == e)
                    .map(|(_, t, v)| (*t, *v)).collect();
                di_edge.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
                for (_, v) in di_edge {
                    if batas.last() != Some(&v) { batas.push(v); }
                }
            }
            if batas.len() > 1 && batas.first() == batas.last() { batas.pop(); }
            // Vertex yang sama terdeteksi di dua edge (dekat sudut):
            // simpan kemunculan pertama saja agar kipas tidak degenerat.
            let mut unik: Vec<u32> = Vec::with_capacity(batas.len());
            for v in batas { if !unik.contains(&v) { unik.push(v); } }
            let batas = unik;
            if batas.len() < 3 { continue; }
            let (a, b, c) = (m.vertices[f[0] as usize],
                             m.vertices[f[1] as usize],
                             m.vertices[f[2] as usize]);
            let centroid = m.push_vert(scale(add(add(a, b), c), 1.0 / 3.0));
            buatan.push(true);
            for i in 0..batas.len() {
                let (x, y) = (batas[i], batas[(i + 1) % batas.len()]);
                if x != y && x != centroid && y != centroid {
                    faces.push([centroid, x, y]);
                    fg.push(g);
                }
            }
        }
        m.faces = faces;
        m.face_group = fg;
        let skor_baru = { let a = audit(m); a.open_edges + a.bad_edges };
        if skor_baru >= skor_awal {
            m.vertices = cadangan.0;
            m.faces = cadangan.1;
            m.face_group = cadangan.2;
            break;
        }
    }
}

/// Pisahkan kulit-kulit yang hanya bersentuhan di rusuk/titik dan
/// normalisasi winding per kulit tertutup; buang kulit bervolume ~0
/// (lembaran sisa irisan sentuh-muka dsb.).
fn pisah_dan_normalisasi(m: &mut Mesh, eps: f64) {
    if m.faces.is_empty() { m.vertices.clear(); return; }
    // Peta edge tak berarah -> daftar (face, arah).
    let mut edge_map: HashMap<(u32, u32), Vec<(usize, bool)>> = HashMap::new();
    for (i, f) in m.faces.iter().enumerate() {
        for e in 0..3 {
            let (a, b) = (f[e], f[(e + 1) % 3]);
            let key = if a < b { (a, b) } else { (b, a) };
            edge_map.entry(key).or_default().push((i, a < b));
        }
    }
    // Ketetanggaan hanya lewat edge manifold (tepat 2 face berlawanan).
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); m.faces.len()];
    for list in edge_map.values() {
        if list.len() == 2 && list[0].1 != list[1].1 {
            adj[list[0].0].push(list[1].0);
            adj[list[1].0].push(list[0].0);
        }
    }
    let mut comp = vec![usize::MAX; m.faces.len()];
    let mut comps: Vec<Vec<usize>> = Vec::new();
    for start in 0..m.faces.len() {
        if comp[start] != usize::MAX { continue; }
        let id = comps.len();
        let mut stack = vec![start];
        comp[start] = id;
        let mut members = Vec::new();
        while let Some(f) = stack.pop() {
            members.push(f);
            for &nb in &adj[f] {
                if comp[nb] == usize::MAX {
                    comp[nb] = id;
                    stack.push(nb);
                }
            }
        }
        comps.push(members);
    }
    // Volume bertanda + ketertutupan tiap kulit.
    let mut keep_face = vec![true; m.faces.len()];
    let mut flip_face = vec![false; m.faces.len()];
    let mut kulit_tertutup: Vec<bool> = Vec::with_capacity(comps.len());
    for members in &comps {
        let mut vol = 0.0;
        let mut closed = true;
        for &fi in members {
            let f = m.faces[fi];
            let (a, b, c) = (m.vertices[f[0] as usize],
                             m.vertices[f[1] as usize],
                             m.vertices[f[2] as usize]);
            vol += dot(a, cross(b, c)) / 6.0;
            for e in 0..3 {
                let (x, y) = (f[e], f[(e + 1) % 3]);
                let key = if x < y { (x, y) } else { (y, x) };
                let list = &edge_map[&key];
                if list.len() != 2 || list[0].1 == list[1].1 { closed = false; }
            }
        }
        kulit_tertutup.push(closed);
        if closed && vol.abs() <= eps * eps * eps * 1e-3 {
            // Kulit tertutup bervolume nol: sisa degenerat, buang.
            for &fi in members { keep_face[fi] = false; }
        }
        // Winding dinormalisasi di bawah, sadar sarang: kulit rongga
        // tertutup di dalam kulit luar memang harus bervolume negatif.
        let _ = vol;
    }
    normalisasi_winding(m, &comps, &kulit_tertutup, &keep_face, &mut flip_face);
    // Bangun ulang dengan vertex terpisah per kulit: kontak rusuk/titik
    // antar-kulit tidak lagi berbagi vertex (non-manifold hilang),
    // sedangkan edge di dalam kulit tetap berbagi seperti semula.
    let mut verts: Vec<V3> = Vec::new();
    let mut faces: Vec<[u32; 3]> = Vec::new();
    let mut fg: Vec<u32> = Vec::new();
    for members in &comps {
        let mut local: HashMap<u32, u32> = HashMap::new();
        for &fi in members {
            if !keep_face[fi] { continue; }
            let mut f = m.faces[fi];
            if flip_face[fi] { f.swap(1, 2); }
            let mut nf = [0u32; 3];
            for k in 0..3 {
                let old = f[k];
                nf[k] = *local.entry(old).or_insert_with(|| {
                    verts.push(m.vertices[old as usize]);
                    (verts.len() - 1) as u32
                });
            }
            faces.push(nf);
            fg.push(m.face_group[fi]);
        }
    }
    m.vertices = verts;
    m.faces = faces;
    m.face_group = fg;
}


/// Titik di dalam kulit tertutup `members`? Ray casting +X dari titik
/// contoh (centroid face terbesar kulit yang diuji, di permukaan
/// kulitnya sendiri tetapi di luar/dalam kulit lain).
fn titik_di_dalam(m: &Mesh, members: &[usize], p: V3) -> bool {
    // Beberapa arah cadangan bila sinar persis mengenai rusuk/vertex.
    for dir in [[1.0, 0.0, 0.0], [1.0, 0.371, 0.113], [0.173, 1.0, 0.291]] {
        let dir = norm(dir);
        let mut crossings = 0usize;
        let mut degenerat = false;
        for &fi in members {
            let f = m.faces[fi];
            let (a, b, c) = (m.vertices[f[0] as usize],
                             m.vertices[f[1] as usize],
                             m.vertices[f[2] as usize]);
            let e1 = sub(b, a);
            let e2 = sub(c, a);
            let pv = cross(dir, e2);
            let det = dot(e1, pv);
            if det.abs() < 1e-300 { continue; }
            let inv = 1.0 / det;
            let tv = sub(p, a);
            let u = dot(tv, pv) * inv;
            let qv = cross(tv, e1);
            let v = dot(dir, qv) * inv;
            let t = dot(e2, qv) * inv;
            if t <= 0.0 || u < 0.0 || v < 0.0 || u + v > 1.0 { continue; }
            if u < 1e-9 || v < 1e-9 || u + v > 1.0 - 1e-9 {
                degenerat = true;
                break;
            }
            crossings += 1;
        }
        if !degenerat { return crossings % 2 == 1; }
    }
    false
}

/// Normalisasi winding per kulit tertutup, sadar sarang: kulit terluar
/// bervolume positif, kulit rongga di dalamnya negatif, dan seterusnya
/// bergantian menurut kedalaman sarang. Kulit terbuka tidak disentuh
/// (kerusakannya tetap terlihat oleh audit, tidak ditutupi).
fn normalisasi_winding(m: &Mesh, comps: &[Vec<usize>], tertutup: &[bool],
                       keep_face: &[bool], flip_face: &mut [bool]) {
    // Ada kulit tak tertutup = hasil masih fragmen; membalik kulit
    // tertutup di antaranya bisa salah (titik contohnya mungkin di
    // dalam rongga fragmen lain). Biarkan winding apa adanya.
    if tertutup.iter().any(|t| !t) { return; }
    // Volume + ketertutupan + titik contoh tiap kulit.
    let mut info: Vec<Option<(f64, V3)>> = Vec::with_capacity(comps.len());
    for (ci, members) in comps.iter().enumerate() {
        if !tertutup[ci] { info.push(None); continue; }
        let mut vol = 0.0;
        let mut contoh = [0.0; 3];
        let mut luas_terbesar = -1.0;
        for &fi in members {
            if !keep_face[fi] { continue; }
            let f = m.faces[fi];
            let (a, b, c) = (m.vertices[f[0] as usize],
                             m.vertices[f[1] as usize],
                             m.vertices[f[2] as usize]);
            vol += dot(a, cross(b, c)) / 6.0;
            let luas = len(cross(sub(b, a), sub(c, a)));
            if luas > luas_terbesar {
                luas_terbesar = luas;
                contoh = scale(add(add(a, b), c), 1.0 / 3.0);
            }
        }
        info.push(if luas_terbesar >= 0.0 { Some((vol, contoh)) } else { None });
    }
    for (i, members) in comps.iter().enumerate() {
        let (vol, contoh) = match info[i] { Some(x) => x, None => continue };
        if vol == 0.0 { continue; }
        // Kedalaman sarang = banyak kulit lain yang memuat titik contoh.
        // Hanya kulit yang lebih besar volumenya yang bisa memuatnya;
        // saringan ini juga menghindari uji terhadap kulit saudara yang
        // bersentuhan.
        let mut kedalaman = 0usize;
        for (j, lain) in comps.iter().enumerate() {
            if i == j { continue; }
            if let Some((vol_lain, _)) = info[j] {
                if vol_lain.abs() > vol.abs()
                    && titik_di_dalam(m, lain, contoh) {
                    kedalaman += 1;
                }
            }
        }
        let harus_positif = kedalaman % 2 == 0;
        if harus_positif != (vol > 0.0) {
            for &fi in members { flip_face[fi] = true; }
        }
    }
}

fn polygons_to_mesh(polygons: Vec<Polygon>, name: &str, eps: f64) -> Mesh {
    let mut m = Mesh::new(name);
    for p in polygons {
        let g = m.group_id(&p.group);
        let ids: Vec<u32> = p.verts.iter().map(|v| m.push_vert(*v)).collect();
        for i in 1..ids.len() - 1 {
            m.push_face(ids[0], ids[i], ids[i + 1], g);
        }
    }
    // Toleransi las = eps: pasangan vertex yang satu di-snap ke
    // bidang lawan dan yang lain tidak bisa berjarak sampai eps.
    weld_tol(&mut m, eps);
    buang_face_duplikat(&mut m);
    repair_t_junctions_tol(&mut m, eps);
    buang_face_duplikat(&mut m);
    pisah_dan_normalisasi(&mut m, eps);
    m.compact();
    if m.faces.is_empty() { m.vertices.clear(); }
    m
}

/// Epsilon konsisten berskala model (lihat dokumentasi modul).
fn epsilon_model(a: &Mesh, b: &Mesh) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut mag = 0.0f64;
    for m in [a, b] {
        for v in &m.vertices {
            for i in 0..3 {
                lo[i] = lo[i].min(v[i]);
                hi[i] = hi[i].max(v[i]);
                mag = mag.max(v[i].abs());
            }
        }
    }
    if !lo[0].is_finite() { return 1e-9; }
    let diag = len(sub(hi, lo));
    1e-8 * diag.max(1e-12) + 1e-12 * mag
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BoolOp { Union, Difference, Intersect }

pub fn boolean(a: &Mesh, b: &Mesh, op: BoolOp, name: &str) -> Mesh {
    // Operan kosong: hasil jelas tanpa menjalankan BSP.
    if a.faces.is_empty() || b.faces.is_empty() {
        let mut m = match (op, a.faces.is_empty(), b.faces.is_empty()) {
            (BoolOp::Union, true, false) => b.clone(),
            (BoolOp::Union, false, true) => a.clone(),
            (BoolOp::Difference, false, true) => a.clone(),
            _ => Mesh::new(name),
        };
        if !m.faces.is_empty() && m.groups.len() == 1 {
            m.groups[0] = name.to_string();
        }
        if m.faces.is_empty() { m.vertices.clear(); }
        return m;
    }
    // BSP rekursif sedalam rantai face benda cembung: jalankan di
    // thread ber-stack besar berskala jumlah face operan.
    let n_face = a.faces.len() + b.faces.len();
    let stack = (n_face.saturating_mul(4_096)).clamp(32 << 20, 512 << 20);
    let (a_owned, b_owned, name_owned) = (a.clone(), b.clone(), name.to_string());
    match std::thread::Builder::new().stack_size(stack)
        .spawn(move || boolean_coba_strategi(&a_owned, &b_owned, op, &name_owned))
    {
        Ok(handle) => match handle.join() {
            Ok(m) => return m,
            Err(payload) => std::panic::resume_unwind(payload),
        },
        // Gagal membuat thread (sumber daya habis): jalankan langsung.
        Err(_) => boolean_coba_strategi(a, b, op, name),
    }
}

/// Coba strategi bidang satu per satu; terima hasil manifold
/// tertutup (atau kosong) pertama, selain itu simpan yang skor
/// auditnya (edge terbuka + rusak) paling kecil.
fn boolean_coba_strategi(a: &Mesh, b: &Mesh, op: BoolOp, name: &str) -> Mesh {
    let mut terbaik: Option<(usize, Mesh)> = None;
    for strategi in [Strategi::Pertama, Strategi::Terbesar, Strategi::Terakhir] {
        let m = boolean_bsp(a, b, op, name, strategi);
        if m.faces.is_empty() { return m; }
        let au = audit(&m);
        let skor = au.open_edges + au.bad_edges;
        if skor == 0 { return m; }
        if terbaik.as_ref().map_or(true, |(s, _)| skor < *s) {
            terbaik = Some((skor, m));
        }
    }
    terbaik.map(|(_, m)| m).unwrap_or_else(|| Mesh::new(name))
}

/// Inti BSP boolean (dipanggil `boolean` di thread ber-stack besar).
fn boolean_bsp(a: &Mesh, b: &Mesh, op: BoolOp, name: &str, strategi: Strategi) -> Mesh {
    boolean_bsp_mode(a, b, op, name, strategi, false)
}

/// `exact=true`: klasifikasi titik-vs-bidang eksak rasional i128
/// (tanpa snap epsilon); eps yang tersisa hanya toleransi
/// post-proses (las/T-junction) sebesar 1e-12 x diagonal, jauh di
/// bawah fitur 1e-9 x diagonal yang ingin dipertahankan.
fn boolean_bsp_mode(a: &Mesh, b: &Mesh, op: BoolOp, name: &str,
                    strategi: Strategi, exact: bool) -> Mesh {
    let eps = if exact {
        let (alo, ahi) = a.bbox();
        let (blo, bhi) = b.bbox();
        let lo = [alo[0].min(blo[0]), alo[1].min(blo[1]),
                  alo[2].min(blo[2])];
        let hi = [ahi[0].max(bhi[0]), ahi[1].max(bhi[1]),
                  ahi[2].max(bhi[2])];
        1e-12 * len(sub(hi, lo)).max(1e-12)
    } else {
        epsilon_model(a, b)
    };
    let mut na = Node::default();
    na.build(mesh_to_polygons(a, eps), eps, 0, strategi, exact);
    let mut nb = Node::default();
    nb.build(mesh_to_polygons(b, eps), eps, 0, strategi, exact);
    match op {
        BoolOp::Union => {
            na.clip_to(&nb, eps, exact);
            nb.clip_to(&na, eps, exact);
            nb.invert();
            nb.clip_to(&na, eps, exact);
            nb.invert();
            let mut polys = Vec::new();
            nb.all_polygons(&mut polys);
            na.build(polys, eps, 0, strategi, exact);
        }
        BoolOp::Difference => {
            na.invert();
            na.clip_to(&nb, eps, exact);
            nb.clip_to(&na, eps, exact);
            nb.invert();
            nb.clip_to(&na, eps, exact);
            nb.invert();
            let mut polys = Vec::new();
            nb.all_polygons(&mut polys);
            na.build(polys, eps, 0, strategi, exact);
            na.invert();
        }
        BoolOp::Intersect => {
            na.invert();
            nb.clip_to(&na, eps, exact);
            nb.invert();
            na.clip_to(&nb, eps, exact);
            nb.clip_to(&na, eps, exact);
            let mut polys = Vec::new();
            nb.all_polygons(&mut polys);
            na.build(polys, eps, 0, strategi, exact);
            na.invert();
        }
    }
    let mut polys = Vec::new();
    na.all_polygons(&mut polys);
    polygons_to_mesh(polys, name, eps)
}

// ------------------------- klasifikasi eksak rasional i128
//
// Perbaikan putaran 4: fitur lebih tipis dari ~1e-8 x diagonal
// selama ini ter-snap epsilon BSP. Jalur eksak terbatas di bawah
// mengklasifikasikan titik terhadap bidang pembelah dengan tanda
// determinan orient3d yang dihitung aritmetika rasional eksak
// i128 (setiap f64 adalah fraksi dyadic m * 2^e, jadi selisih
// koordinat eksak sebagai fraksi; determinan 3x3 sesudah
// penskalaan baris/kolom pangkat-dua yang tidak mengubah tanda).
//
// BATAS FEASIBILITY (jujur, terbukti dari konstruksi + tes):
// - Mantissa f64 53 bit; menyamakan penyebut 9 entri determinan
//   bisa menuntut geser sampai selisih eksponen koordinat.
//   Penskalaan baris/kolom membuang faktor 2 bersama, tetapi
//   kasus umum (koordinat acak besar + fitur 1e-9 relatif) tetap
//   bisa overflow i128: operasi checked mengembalikan None.
// - Titik potong edge-bidang tetap dihitung f64 (konstruksi tidak
//   eksak): klasifikasinya terhadap bidang lain eksak terhadap
//   koordinat hasil pembulatan itu, bukan titik potong sejati.
//   Post-proses las/T-junction memakai toleransi 1e-12 x diagonal.
// Jadi ini bukan CSG eksak penuh ala CGAL; ini jalur terbatas
// yang (a) mempertahankan fitur >= ~1e-9 x diagonal pada kasus
// kecil/koordinat wajar, dan (b) MELAPORKAN setiap fallback
// epsilon + hasil audit, sehingga kegagalan terdeteksi, tidak
// diam-diam merusak mesh.

thread_local! {
    /// Jumlah klasifikasi yang fallback ke epsilon f64 pada
    /// boolean eksak yang sedang berjalan di thread ini.
    static EXACT_FALLBACKS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// Fraksi dyadic eksak: nilai = num * 2^exp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frac128 {
    pub num: i128,
    pub exp: i32,
}

impl Frac128 {
    /// f64 -> fraksi eksak (None untuk NaN/inf).
    pub fn from_f64(v: f64) -> Option<Frac128> {
        if !v.is_finite() { return None; }
        if v == 0.0 { return Some(Frac128 { num: 0, exp: 0 }); }
        let bits = v.to_bits();
        let sign: i128 = if bits >> 63 == 1 { -1 } else { 1 };
        let raw_exp = ((bits >> 52) & 0x7FF) as i32;
        let frac = (bits & ((1u64 << 52) - 1)) as i128;
        if raw_exp == 0 {
            // Subnormal: nilai = frac * 2^-1074.
            Some(Frac128 { num: sign * frac, exp: -1074 })
        } else {
            Some(Frac128 {
                num: sign * (frac + (1i128 << 52)),
                exp: raw_exp - 1075,
            })
        }
    }
    /// Selisih eksak dua f64 sebagai fraksi (checked).
    pub fn diff_f64(a: f64, b: f64) -> Option<Frac128> {
        let (x, y) = (Frac128::from_f64(a)?, Frac128::from_f64(b)?);
        let e = x.exp.min(y.exp);
        let xn = shift_checked(x.num, x.exp - e)?;
        let yn = shift_checked(y.num, y.exp - e)?;
        Some(Frac128 { num: xn.checked_sub(yn)?, exp: e })
    }
    pub fn sign(&self) -> i32 {
        self.num.signum() as i32
    }
}

fn shift_checked(num: i128, shift: i32) -> Option<i128> {
    if num == 0 { return Some(0); }
    if shift < 0 { return None; }
    if shift >= 127 { return None; }
    num.checked_shl(shift as u32)
        .filter(|&v| v >> shift == num)
}

/// Tanda eksak determinan orient3d: positif bila `p` di sisi
/// normal segitiga a-b-c (aturan tangan kanan), negatif di sisi
/// lain, nol koplanar persis. None bila aritmetika i128 overflow
/// (kasus di luar batas jalur eksak terbatas) atau input tak
/// hingga — pemanggil wajib fallback terdeteksi, bukan menebak.
pub fn orient3d_exact_sign(a: V3, b: V3, c: V3, p: V3)
    -> Option<i32> {
    // Baris: b-a, c-a, p-a sebagai fraksi eksak.
    let mut m = [[Frac128 { num: 0, exp: 0 }; 3]; 3];
    for (i, q) in [b, c, p].iter().enumerate() {
        for j in 0..3 {
            m[i][j] = Frac128::diff_f64(q[j], a[j])?;
        }
    }
    // Samakan eksponen: entri integer = num << (exp - e_min).
    let e_min = m.iter().flatten()
        .filter(|f| f.num != 0).map(|f| f.exp).min()?;
    let mut v = [[0i128; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            v[i][j] = shift_checked(m[i][j].num, m[i][j].exp - e_min)?;
        }
    }
    // Penskalaan baris & kolom pangkat-dua (tanda determinan tak
    // berubah): buang faktor 2 bersama tiap baris/kolom supaya
    // determinan muat i128 pada kasus fitur tipis yang wajar.
    for _ in 0..2 {
        for row in v.iter_mut() {
            let tz = row.iter().filter(|&&x| x != 0)
                .map(|x| x.unsigned_abs().trailing_zeros())
                .min().unwrap_or(0);
            if tz > 0 {
                for x in row.iter_mut() { *x >>= tz; }
            }
        }
        for j in 0..3 {
            let tz = (0..3).map(|i| v[i][j])
                .filter(|&x| x != 0)
                .map(|x| x.unsigned_abs().trailing_zeros())
                .min().unwrap_or(0);
            if tz > 0 {
                for i in 0..3 { v[i][j] >>= tz; }
            }
        }
    }
    // Determinan checked: 6 suku hasil kali tiga entri.
    let term = |x: i128, y: i128, z: i128| -> Option<i128> {
        x.checked_mul(y)?.checked_mul(z)
    };
    let det = term(v[0][0], v[1][1], v[2][2])?
        .checked_add(term(v[0][1], v[1][2], v[2][0])?)?
        .checked_add(term(v[0][2], v[1][0], v[2][1])?)?
        .checked_sub(term(v[0][2], v[1][1], v[2][0])?)?
        .checked_sub(term(v[0][1], v[1][0], v[2][2])?)?
        .checked_sub(term(v[0][0], v[1][2], v[2][1])?)?;
    Some(det.signum() as i32)
}

/// Laporan [`boolean_exact`]: kegagalan jalur eksak selalu
/// terlihat di sini (fallback > 0 dan/atau audit tidak bersih),
/// tidak pernah diam-diam.
#[derive(Clone, Copy, Debug)]
pub struct ExactBoolReport {
    /// Klasifikasi yang overflow i128 / tanpa bidang pendefinisi
    /// dan fallback ke epsilon f64.
    pub exact_fallbacks: usize,
    pub open_edges: usize,
    pub bad_edges: usize,
    pub volume: f64,
    /// True bila hasil kosong atau manifold tertutup bersih.
    pub audit_clean: bool,
}

/// Boolean jalur eksak terbatas: klasifikasi titik-vs-bidang
/// rasional i128 tanpa snap epsilon (fitur ~1e-9 x diagonal
/// bertahan pada kasus kecil), post-proses toleransi
/// 1e-12 x diagonal. Strategi bidang dicoba seperti `boolean`
/// dan hasil audit terbaik disimpan; laporan menyertai mesh
/// supaya fallback/kegagalan terdeteksi pemanggil. Untuk mesh
/// besar/koordinat ekstrem jalur ini bisa fallback sebagian —
/// lihat dokumentasi batas di atas; `boolean` biasa tetap jalur
/// utama produksi.
pub fn boolean_exact(a: &Mesh, b: &Mesh, op: BoolOp, name: &str)
    -> (Mesh, ExactBoolReport) {
    if a.faces.is_empty() || b.faces.is_empty() {
        let m = boolean(a, b, op, name);
        let au = audit(&m);
        return (m.clone(), ExactBoolReport {
            exact_fallbacks: 0,
            open_edges: au.open_edges,
            bad_edges: au.bad_edges,
            volume: m.volume(),
            audit_clean: m.faces.is_empty()
                || au.is_closed_manifold(),
        });
    }
    let n_face = a.faces.len() + b.faces.len();
    let stack = (n_face.saturating_mul(4_096)).clamp(32 << 20, 512 << 20);
    let (a_owned, b_owned, name_owned) =
        (a.clone(), b.clone(), name.to_string());
    let run = move || {
        let mut terbaik: Option<(usize, usize, Mesh)> = None;
        for strategi in [Strategi::Pertama, Strategi::Terbesar,
                         Strategi::Terakhir] {
            EXACT_FALLBACKS.with(|c| c.set(0));
            let m = boolean_bsp_mode(&a_owned, &b_owned, op,
                                     &name_owned, strategi, true);
            let fallbacks = EXACT_FALLBACKS.with(|c| c.get());
            if m.faces.is_empty() {
                return (m, fallbacks);
            }
            let au = audit(&m);
            let skor = au.open_edges + au.bad_edges;
            if skor == 0 {
                return (m, fallbacks);
            }
            if terbaik.as_ref().map_or(true, |(s, _, _)| skor < *s) {
                terbaik = Some((skor, fallbacks, m));
            }
        }
        let (_, fallbacks, m) = terbaik
            .unwrap_or((0, 0, Mesh::new(&name_owned)));
        (m, fallbacks)
    };
    let (m, fallbacks) = match std::thread::Builder::new()
        .stack_size(stack).spawn(run) {
        Ok(handle) => match handle.join() {
            Ok(r) => r,
            Err(payload) => std::panic::resume_unwind(payload),
        },
        Err(_) => {
            // Gagal membuat thread: jalankan langsung (rekursi BSP
            // kasus kecil masih aman).
            let mut terbaik: Option<(usize, usize, Mesh)> = None;
            for strategi in [Strategi::Pertama, Strategi::Terbesar,
                             Strategi::Terakhir] {
                EXACT_FALLBACKS.with(|c| c.set(0));
                let mm = boolean_bsp_mode(a, b, op, name, strategi, true);
                let fb = EXACT_FALLBACKS.with(|c| c.get());
                if mm.faces.is_empty() {
                    terbaik = Some((0, fb, mm));
                    break;
                }
                let au = audit(&mm);
                let skor = au.open_edges + au.bad_edges;
                if skor == 0 {
                    terbaik = Some((0, fb, mm));
                    break;
                }
                if terbaik.as_ref().map_or(true, |(s, _, _)| skor < *s) {
                    terbaik = Some((skor, fb, mm));
                }
            }
            let (_, fb, mm) = terbaik
                .unwrap_or((0, 0, Mesh::new(name)));
            (mm, fb)
        }
    };
    let au = audit(&m);
    let report = ExactBoolReport {
        exact_fallbacks: fallbacks,
        open_edges: au.open_edges,
        bad_edges: au.bad_edges,
        volume: m.volume(),
        audit_clean: m.faces.is_empty() || au.is_closed_manifold(),
    };
    (m, report)
}
