//! Mesh segitiga dengan grup bernama (named faces) + audit manifold.
use std::collections::HashMap;

pub type V3 = [f64; 3];

pub fn add(a: V3, b: V3) -> V3 { [a[0]+b[0], a[1]+b[1], a[2]+b[2]] }
pub fn sub(a: V3, b: V3) -> V3 { [a[0]-b[0], a[1]-b[1], a[2]-b[2]] }
pub fn scale(a: V3, s: f64) -> V3 { [a[0]*s, a[1]*s, a[2]*s] }
pub fn dot(a: V3, b: V3) -> f64 { a[0]*b[0] + a[1]*b[1] + a[2]*b[2] }
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]
}
pub fn len(a: V3) -> f64 { dot(a, a).sqrt() }
pub fn norm(a: V3) -> V3 { let l = len(a); if l == 0.0 { [0.0;3] } else { scale(a, 1.0/l) } }
pub fn lerp(a: V3, b: V3, t: f64) -> V3 { add(a, scale(sub(b, a), t)) }

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<V3>,
    pub faces: Vec<[u32; 3]>,
    /// Indeks grup untuk tiap face (named faces).
    pub face_group: Vec<u32>,
    pub groups: Vec<String>,
    /// UV per vertex (kosong bila belum di-unwrap; bila terisi,
    /// panjangnya sama dengan `vertices`).
    pub uvs: Vec<[f64; 2]>,
    /// UV per face-corner (seam): kosong bila belum ada; bila
    /// terisi panjangnya sama dengan `faces`, entri ke-i = UV
    /// ketiga corner face i sejajar `faces[i]`. Sumber kebenaran
    /// UV bila ada; `uvs` per-vertex dipertahankan sebagai
    /// fallback tersinkron (corner pertama tiap vertex) supaya
    /// kode lama (render/ops) tetap jalan.
    pub face_uvs: Vec<[[f64; 2]; 3]>,
    /// Warna cat per vertex (kosong bila belum dicat; bila terisi
    /// panjangnya sama dengan `vertices`). Texture painting tahap 3.
    pub vertex_colors: Vec<[f64; 3]>,
    /// Warna cat per face (kosong bila belum dicat; bila terisi
    /// panjangnya sama dengan `faces`).
    pub face_colors: Vec<[f64; 3]>,
}

impl Mesh {
    pub fn new(group: &str) -> Self {
        Mesh { vertices: vec![], faces: vec![], face_group: vec![],
               groups: vec![group.to_string()], uvs: vec![],
               face_uvs: vec![],
               vertex_colors: vec![], face_colors: vec![] }
    }
    pub fn group_id(&mut self, name: &str) -> u32 {
        if let Some(i) = self.groups.iter().position(|g| g == name) { return i as u32; }
        self.groups.push(name.to_string());
        (self.groups.len() - 1) as u32
    }
    pub fn push_vert(&mut self, v: V3) -> u32 {
        self.vertices.push(v);
        (self.vertices.len() - 1) as u32
    }
    pub fn push_face(&mut self, a: u32, b: u32, c: u32, group: u32) {
        if a == b || b == c || a == c { return; }
        // Jaga face_uvs sejajar faces: corner baru mewarisi UV
        // per-vertex bila ada, selain itu [0,0].
        if self.face_uvs.len() == self.faces.len()
            && !self.face_uvs.is_empty() {
            let g = |i: u32| self.uvs.get(i as usize)
                .copied().unwrap_or([0.0, 0.0]);
            self.face_uvs.push([g(a), g(b), g(c)]);
        }
        self.faces.push([a, b, c]);
        self.face_group.push(group);
    }
    pub fn push_quad(&mut self, a: u32, b: u32, c: u32, d: u32, group: u32) {
        self.push_face(a, b, c, group);
        self.push_face(a, c, d, group);
    }
    pub fn face_normal(&self, f: [u32; 3]) -> V3 {
        let (a, b, c) = (self.vertices[f[0] as usize],
                         self.vertices[f[1] as usize],
                         self.vertices[f[2] as usize]);
        norm(cross(sub(b, a), sub(c, a)))
    }
    /// Volume bertanda (teorema divergensi). Positif bila winding keluar.
    pub fn volume(&self) -> f64 {
        let mut v = 0.0;
        for f in &self.faces {
            let (a, b, c) = (self.vertices[f[0] as usize],
                             self.vertices[f[1] as usize],
                             self.vertices[f[2] as usize]);
            v += dot(a, cross(b, c)) / 6.0;
        }
        v
    }
    pub fn bbox(&self) -> (V3, V3) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for v in &self.vertices {
            for i in 0..3 { lo[i] = lo[i].min(v[i]); hi[i] = hi[i].max(v[i]); }
        }
        (lo, hi)
    }
    pub fn translate(&mut self, d: V3) {
        for v in &mut self.vertices { *v = add(*v, d); }
    }
    pub fn scale_xyz(&mut self, s: V3) {
        for v in &mut self.vertices { *v = [v[0]*s[0], v[1]*s[1], v[2]*s[2]]; }
        if s[0]*s[1]*s[2] < 0.0 { self.flip(); }
    }
    /// Rotasi derajat, urutan X lalu Y lalu Z, terhadap origin.
    pub fn rotate_deg(&mut self, r: V3) {
        let (sx, cx) = r[0].to_radians().sin_cos();
        let (sy, cy) = r[1].to_radians().sin_cos();
        let (sz, cz) = r[2].to_radians().sin_cos();
        for v in &mut self.vertices {
            let [x, y, z] = *v;
            let (y, z) = (y*cx - z*sx, y*sx + z*cx);
            let (x, z) = (x*cy + z*sy, -x*sy + z*cy);
            let (x, y) = (x*cz - y*sz, x*sz + y*cz);
            *v = [x, y, z];
        }
    }
    pub fn flip(&mut self) {
        for f in &mut self.faces { f.swap(1, 2); }
        for fu in &mut self.face_uvs { fu.swap(1, 2); }
    }

    // ------------------------------------------ UV per-corner
    /// True bila UV per-corner valid (sejajar faces, tak kosong).
    pub fn has_face_uvs(&self) -> bool {
        !self.faces.is_empty() && self.face_uvs.len() == self.faces.len()
    }
    /// True bila ada UV bentuk apa pun (per-corner atau per-vertex).
    pub fn has_uvs(&self) -> bool {
        self.has_face_uvs()
            || (self.uvs.len() == self.vertices.len()
                && !self.uvs.is_empty())
    }
    /// UV ketiga corner face `fi`: dari face_uvs bila ada,
    /// selain itu dari uvs per-vertex; None bila tak ada UV.
    pub fn face_corner_uvs(&self, fi: usize) -> Option<[[f64; 2]; 3]> {
        if self.has_face_uvs() {
            return self.face_uvs.get(fi).copied();
        }
        if self.uvs.len() == self.vertices.len() && !self.uvs.is_empty() {
            let f = *self.faces.get(fi)?;
            return Some([self.uvs[f[0] as usize],
                         self.uvs[f[1] as usize],
                         self.uvs[f[2] as usize]]);
        }
        None
    }
    /// Perluas UV per-vertex menjadi per-corner (tanpa seam).
    /// False bila tidak ada UV per-vertex valid.
    pub fn sync_face_uvs_from_vertex(&mut self) -> bool {
        if self.uvs.len() != self.vertices.len() || self.uvs.is_empty() {
            return false;
        }
        self.face_uvs = self.faces.iter().map(|f| {
            [self.uvs[f[0] as usize], self.uvs[f[1] as usize],
             self.uvs[f[2] as usize]]
        }).collect();
        true
    }
    /// Sinkronkan fallback per-vertex dari per-corner: corner
    /// pertama yang menyentuh vertex menang (seam terlipat di
    /// fallback, utuh di face_uvs). Vertex tanpa face = (0,0).
    pub fn sync_vertex_uvs_from_corners(&mut self) {
        if !self.has_face_uvs() { return; }
        let mut uvs = vec![[0.0, 0.0]; self.vertices.len()];
        let mut seen = vec![false; self.vertices.len()];
        for (fi, f) in self.faces.iter().enumerate() {
            for c in 0..3 {
                let vi = f[c] as usize;
                if vi < uvs.len() && !seen[vi] {
                    uvs[vi] = self.face_uvs[fi][c];
                    seen[vi] = true;
                }
            }
        }
        self.uvs = uvs;
    }
    /// Pasang UV per-corner (panjang harus = faces) + sinkron
    /// fallback per-vertex.
    pub fn set_face_uvs(&mut self, face_uvs: Vec<[[f64; 2]; 3]>)
        -> Result<(), String> {
        if face_uvs.len() != self.faces.len() {
            return Err(format!(
                "face_uvs: {} entri, faces {}", face_uvs.len(),
                self.faces.len()));
        }
        self.face_uvs = face_uvs;
        self.sync_vertex_uvs_from_corners();
        Ok(())
    }
    /// Unwrap per-corner: `box` memproyeksikan tiap face dari
    /// sumbu dominan normal FACE (bukan normal vertex), jadi
    /// vertex bersama antar-muka kubus mendapat UV beda per
    /// muka (seam sejati); 6 grup muka di atlas 3x2. `planar` proyeksi XY per corner.
    /// Hasil di face_uvs + fallback per-vertex tersinkron.
    pub fn uv_unwrap_corners(&mut self, mode: &str, scale_uv: f64)
        -> Result<(), String> {
        let (lo, hi) = self.bbox();
        let size = sub(hi, lo);
        let proj = |v: V3, a: usize, b: usize| {
            let da = if size[a] > 0.0 { size[a] } else { 1.0 };
            let db = if size[b] > 0.0 { size[b] } else { 1.0 };
            [(v[a] - lo[a]) / da * scale_uv,
             (v[b] - lo[b]) / db * scale_uv]
        };
        let mut out: Vec<[[f64; 2]; 3]> =
            Vec::with_capacity(self.faces.len());
        for f in &self.faces {
            // Box: 6 grup muka (sumbu dominan x tanda) ditaruh
            // di sel atlas 3x2 berbeda supaya tidak tumpang
            // tindih dan seam antar-muka penuh.
            let (a, b, cell) = match mode {
                "planar" => (0, 1, None),
                "box" => {
                    let n = self.face_normal(*f);
                    let (axis, ab) =
                        if n[0].abs() >= n[1].abs()
                            && n[0].abs() >= n[2].abs() {
                            (0, (1, 2))
                        } else if n[1].abs() >= n[2].abs() {
                            (1, (0, 2))
                        } else {
                            (2, (0, 1))
                        };
                    let group = axis * 2
                        + usize::from(n[axis] < 0.0);
                    (ab.0, ab.1, Some(group))
                }
                other => return Err(format!(
                    "uv: mode '{}' tidak dikenal (box|planar)", other)),
            };
            let place = |uv: [f64; 2]| match cell {
                // Inset 1% per sel: edge antar-sel tidak
                // pernah berimpit persis (anti-bleed + seam).
                Some(g) => [
                    ((0.01 + 0.98 * uv[0] / scale_uv.max(1e-12))
                        / 3.0 + (g % 3) as f64 / 3.0) * scale_uv,
                    ((0.01 + 0.98 * uv[1] / scale_uv.max(1e-12))
                        / 2.0 + (g / 3) as f64 / 2.0) * scale_uv,
                ],
                None => uv,
            };
            out.push([
                place(proj(self.vertices[f[0] as usize], a, b)),
                place(proj(self.vertices[f[1] as usize], a, b)),
                place(proj(self.vertices[f[2] as usize], a, b)),
            ]);
        }
        self.face_uvs = out;
        self.sync_vertex_uvs_from_corners();
        Ok(())
    }
    /// Transform UV (skala/offset/rotasi thd (0.5,0.5), semantik
    /// sama `ops::uv_transform`) menghormati per-corner: kedua
    /// representasi ditransformasi. Bila hanya per-vertex,
    /// diperluas dulu ke per-corner.
    pub fn uv_transform_corners(&mut self, scale_uv: [f64; 2],
                                offset: [f64; 2], rotate_deg: f64)
        -> Result<(), String> {
        if !self.has_face_uvs() && !self.sync_face_uvs_from_vertex() {
            return Err("uvtransform: objek belum punya UV                         (jalankan `uv <nama> box` dulu)".into());
        }
        let (s, c) = rotate_deg.to_radians().sin_cos();
        let xf = |uv: &mut [f64; 2]| {
            let x = (uv[0] - 0.5) * scale_uv[0];
            let y = (uv[1] - 0.5) * scale_uv[1];
            uv[0] = 0.5 + x * c - y * s + offset[0];
            uv[1] = 0.5 + x * s + y * c + offset[1];
        };
        for fu in &mut self.face_uvs { for uv in fu { xf(uv); } }
        self.sync_vertex_uvs_from_corners();
        Ok(())
    }
    /// Jumlah corner yang UV-nya beda dari corner lain pada
    /// vertex yang sama (bukti seam); 0 tanpa face_uvs.
    pub fn uv_seam_corner_count(&self) -> usize {
        if !self.has_face_uvs() { return 0; }
        let mut first: Vec<Option<[f64; 2]>> =
            vec![None; self.vertices.len()];
        let mut n = 0;
        for (fi, f) in self.faces.iter().enumerate() {
            for c in 0..3 {
                let vi = f[c] as usize;
                match first.get(vi).copied().flatten() {
                    None => {
                        if vi < first.len() {
                            first[vi] = Some(self.face_uvs[fi][c]);
                        }
                    }
                    Some(u) => {
                        let v = self.face_uvs[fi][c];
                        if (u[0] - v[0]).abs() > 1e-12
                            || (u[1] - v[1]).abs() > 1e-12 { n += 1; }
                    }
                }
            }
        }
        n
    }
    /// Gabung mesh lain ke mesh ini (grup dipertahankan namanya).
    pub fn merge(&mut self, other: &Mesh) {
        let base = self.vertices.len() as u32;
        // UV per-corner gabungan: perluas dari per-vertex bila
        // perlu; kosong bila salah satu pihak tanpa UV sama sekali
        // (kecuali pihak itu tanpa face).
        let corner_of = |m: &Mesh| -> Option<Vec<[[f64; 2]; 3]>> {
            if m.has_face_uvs() { return Some(m.face_uvs.clone()); }
            if m.faces.is_empty() { return Some(vec![]); }
            if m.uvs.len() == m.vertices.len() && !m.uvs.is_empty() {
                return Some(m.faces.iter().map(|f| {
                    [m.uvs[f[0] as usize], m.uvs[f[1] as usize],
                     m.uvs[f[2] as usize]]
                }).collect());
            }
            None
        };
        let combined_face_uvs = match (corner_of(self), corner_of(other)) {
            (Some(mut a), Some(b)) => { a.extend_from_slice(&b); a }
            _ => vec![],
        };
        if self.uvs.len() == self.vertices.len()
            && other.uvs.len() == other.vertices.len() {
            self.uvs.extend_from_slice(&other.uvs);
        } else if !self.vertices.is_empty() || !other.vertices.is_empty() {
            // Salah satu tanpa UV: UV gabungan tidak valid lagi.
            if !(self.vertices.is_empty() && other.uvs.len() == other.vertices.len()) {
                self.uvs.clear();
            } else {
                self.uvs = other.uvs.clone();
            }
        }
        // Warna cat: hanya valid bila kedua mesh punya & selaras.
        if self.vertex_colors.len() == self.vertices.len()
            && other.vertex_colors.len() == other.vertices.len()
            && !self.vertices.is_empty() {
            self.vertex_colors.extend_from_slice(&other.vertex_colors);
        } else if self.vertices.is_empty()
            && other.vertex_colors.len() == other.vertices.len() {
            self.vertex_colors = other.vertex_colors.clone();
        } else {
            self.vertex_colors.clear();
        }
        if self.face_colors.len() == self.faces.len()
            && other.face_colors.len() == other.faces.len()
            && !self.faces.is_empty() {
            self.face_colors.extend_from_slice(&other.face_colors);
        } else if self.faces.is_empty()
            && other.face_colors.len() == other.faces.len() {
            self.face_colors = other.face_colors.clone();
        } else {
            self.face_colors.clear();
        }
        self.vertices.extend_from_slice(&other.vertices);
        // Kosongkan sementara supaya push_face tidak menyisipkan
        // placeholder; dipasang utuh sesudahnya.
        let saved_face_uvs = std::mem::take(&mut self.face_uvs);
        let _ = saved_face_uvs;
        for (i, f) in other.faces.iter().enumerate() {
            let gname = &other.groups[other.face_group[i] as usize];
            let g = self.group_id(gname);
            self.push_face(f[0]+base, f[1]+base, f[2]+base, g);
        }
        self.face_uvs = combined_face_uvs;
        if self.has_face_uvs() { self.sync_vertex_uvs_from_corners(); }
    }
    /// Las vertex yang berimpit (toleransi jarak 1e-7), buang face degenerat.
    pub fn weld(&mut self) {
        let mut verts: Vec<V3> = Vec::new();
        let mut remap: Vec<u32> = Vec::with_capacity(self.vertices.len());
        for v in &self.vertices {
            let mut found = None;
            for (i, u) in verts.iter().enumerate() {
                if len(sub(*v, *u)) < 1e-7 { found = Some(i as u32); break; }
            }
            let id = match found {
                Some(i) => i,
                None => { verts.push(*v); (verts.len() - 1) as u32 }
            };
            remap.push(id);
        }
        let mut faces = Vec::new();
        let mut fg = Vec::new();
        let mut fc = Vec::new();
        let mut fu = Vec::new();
        let has_fc = self.face_colors.len() == self.faces.len();
        let has_fu = self.has_face_uvs();
        for (i, f) in self.faces.iter().enumerate() {
            let nf = [remap[f[0] as usize], remap[f[1] as usize], remap[f[2] as usize]];
            if nf[0] != nf[1] && nf[1] != nf[2] && nf[0] != nf[2] {
                faces.push(nf);
                fg.push(self.face_group[i]);
                if has_fc { fc.push(self.face_colors[i]); }
                if has_fu { fu.push(self.face_uvs[i]); }
            }
        }
        if has_fc { self.face_colors = fc; }
        if has_fu { self.face_uvs = fu; }
        if self.uvs.len() == remap.len() {
            let mut uvs = vec![[0.0, 0.0]; verts.len()];
            let mut seen = vec![false; verts.len()];
            for (i, &r) in remap.iter().enumerate() {
                if !seen[r as usize] { uvs[r as usize] = self.uvs[i]; seen[r as usize] = true; }
            }
            self.uvs = uvs;
        } else {
            self.uvs.clear();
        }
        if self.vertex_colors.len() == remap.len() {
            let mut cols = vec![[1.0, 1.0, 1.0]; verts.len()];
            let mut seen = vec![false; verts.len()];
            for (i, &r) in remap.iter().enumerate() {
                if !seen[r as usize] {
                    cols[r as usize] = self.vertex_colors[i];
                    seen[r as usize] = true;
                }
            }
            self.vertex_colors = cols;
        } else {
            self.vertex_colors.clear();
        }
        self.vertices = verts;
        self.faces = faces;
        self.face_group = fg;
        if self.has_face_uvs() { self.sync_vertex_uvs_from_corners(); }
    }

    /// Titik tengah vertex (centroid sederhana).
    pub fn centroid(&self) -> V3 {
        if self.vertices.is_empty() { return [0.0; 3]; }
        let mut c = [0.0; 3];
        for v in &self.vertices { c = add(c, *v); }
        scale(c, 1.0 / self.vertices.len() as f64)
    }

    /// Normal halus per vertex (rata-rata normal face berbobot luas).
    pub fn vertex_normals(&self) -> Vec<V3> {
        let mut ns = vec![[0.0; 3]; self.vertices.len()];
        for f in &self.faces {
            let (a, b, c) = (self.vertices[f[0] as usize],
                             self.vertices[f[1] as usize],
                             self.vertices[f[2] as usize]);
            let n = cross(sub(b, a), sub(c, a));
            for &i in f { ns[i as usize] = add(ns[i as usize], n); }
        }
        ns.iter().map(|n| norm(*n)).collect()
    }

    /// Buang pasangan face identik berlawanan arah (mis. bidang temu
    /// hasil mirror) dan vertex yatim.
    pub fn remove_opposite_duplicate_faces(&mut self) {
        let mut kill = vec![false; self.faces.len()];
        for i in 0..self.faces.len() {
            if kill[i] { continue; }
            let f = self.faces[i];
            for j in i+1..self.faces.len() {
                if kill[j] { continue; }
                let g = self.faces[j];
                let same_set = f.iter().all(|v| g.contains(v));
                let opposite = (g == [f[0], f[2], f[1]])
                    || (g == [f[2], f[1], f[0]])
                    || (g == [f[1], f[0], f[2]]);
                if same_set && opposite { kill[i] = true; kill[j] = true; break; }
            }
        }
        if kill.iter().any(|k| *k) {
            let mut faces = Vec::new();
            let mut fg = Vec::new();
            let mut fc = Vec::new();
            let mut fu = Vec::new();
            let has_fc = self.face_colors.len() == self.faces.len();
            let has_fu = self.has_face_uvs();
            for (i, f) in self.faces.iter().enumerate() {
                if !kill[i] {
                    faces.push(*f);
                    fg.push(self.face_group[i]);
                    if has_fc { fc.push(self.face_colors[i]); }
                    if has_fu { fu.push(self.face_uvs[i]); }
                }
            }
            self.faces = faces;
            self.face_group = fg;
            if has_fc { self.face_colors = fc; }
            if has_fu { self.face_uvs = fu; }
        }
        self.compact();
    }

    /// Buang vertex yang tidak dipakai face mana pun.
    pub fn compact(&mut self) {
        let mut used = vec![false; self.vertices.len()];
        for f in &self.faces { for &i in f { used[i as usize] = true; } }
        if used.iter().all(|u| *u) { return; }
        let mut remap = vec![0u32; self.vertices.len()];
        let mut verts = Vec::new();
        let mut uvs = Vec::new();
        let mut cols = Vec::new();
        let has_uv = self.uvs.len() == self.vertices.len();
        let has_vc = self.vertex_colors.len() == self.vertices.len();
        for (i, v) in self.vertices.iter().enumerate() {
            if used[i] {
                remap[i] = verts.len() as u32;
                verts.push(*v);
                if has_uv { uvs.push(self.uvs[i]); }
                if has_vc { cols.push(self.vertex_colors[i]); }
            }
        }
        for f in &mut self.faces {
            for i in f.iter_mut() { *i = remap[*i as usize]; }
        }
        self.vertices = verts;
        self.uvs = if has_uv { uvs } else { vec![] };
        self.vertex_colors = if has_vc { cols } else { vec![] };
    }

    /// Perbaiki T-junction hasil CSG: vertex yang terletak tepat di edge
    /// face lain membelah face itu, supaya audit edge jadi tertutup.
    pub fn repair_t_junctions(&mut self) {
        loop {
            let mut split_done = false;
            'outer: for fi in 0..self.faces.len() {
                let f = self.faces[fi];
                for e in 0..3 {
                    let (a, b, c) = (f[e], f[(e+1)%3], f[(e+2)%3]);
                    let (pa, pb) = (self.vertices[a as usize], self.vertices[b as usize]);
                    let ab = sub(pb, pa);
                    let ab_len = len(ab);
                    if ab_len == 0.0 { continue; }
                    for vi in 0..self.vertices.len() {
                        let v = vi as u32;
                        if v == a || v == b || v == c { continue; }
                        let pv = self.vertices[vi];
                        let t = dot(sub(pv, pa), ab) / (ab_len * ab_len);
                        if t <= 1e-9 || t >= 1.0 - 1e-9 { continue; }
                        let proj = add(pa, scale(ab, t));
                        if len(sub(pv, proj)) < 1e-7 {
                            let g = self.face_group[fi];
                            if self.face_colors.len() == self.faces.len() {
                                let fc = self.face_colors[fi];
                                self.face_colors.push(fc);
                            }
                            if self.has_face_uvs() {
                                // UV titik belah = interpolasi
                                // corner a..b pada t yang sama.
                                let fu = self.face_uvs[fi];
                                let (ua, ub, uc) =
                                    (fu[e], fu[(e + 1) % 3],
                                     fu[(e + 2) % 3]);
                                let uv_v = [
                                    ua[0] + (ub[0] - ua[0]) * t,
                                    ua[1] + (ub[1] - ua[1]) * t];
                                self.face_uvs[fi] = [ua, uv_v, uc];
                                self.face_uvs.push([uv_v, ub, uc]);
                            }
                            self.faces[fi] = [a, v, c];
                            self.faces.push([v, b, c]);
                            self.face_group.push(g);
                            split_done = true;
                            break 'outer;
                        }
                    }
                }
            }
            if !split_done { break; }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Audit {
    pub vertices: usize,
    pub faces: usize,
    /// Edge tanpa pasangan berlawanan arah = lubang/batas terbuka.
    pub open_edges: usize,
    /// Edge dipakai >2 face atau arah sama dua kali = non-manifold.
    pub bad_edges: usize,
    pub volume: f64,
    pub bbox_min: V3,
    pub bbox_max: V3,
}

impl Audit {
    pub fn is_closed_manifold(&self) -> bool {
        self.open_edges == 0 && self.bad_edges == 0 && self.faces > 0
    }
    pub fn summary(&self) -> String {
        format!(
            "vertex={} face={} volume={:.4} bbox=[{:.2},{:.2},{:.2}]..[{:.2},{:.2},{:.2}] lubang(edge terbuka)={} edge rusak={} manifold tertutup={}",
            self.vertices, self.faces, self.volume,
            self.bbox_min[0], self.bbox_min[1], self.bbox_min[2],
            self.bbox_max[0], self.bbox_max[1], self.bbox_max[2],
            self.open_edges, self.bad_edges,
            if self.is_closed_manifold() { "YA" } else { "TIDAK" })
    }
}

pub fn audit(mesh: &Mesh) -> Audit {
    let mut directed: HashMap<(u32, u32), i32> = HashMap::new();
    for f in &mesh.faces {
        for i in 0..3 {
            let (a, b) = (f[i], f[(i+1) % 3]);
            *directed.entry((a, b)).or_insert(0) += 1;
        }
    }
    let mut open = 0;
    let mut bad = 0;
    for (&(a, b), &n) in &directed {
        if n > 1 { bad += 1; }
        match directed.get(&(b, a)) {
            None => open += 1,
            Some(&m) if m > 1 && a < b => {}
            _ => {}
        }
    }
    let (lo, hi) = mesh.bbox();
    Audit { vertices: mesh.vertices.len(), faces: mesh.faces.len(),
            open_edges: open, bad_edges: bad, volume: mesh.volume(),
            bbox_min: lo, bbox_max: hi }
}

/// Tekstur tahap 3 (dari UV; tanpa UV dipakai koordinat dunia XY).
/// `color2` = warna kedua checker / warna gelap noise; warna dasar
/// objek = warna pertama. `Image` = tekstur gambar (mis. hasil
/// `render::load_ppm`): `pixels` RGB baris dari atas (baris pertama
/// = tepi atas gambar, v=1), nilai 0..1 apa adanya, `scale` =
/// pengulangan (tiling) UV. Warna gambar menggantikan warna dasar.
#[derive(Clone, Debug, PartialEq)]
pub enum Texture {
    None,
    Checker { scale: f64, color2: [f64; 3] },
    Noise { scale: f64, color2: [f64; 3] },
    Image { width: usize, height: usize,
            pixels: Vec<[f64; 3]>, scale: f64 },
    /// Tekstur gambar ber-alpha (PNG transparan, karakter 2D):
    /// piksel RGBA 0..1 baris dari atas. Alpha di bawah
    /// `Object::alpha_cutoff` = tembus (cutout) di raster,
    /// path tracer, dan shadow map (bayangan mengikuti bentuk).
    ImageAlpha { width: usize, height: usize,
                 pixels: Vec<[f64; 4]>, scale: f64 },
}

impl Default for Texture {
    fn default() -> Self { Texture::None }
}

#[derive(Clone, Debug)]
pub struct Object {
    pub name: String,
    pub mesh: Mesh,
    /// Warna material dasar (base color PBR) RGB 0..1.
    pub color: [f64; 3],
    /// PBR roughness 0..1 (0 = licin mengkilap, 1 = kasar matte).
    pub roughness: f64,
    /// PBR metallic 0..1 (0 = dielektrik, 1 = logam).
    pub metallic: f64,
    /// Emisi cahaya sendiri RGB (0 = tidak memancar).
    pub emission: [f64; 3],
    /// Tekstur prosedural (checker/noise).
    pub texture: Texture,
    /// Koleksi/layer tempat objek berada.
    pub collection: String,
    /// Objek tersembunyi tetap di-export, tapi ditandai di `list`;
    /// render melewatinya.
    pub visible: bool,
    /// Shader node graph tahap 6 (None = material PBR biasa).
    pub shader: Option<crate::stage6::ShaderGraph>,
    /// Kekuatan subsurface scattering (SSS) 0..1: 0 = mati
    /// (perilaku lama), 1 = diffuse diganti hamburan bawah
    /// permukaan penuh. Dipakai path tracer (random walk +
    /// translucency ketebalan) dan raster (translucency).
    pub sss_strength: f64,
    /// Warna hamburan SSS RGB (mis. kulit kemerahan, lilin oranye).
    pub sss_color: [f64; 3],
    /// Radius hamburan per kanal RGB: jarak bebas rata-rata
    /// relatif cahaya di dalam material sebelum terserap,
    /// dikali `sss_scale`. Kanal lebih besar = menembus lebih jauh.
    pub sss_radius: [f64; 3],
    /// Skala SSS dalam satuan dunia: mean free path kanal k =
    /// `sss_radius[k] * sss_scale`.
    pub sss_scale: f64,
    /// Material unlit: warna dasar/tekstur tampil rata apa adanya
    /// (diinterpretasikan sRGB, tidak dipengaruhi lampu/bayangan)
    /// — karakter kartun 2D. Alpha cutout tetap berlaku.
    pub unlit: bool,
    /// Billboard silindris: objek diputar mengelilingi sumbu Z
    /// di centroid-nya supaya selalu menghadap kamera (karakter
    /// 2D tidak terlihat gepeng saat kamera bergerak). Asumsi
    /// arah hadap awal = -Y (seperti perintah `sprite`).
    pub billboard: bool,
    /// Ambang alpha cutout tekstur transparan (0..1).
    pub alpha_cutoff: f64,
}

impl Object {
    pub fn new(name: &str, mesh: Mesh) -> Self {
        Object { name: name.to_string(), mesh, color: [0.8, 0.8, 0.8],
                 roughness: 0.6, metallic: 0.0, emission: [0.0; 3],
                 texture: Texture::None,
                 collection: "Scene".to_string(), visible: true,
                 shader: None, sss_strength: 0.0,
                 sss_color: [1.0, 0.55, 0.4],
                 sss_radius: [1.0, 0.6, 0.4], sss_scale: 0.25,
                 unlit: false, billboard: false, alpha_cutoff: 0.5 }
    }
}

/// Kamera perspektif tahap 3. Sumbu Z ke atas.
#[derive(Clone, Debug)]
pub struct Camera {
    pub position: V3,
    pub target: V3,
    pub up: V3,
    /// Field of view vertikal, derajat.
    pub fov_deg: f64,
    /// Jarak fokus depth of field (blur kedalaman) dalam satuan
    /// dunia dari posisi kamera. 0 = otomatis: jarak ke `target`.
    pub focus_distance: f64,
    /// Radius bukaan lensa (aperture) dalam satuan dunia untuk
    /// depth of field. 0 = pinhole, semua tajam (perilaku lama).
    /// Makin besar makin kuat blur di luar fokus. DSL `fstop N`
    /// memetakannya ke `0.5 / N` (f/1.4 ~ 0.36, f/8 ~ 0.06).
    pub aperture: f64,
}

impl Camera {
    /// Jarak fokus efektif: `focus_distance` bila > 0, selain itu
    /// jarak kamera ke target.
    pub fn focus_distance_eff(&self) -> f64 {
        if self.focus_distance > 0.0 && self.focus_distance.is_finite() {
            self.focus_distance
        } else {
            len(sub(self.target, self.position)).max(1e-6)
        }
    }
    /// Radius bukaan dari f-stop ternormalisasi (fokal acuan 1
    /// satuan dunia): aperture = 0.5 / fstop.
    pub fn aperture_from_fstop(fstop: f64) -> f64 {
        if fstop > 0.0 && fstop.is_finite() { 0.5 / fstop } else { 0.0 }
    }
}

impl Default for Camera {
    fn default() -> Self {
        Camera { position: [7.0, -7.0, 5.0], target: [0.0, 0.0, 0.8],
                 up: [0.0, 0.0, 1.0], fov_deg: 50.0,
                 focus_distance: 0.0, aperture: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightKind { Point, Sun, Spot }

/// Lampu tahap 3. Sun: `direction` = arah cahaya berjalan
/// (dari matahari menuju scene). Spot: `position` + `direction`
/// + `angle_deg` (setengah sudut kerucut). Point: `position` saja.
#[derive(Clone, Debug)]
pub struct Light {
    pub kind: LightKind,
    pub position: V3,
    pub direction: V3,
    pub color: [f64; 3],
    pub energy: f64,
    pub angle_deg: f64,
}

impl Light {
    pub fn point(position: V3) -> Self {
        Light { kind: LightKind::Point, position,
                direction: [0.0, 0.0, -1.0], color: [1.0; 3],
                energy: 30.0, angle_deg: 45.0 }
    }
    pub fn sun(direction: V3) -> Self {
        Light { kind: LightKind::Sun, position: [0.0; 3],
                direction: norm(direction), color: [1.0; 3],
                energy: 3.0, angle_deg: 45.0 }
    }
    pub fn spot(position: V3, direction: V3, angle_deg: f64) -> Self {
        Light { kind: LightKind::Spot, position,
                direction: norm(direction), color: [1.0; 3],
                energy: 60.0, angle_deg }
    }
}

#[derive(Clone, Debug)]
pub struct Scene {
    pub objects: Vec<Object>,
    pub camera: Camera,
    pub lights: Vec<Light>,
    /// Warna latar render RGB linear.
    pub background: [f64; 3],
    /// Data animasi tahap 4 (keyframe, kamera bergerak, rigging,
    /// shape keys, parenting). Dievaluasi via `anim::evaluate`.
    pub anim: crate::anim::Animation,
    /// Medium volumetrik homogen (kabut/asap) perbaikan2:
    /// densitas 0 = mati; kotak [volume_min, volume_max].
    pub volume_density: f64,
    pub volume_color: [f64; 3],
    pub volume_min: V3,
    pub volume_max: V3,
    /// Kabut jarak (fog): warna dicampur berdasarkan jarak
    /// kamera, mulai `fog_start` penuh di `fog_end` (satuan
    /// dunia). `fog_end <= 0` = mati. Berlaku raster + path tracer.
    pub fog_color: [f64; 3],
    pub fog_start: f64,
    pub fog_end: f64,
    /// Subtitle berwaktu (detik mulai, detik selesai, teks)
    /// untuk renderanim; waktu frame = frame / fps.
    pub subtitles: Vec<(f64, f64, String)>,
    /// Bytes font TTF subtitle (None = font piksel bawaan).
    pub subtitle_font: Option<Vec<u8>>,
    /// Ukuran font subtitle piksel (0 = otomatis tinggi/18).
    pub subtitle_size: f64,
}

impl Default for Scene {
    fn default() -> Self {
        Scene { objects: Vec::new(), camera: Camera::default(),
                lights: Vec::new(), background: [0.05, 0.06, 0.08],
                anim: crate::anim::Animation::default(),
                volume_density: 0.0, volume_color: [0.8, 0.85, 0.9],
                volume_min: [-3.0, -3.0, 0.0],
                volume_max: [3.0, 3.0, 3.0],
                fog_color: [0.75, 0.55, 0.4], fog_start: 8.0,
                fog_end: 0.0, subtitles: Vec::new(),
                subtitle_font: None, subtitle_size: 0.0 }
    }
}

impl Scene {
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Object> {
        self.objects.iter_mut().find(|o| o.name == name)
    }
    pub fn get(&self, name: &str) -> Option<&Object> {
        self.objects.iter().find(|o| o.name == name)
    }
    pub fn remove(&mut self, name: &str) -> Option<Object> {
        let i = self.objects.iter().position(|o| o.name == name)?;
        Some(self.objects.remove(i))
    }
    /// Semua objek digabung satu mesh (grup = nama objek/grup asal).
    pub fn combined(&self) -> Mesh {
        let mut m = Mesh::default();
        for o in &self.objects { m.merge(&o.mesh); }
        m
    }
}
