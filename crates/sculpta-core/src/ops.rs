//! Operasi modeling tahap 2: extrude/inset/bevel, loop cut/knife,
//! subdivide manual, modifier (mirror/array/subdivision/solidify/
//! screw/displace), kurva Bezier, teks 3D, UV unwrap dasar,
//! pengukuran, dan snap. Semua ditulis dari nol (clean-room),
//! bekerja pada [`Mesh`] segitiga, dan menjaga winding keluar
//! supaya audit manifold tetap bermakna.
use crate::mesh::*;
use std::collections::HashMap;
use std::f64::consts::PI;

/// Sumbu utama untuk operasi berbasis arah.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Axis { X, Y, Z }

impl Axis {
    pub fn parse(s: &str) -> Option<Axis> {
        match s.to_lowercase().as_str() {
            "x" => Some(Axis::X),
            "y" => Some(Axis::Y),
            "z" => Some(Axis::Z),
            _ => None,
        }
    }
    pub fn vec(self) -> V3 {
        match self { Axis::X => [1.0,0.0,0.0], Axis::Y => [0.0,1.0,0.0], Axis::Z => [0.0,0.0,1.0] }
    }
    pub fn index(self) -> usize {
        match self { Axis::X => 0, Axis::Y => 1, Axis::Z => 2 }
    }
}

fn selected_faces(mesh: &Mesh, axis: Axis) -> Vec<usize> {
    let a = axis.vec();
    let cand: Vec<usize> = mesh.faces.iter().enumerate()
        .filter(|(_, f)| dot(mesh.face_normal(**f), a) > 0.9)
        .map(|(i, _)| i)
        .collect();
    // Ring hasil inset/bevel ikut menghadap sumbu yang sama;
    // region yang dimaksud adalah face aslinya, bukan ring-nya.
    let core: Vec<usize> = cand.iter().copied().filter(|&fi| {
        let g = &mesh.groups[mesh.face_group[fi] as usize];
        g != "inset" && g != "bevel"
    }).collect();
    if core.is_empty() { cand } else { core }
}

/// Edge batas region: edge berarah milik face terpilih yang
/// kebalikannya bukan milik face terpilih lain.
fn region_boundary(mesh: &Mesh, sel: &[usize]) -> Vec<(u32, u32)> {
    let in_sel: std::collections::HashSet<usize> = sel.iter().copied().collect();
    let mut directed: std::collections::HashSet<(u32, u32)> = Default::default();
    for &fi in sel {
        let f = mesh.faces[fi];
        for i in 0..3 { directed.insert((f[i], f[(i + 1) % 3])); }
    }
    let _ = in_sel;
    let mut out = Vec::new();
    for &fi in sel {
        let f = mesh.faces[fi];
        for i in 0..3 {
            let e = (f[i], f[(i + 1) % 3]);
            if !directed.contains(&(e.1, e.0)) { out.push(e); }
        }
    }
    out
}

/// Extrude region face yang menghadap `axis` sejauh `dist`
/// (negatif = ke dalam). Bila seluruh mesh terpilih dan terbuka
/// (mis. plane), sisi bawah ditutup sehingga hasilnya solid.
pub fn extrude(mesh: &mut Mesh, dist: f64, axis: Axis) -> Result<(), String> {
    let sel = selected_faces(mesh, axis);
    if sel.is_empty() {
        return Err("extrude: tidak ada face menghadap sumbu itu".into());
    }
    extrude_region(mesh, &sel, scale(axis.vec(), dist))
}

/// Inti extrude region: face terpilih digeser `dir`, dinding
/// dibuat di edge batas region. Bila seluruh mesh terbuka
/// terpilih, sisi bawah ditutup sehingga hasilnya solid.
fn extrude_region(mesh: &mut Mesh, sel: &[usize], dir: V3) -> Result<(), String> {
    let boundary = region_boundary(mesh, sel);
    let whole_open = sel.len() == mesh.faces.len()
        && audit(mesh).open_edges > 0;
    let orig_faces: Vec<[u32; 3]> = mesh.faces.clone();
    // Warna cat dipertahankan bila selaras: vertex/face baru
    // mewarisi warna sumbernya (dinding dari face terpilih pertama).
    let wall_color = if mesh.face_colors.len() == mesh.faces.len() {
        Some(mesh.face_colors[sel[0]])
    } else { None };
    let vert_colors_ok = mesh.vertex_colors.len() == mesh.vertices.len()
        && !mesh.vertices.is_empty();

    // Vertex baru untuk semua vertex region.
    let mut map: HashMap<u32, u32> = HashMap::new();
    let mut created: Vec<u32> = Vec::new();
    for &fi in sel {
        for v in mesh.faces[fi] {
            if !map.contains_key(&v) {
                let p = add(mesh.vertices[v as usize], dir);
                let id = mesh.push_vert(p);
                map.insert(v, id);
                created.push(v);
            }
        }
    }
    if vert_colors_ok {
        for &v in &created {
            let c = mesh.vertex_colors[v as usize];
            mesh.vertex_colors.push(c);
        }
    }
    for &fi in sel {
        let f = mesh.faces[fi];
        mesh.faces[fi] = [map[&f[0]], map[&f[1]], map[&f[2]]];
    }
    let faces_before = mesh.faces.len();
    let g = mesh.group_id("extrude");
    for (a, b) in boundary {
        // Dinding samping: a -> b -> b' -> a' (winding keluar).
        mesh.push_quad(a, b, map[&b], map[&a], g);
    }
    if whole_open {
        let g2 = mesh.group_id("extrude-bawah");
        for f in &orig_faces {
            mesh.push_face(f[0], f[2], f[1], g2);
        }
    }
    if let Some(c) = wall_color {
        let added = mesh.faces.len() - faces_before;
        mesh.face_colors.extend(std::iter::repeat_n(c, added));
    }
    mesh.uvs.clear();
    mesh.compact();
    Ok(())
}

/// Inset region face yang menghadap `axis`: region menyusut
/// `amount` ke arah centroid region, ring penghubung dibuat.
pub fn inset(mesh: &mut Mesh, amount: f64, axis: Axis) -> Result<(), String> {
    let sel = selected_faces(mesh, axis);
    if sel.is_empty() {
        return Err("inset: tidak ada face menghadap sumbu itu".into());
    }
    inset_region(mesh, &sel, amount)
}

/// Inti inset region: semua vertex region menyusut `amount`
/// (jarak dari tepi batas, diukur lewat apotema rata-rata)
/// ke arah centroid vertex batas; ring penghubung dibuat di
/// edge batas. Ini penyusutan ke centroid, bukan offset edge
/// sejati, jadi paling tepat untuk region planar/konveks.
fn inset_region(mesh: &mut Mesh, sel: &[usize], amount: f64) -> Result<(), String> {
    let boundary = region_boundary(mesh, sel);
    if boundary.is_empty() {
        return Err("inset: region tidak punya edge batas (seluruh mesh tertutup?)".into());
    }
    // Centroid region dari vertex batas.
    let mut verts: Vec<u32> = boundary.iter().flat_map(|e| [e.0, e.1]).collect();
    verts.sort_unstable();
    verts.dedup();
    if verts.len() < 3 { return Err("inset: region terlalu kecil".into()); }
    let mut c = [0.0; 3];
    for &v in &verts { c = add(c, mesh.vertices[v as usize]); }
    c = scale(c, 1.0 / verts.len() as f64);
    // Jarak rata-rata centroid ke edge batas (apotema) -> faktor
    // susut, supaya `amount` = jarak inset sebenarnya dari tepi.
    let avg_r: f64 = boundary.iter().map(|&(a, b)| {
        let (pa, pb) = (mesh.vertices[a as usize], mesh.vertices[b as usize]);
        let ab = sub(pb, pa);
        let t = if len(ab) > 0.0 {
            (dot(sub(c, pa), ab) / dot(ab, ab)).clamp(0.0, 1.0)
        } else { 0.0 };
        len(sub(c, add(pa, scale(ab, t))))
    }).sum::<f64>() / boundary.len() as f64;
    if amount >= avg_r {
        return Err(format!("inset: amount {} terlalu besar (radius region {:.3})", amount, avg_r));
    }
    let k = 1.0 - amount / avg_r;
    let ring_color = if mesh.face_colors.len() == mesh.faces.len() {
        Some(mesh.face_colors[sel[0]])
    } else { None };
    let vert_colors_ok = mesh.vertex_colors.len() == mesh.vertices.len()
        && !mesh.vertices.is_empty();
    let mut map: HashMap<u32, u32> = HashMap::new();
    let mut created: Vec<u32> = Vec::new();
    for &fi in sel {
        for v in mesh.faces[fi] {
            if !map.contains_key(&v) {
                let p = add(c, scale(sub(mesh.vertices[v as usize], c), k));
                let id = mesh.push_vert(p);
                map.insert(v, id);
                created.push(v);
            }
        }
    }
    if vert_colors_ok {
        for &v in &created {
            let col = mesh.vertex_colors[v as usize];
            mesh.vertex_colors.push(col);
        }
    }
    for &fi in sel {
        let f = mesh.faces[fi];
        mesh.faces[fi] = [map[&f[0]], map[&f[1]], map[&f[2]]];
    }
    let faces_before = mesh.faces.len();
    let g = mesh.group_id("inset");
    for (a, b) in boundary {
        mesh.push_quad(a, b, map[&b], map[&a], g);
    }
    if let Some(col) = ring_color {
        let added = mesh.faces.len() - faces_before;
        mesh.face_colors.extend(std::iter::repeat_n(col, added));
    }
    mesh.uvs.clear();
    mesh.compact();
    Ok(())
}

/// Indeks semua face yang grupnya bernama `group` (kosong bila
/// grup tidak ada). Pasangan alami [`extrude_faces`]/
/// [`inset_faces`] untuk seleksi berdasarkan grup bernama.
pub fn faces_of_group(mesh: &Mesh, group: &str) -> Vec<usize> {
    mesh.face_group.iter().enumerate()
        .filter(|(_, &g)| mesh.groups.get(g as usize).map(|s| s.as_str()) == Some(group))
        .map(|(i, _)| i)
        .collect()
}

/// Validasi seleksi face bebas: tidak boleh kosong, semua indeks
/// harus ada; duplikat dibuang, hasil terurut.
fn validate_faces(mesh: &Mesh, faces: &[usize], op: &str) -> Result<Vec<usize>, String> {
    if faces.is_empty() {
        return Err(format!("{}: seleksi face kosong", op));
    }
    for &fi in faces {
        if fi >= mesh.faces.len() {
            return Err(format!("{}: indeks face {} di luar jangkauan (mesh punya {} face)",
                               op, fi, mesh.faces.len()));
        }
    }
    let mut sel: Vec<usize> = faces.to_vec();
    sel.sort_unstable();
    sel.dedup();
    Ok(sel)
}

/// Extrude face bebas terpilih (indeks face, mis. dari
/// [`faces_of_group`]) sejauh `dist` sepanjang normal rata-rata
/// region (berbobot luas; negatif = ke dalam). Dinding dibuat di
/// edge batas region, jadi region sebagian dari mesh tertutup
/// tetap tertutup manifold. Bila seluruh mesh terbuka terpilih,
/// sisi bawah ditutup (solid). Bila seluruh mesh tertutup
/// terpilih, hasilnya mesh yang sama tergeser `dist`.
/// Error bila seleksi kosong/indeks tidak valid/`dist` nol/
/// normal rata-rata nol (face terpilih saling berlawanan).
pub fn extrude_faces(mesh: &mut Mesh, faces: &[usize], dist: f64) -> Result<(), String> {
    let sel = validate_faces(mesh, faces, "extrude_faces")?;
    if dist == 0.0 || !dist.is_finite() {
        return Err("extrude_faces: dist harus bukan nol".into());
    }
    let mut n = [0.0; 3];
    for &fi in &sel {
        let f = mesh.faces[fi];
        let (a, b, c) = (mesh.vertices[f[0] as usize],
                         mesh.vertices[f[1] as usize],
                         mesh.vertices[f[2] as usize]);
        n = add(n, cross(sub(b, a), sub(c, a)));
    }
    if len(n) < 1e-12 {
        return Err("extrude_faces: normal rata-rata region nol (face saling berlawanan?)".into());
    }
    extrude_region(mesh, &sel, scale(norm(n), dist))
}

/// Inset face bebas terpilih (indeks face, mis. dari
/// [`faces_of_group`]): region menyusut `amount` ke arah centroid
/// batasnya dan ring penghubung dibuat di edge batas, sehingga
/// mesh tertutup tetap tertutup. Sama seperti [`inset`] ini
/// penyusutan ke centroid, bukan offset edge sejati — paling
/// tepat untuk region planar/konveks; region non-planar akan
/// ikut tertarik ke centroid. Error bila seleksi kosong/indeks
/// tidak valid/`amount` tidak positif atau melebihi radius region.
pub fn inset_faces(mesh: &mut Mesh, faces: &[usize], amount: f64) -> Result<(), String> {
    let sel = validate_faces(mesh, faces, "inset_faces")?;
    if amount <= 0.0 || !amount.is_finite() {
        return Err("inset_faces: amount harus positif".into());
    }
    inset_region(mesh, &sel, amount)
}

/// Bevel (chamfer) semua edge tajam: tiap face di-inset `width`,
/// celah antar-face dijembatani, celah di vertex ditutup fan.
/// `segments` > 1 mengulang chamfer lebih kecil (makin membulat).
/// Bekerja paling baik pada mesh tertutup konveks/nyaris konveks.
pub fn bevel(mesh: &mut Mesh, width: f64, segments: usize) -> Result<(), String> {
    if width <= 0.0 { return Err("bevel: width harus positif".into()); }
    let segments = segments.max(1);
    for s in 0..segments {
        let w = width / (segments - s) as f64;
        bevel_once(mesh, w)?;
    }
    Ok(())
}

fn bevel_once(mesh: &mut Mesh, width: f64) -> Result<(), String> {
    let old = mesh.clone();
    // Titik sudut hasil inset per face.
    let mut corner: Vec<[u32; 3]> = Vec::with_capacity(old.faces.len());
    let mut out = Mesh { groups: old.groups.clone(), ..Default::default() };
    for (fi, f) in old.faces.iter().enumerate() {
        let (a, b, c) = (old.vertices[f[0] as usize],
                         old.vertices[f[1] as usize],
                         old.vertices[f[2] as usize]);
        let centroid = scale(add(add(a, b), c), 1.0 / 3.0);
        let area2 = len(cross(sub(b, a), sub(c, a)));
        let perim = len(sub(b, a)) + len(sub(c, b)) + len(sub(a, c));
        let inradius = if perim > 0.0 { area2 / perim } else { 0.0 };
        if inradius <= 0.0 { return Err("bevel: ada face degenerat".into()); }
        let k = (1.0 - width / inradius).max(0.05);
        let mut ids = [0u32; 3];
        for (i, p) in [a, b, c].iter().enumerate() {
            ids[i] = out.push_vert(add(centroid, scale(sub(*p, centroid), k)));
        }
        corner.push(ids);
        out.push_face(ids[0], ids[1], ids[2], old.face_group[fi]);
    }
    // Jembatan antar face yang berbagi edge.
    let mut edge_faces: HashMap<(u32, u32), Vec<(usize, usize, usize)>> = HashMap::new();
    for (fi, f) in old.faces.iter().enumerate() {
        for i in 0..3 {
            let (a, b) = (f[i], f[(i + 1) % 3]);
            let key = if a < b { (a, b) } else { (b, a) };
            edge_faces.entry(key).or_default().push((fi, i, (i + 1) % 3));
        }
    }
    let g_bridge = out.group_id("bevel");
    for (_, sides) in &edge_faces {
        if sides.len() != 2 { continue; }
        let (f1, i1, j1) = sides[0];
        let (f2, i2, j2) = sides[1];
        // f1 berjalan a->b, f2 berjalan b->a; jembatan menempuh
        // b'->a' supaya berpasangan dengan edge inset kedua face.
        out.push_quad(corner[f1][j1], corner[f1][i1],
                      corner[f2][j2], corner[f2][i2], g_bridge);
    }
    // Tutup celah di tiap vertex lama dengan fan titik sudut.
    // Urutan face mengelilingi vertex ditelusuri topologis lewat
    // edge bersama (andal walau ada face koplanar), bukan sudut.
    let mut directed_face: HashMap<(u32, u32), usize> = HashMap::new();
    for (fi, f) in old.faces.iter().enumerate() {
        for i in 0..3 {
            directed_face.insert((f[i], f[(i + 1) % 3]), fi);
        }
    }
    let mut incident_faces: Vec<Vec<usize>> = vec![Vec::new(); old.vertices.len()];
    for (fi, f) in old.faces.iter().enumerate() {
        for &v in f { incident_faces[v as usize].push(fi); }
    }
    for (vi, faces) in incident_faces.iter().enumerate() {
        if faces.len() < 3 { continue; }
        let v = vi as u32;
        // Telusuri ring face di sekitar v.
        let mut ring: Vec<usize> = Vec::new();
        let mut cur = faces[0];
        loop {
            ring.push(cur);
            let f = old.faces[cur];
            let i = f.iter().position(|&x| x == v).unwrap();
            let next_vert = f[(i + 1) % 3];
            match directed_face.get(&(next_vert, v)) {
                Some(&next_face) if next_face != faces[0]
                    && !ring.contains(&next_face) => cur = next_face,
                _ => break,
            }
            if ring.len() > faces.len() { break; }
        }
        if ring.len() != faces.len() {
            // Mesh terbuka/non-manifold di vertex ini: lewati fan,
            // audit akan melaporkan lubangnya dengan jujur.
            continue;
        }
        let pts: Vec<u32> = ring.iter().map(|&fi| {
            let i = old.faces[fi].iter().position(|&x| x == v).unwrap();
            corner[fi][i]
        }).collect();
        for i in 1..pts.len() - 1 {
            out.push_face(pts[0], pts[i + 1], pts[i], g_bridge);
        }
    }
    if out.volume() < 0.0 { out.flip(); }
    *mesh = out;
    mesh.compact();
    Ok(())
}


/// Poligon hasil rekonstruksi dari mesh segitiga (quad/tri).
struct Poly {
    verts: Vec<u32>,
    group: u32,
}

/// Rekonstruksi quad dari pasangan segitiga koplanar berbagi edge
/// (normal nyaris sama, dot > 0.999, grup sama, quad konveks).
/// Pasangan terbaik (dot terbesar) diambil duluan secara greedy;
/// segitiga yang tidak berpasangan tetap jadi poligon 3 sisi.
/// Ini mengembalikan quad asal primitif box/cylinder/dll yang
/// tersimpan sebagai dua segitiga, supaya operasi berbasis
/// poligon (Catmull-Clark, bevel busur) melihat topologi aslinya
/// dan tidak memperlakukan diagonal koplanar sebagai edge nyata.
fn reconstruct_polygons(mesh: &Mesh) -> Vec<Poly> {
    // Edge tak berarah -> (face, posisi sudut awal edge berarah).
    let mut edge_faces: HashMap<(u32, u32), Vec<(usize, usize)>> = HashMap::new();
    for (fi, f) in mesh.faces.iter().enumerate() {
        for i in 0..3 {
            let (a, b) = (f[i], f[(i + 1) % 3]);
            let key = if a < b { (a, b) } else { (b, a) };
            edge_faces.entry(key).or_default().push((fi, i));
        }
    }
    struct Cand { dot: f64, diag: f64, f1: usize, f2: usize, quad: [u32; 4] }
    let mut cands: Vec<Cand> = Vec::new();
    for sides in edge_faces.values() {
        if sides.len() != 2 { continue; }
        let (f1, i1) = sides[0];
        let (f2, i2) = sides[1];
        if f1 == f2 { continue; }
        if mesh.face_group[f1] != mesh.face_group[f2] { continue; }
        let (t1, t2) = (mesh.faces[f1], mesh.faces[f2]);
        // f1 berjalan a->b, f2 harus berjalan b->a (winding konsisten).
        let (a, b, c) = (t1[i1], t1[(i1 + 1) % 3], t1[(i1 + 2) % 3]);
        if t2[i2] != b || t2[(i2 + 1) % 3] != a { continue; }
        let d = t2[(i2 + 2) % 3];
        if c == d || c == a || c == b || d == a || d == b { continue; }
        let n1 = mesh.face_normal(t1);
        let n2 = mesh.face_normal(t2);
        let dot_n = dot(n1, n2);
        if dot_n <= 0.999 { continue; }
        // Siklus batas quad: a -> d -> b -> c.
        let quad = [a, d, b, c];
        let n = norm(add(n1, n2));
        let mut convex = true;
        for i in 0..4 {
            let p = mesh.vertices[quad[i] as usize];
            let q = mesh.vertices[quad[(i + 1) % 4] as usize];
            let r = mesh.vertices[quad[(i + 2) % 4] as usize];
            if dot(cross(sub(q, p), sub(r, q)), n) <= 1e-12 {
                convex = false;
                break;
            }
        }
        if !convex { continue; }
        let diag = len(sub(mesh.vertices[a as usize], mesh.vertices[b as usize]));
        cands.push(Cand { dot: dot_n, diag, f1, f2, quad });
    }
    // Tie-breaker indeks face supaya hasil deterministik
    // (urutan iterasi HashMap tidak dijamin).
    cands.sort_by(|x, y| y.dot.partial_cmp(&x.dot).unwrap_or(std::cmp::Ordering::Equal)
        .then(x.diag.partial_cmp(&y.diag).unwrap_or(std::cmp::Ordering::Equal))
        .then(x.f1.cmp(&y.f1))
        .then(x.f2.cmp(&y.f2)));
    let mut partner: Vec<Option<[u32; 4]>> = vec![None; mesh.faces.len()];
    let mut used = vec![false; mesh.faces.len()];
    for cand in cands {
        if used[cand.f1] || used[cand.f2] { continue; }
        used[cand.f1] = true;
        used[cand.f2] = true;
        partner[cand.f1] = Some(cand.quad);
        partner[cand.f2] = Some(cand.quad);
    }
    let mut polys = Vec::new();
    let mut emitted = vec![false; mesh.faces.len()];
    for fi in 0..mesh.faces.len() {
        if emitted[fi] { continue; }
        emitted[fi] = true;
        match partner[fi] {
            Some(quad) => {
                // Tandai pasangan quad ini supaya tidak terbit dua kali.
                for fj in 0..mesh.faces.len() {
                    if partner[fj] == Some(quad) { emitted[fj] = true; }
                }
                polys.push(Poly { verts: quad.to_vec(), group: mesh.face_group[fi] });
            }
            None => polys.push(Poly {
                verts: mesh.faces[fi].to_vec(),
                group: mesh.face_group[fi],
            }),
        }
    }
    polys
}

/// Normal poligon (Newell), ternormalisasi; nol bila degenerat.
fn poly_normal(verts: &[V3], poly: &[u32]) -> V3 {
    let mut n = [0.0; 3];
    for i in 0..poly.len() {
        let p = verts[poly[i] as usize];
        let q = verts[poly[(i + 1) % poly.len()] as usize];
        n = add(n, cross(p, q));
    }
    norm(n)
}

/// Selesaikan sistem 3x3 baris `rows` dengan ruas kanan `rhs`
/// (Cramer). `None` bila hampir singular.
fn solve3(rows: [V3; 3], rhs: V3) -> Option<V3> {
    // Cramer lewat kolom matriks.
    let col = |j: usize| [rows[0][j], rows[1][j], rows[2][j]];
    let (c0, c1, c2) = (col(0), col(1), col(2));
    let det = dot(c0, cross(c1, c2));
    if det.abs() < 1e-12 { return None; }
    Some([
        dot(rhs, cross(c1, c2)) / det,
        dot(c0, cross(rhs, c2)) / det,
        dot(c0, cross(c1, rhs)) / det,
    ])
}

/// Bevel busur sejati: tiap edge tajam diganti strip yang
/// profilnya busur lingkaran, bukan chamfer lurus berulang
/// seperti [`bevel`]. Quad direkonstruksi dulu dari segitiga
/// koplanar, tiap face poligon di-inset sejati sebesar `width`
/// (offset garis edge ke dalam bidang face), lalu celah antar
/// face dijembatani `segments` baris titik yang terletak pada
/// busur lingkaran singgung kedua face: pusat busur berjarak
/// radius r dari kedua bidang face, titik baris =
/// pusat + r * slerp(normal1, normal2, t), dengan
/// r = width / tan(alpha/2), alpha = sudut antar normal
/// (kubus: r = width). `segments` = 1 adalah chamfer lurus;
/// >= 2 titik tengahnya benar-benar di busur, dan volume naik
/// mendekati batas fillet lingkaran saat segments bertambah.
/// Celah di vertex ditutup fan dari titik yang diletakkan pada
/// bola pendekatan di sudut itu (eksak untuk sudut kubus).
///
/// Batas jujur: mesh harus tertutup manifold (error bila tidak);
/// `width` adalah jarak offset dari edge di sepanjang face dan
/// harus muat di face terkecil (error bila inset face runtuh,
/// tidak di-clamp diam-diam); pada vertex umum pusat busur di
/// ujung strip dirata-rata dari dua face, jadi busur eksak di
/// edge prismatik/reguler dan pendekatan sangat dekat di vertex
/// tak beraturan; edge cekung memakai radius bertanda (fillet
/// menambah material) tetapi width besar relatif fitur lokal
/// tetap bisa membuat permukaan berpotongan sendiri — topologi
/// tetap manifold, geometri tidak dijamin bebas tabrakan.
pub fn bevel_arc(mesh: &mut Mesh, width: f64, segments: usize) -> Result<(), String> {
    if width <= 0.0 || !width.is_finite() {
        return Err("bevel_arc: width harus positif".into());
    }
    if segments == 0 {
        return Err("bevel_arc: segments harus >= 1".into());
    }
    if mesh.faces.is_empty() {
        return Err("bevel_arc: mesh kosong".into());
    }
    let a = audit(mesh);
    if !a.is_closed_manifold() {
        return Err(format!(
            "bevel_arc: mesh harus tertutup manifold (edge terbuka={}, edge rusak={})",
            a.open_edges, a.bad_edges));
    }
    // Normal harus menghadap keluar supaya tanda busur benar.
    let mut owned = mesh.clone();
    if owned.volume() < 0.0 { owned.flip(); }
    let polys = reconstruct_polygons(&owned);
    let normals: Vec<V3> = polys.iter()
        .map(|p| poly_normal(&owned.vertices, &p.verts)).collect();
    if normals.iter().any(|n| len(*n) == 0.0) {
        return Err("bevel_arc: ada face degenerat".into());
    }

    let mut out = Mesh { groups: owned.groups.clone(), ..Default::default() };
    // Titik inset per sudut poligon.
    let mut inset_id: Vec<Vec<u32>> = Vec::with_capacity(polys.len());
    let mut inset_pos: Vec<Vec<V3>> = Vec::with_capacity(polys.len());
    for (pi, poly) in polys.iter().enumerate() {
        let n = normals[pi];
        let m = poly.verts.len();
        // Arah masuk bidang face untuk tiap edge (tegak lurus edge).
        let inward: Vec<V3> = (0..m).map(|i| {
            let p = owned.vertices[poly.verts[i] as usize];
            let q = owned.vertices[poly.verts[(i + 1) % m] as usize];
            norm(cross(n, sub(q, p)))
        }).collect();
        if inward.iter().any(|u| len(*u) == 0.0) {
            return Err("bevel_arc: ada edge face degenerat".into());
        }
        let mut ids = Vec::with_capacity(m);
        let mut poss = Vec::with_capacity(m);
        for i in 0..m {
            let prev = (i + m - 1) % m;
            let p = owned.vertices[poly.verts[i] as usize];
            let p_prev = owned.vertices[poly.verts[prev] as usize];
            // Perpotongan garis offset edge sebelumnya & edge ini,
            // tetap di bidang face.
            let q = solve3(
                [inward[prev], inward[i], n],
                [dot(p_prev, inward[prev]) + width,
                 dot(p, inward[i]) + width,
                 dot(p, n)],
            ).unwrap_or_else(|| {
                // Sudut hampir lurus/spike: geser sepanjang rata-rata arah masuk.
                let u = add(inward[prev], inward[i]);
                if len(u) > 1e-9 { add(p, scale(norm(u), width)) }
                else { add(p, scale(inward[i], width)) }
            });
            poss.push(q);
            ids.push(out.push_vert(q));
        }
        // Inset tidak boleh runtuh/berbalik: tiap edge inset harus
        // searah edge asalnya dan luas bertanda tetap positif.
        for i in 0..m {
            let e_orig = sub(owned.vertices[poly.verts[(i + 1) % m] as usize],
                             owned.vertices[poly.verts[i] as usize]);
            let e_in = sub(poss[(i + 1) % m], poss[i]);
            if dot(e_in, e_orig) <= 1e-12 {
                return Err(format!(
                    "bevel_arc: width {} terlalu besar untuk face terkecil mesh ini", width));
            }
        }
        let mut area_vec = [0.0; 3];
        for i in 0..m {
            area_vec = add(area_vec, cross(poss[i], poss[(i + 1) % m]));
        }
        if dot(area_vec, n) <= 1e-12 {
            return Err(format!(
                "bevel_arc: width {} terlalu besar untuk face terkecil mesh ini", width));
        }
        for i in 1..m - 1 {
            out.push_face(ids[0], ids[i], ids[i + 1], poly.group);
        }
        inset_id.push(ids);
        inset_pos.push(poss);
    }

    // Edge poligon: kunci tak berarah -> dua sisi (poligon, sudut).
    let mut edge_sides: HashMap<(u32, u32), Vec<(usize, usize)>> = HashMap::new();
    for (pi, poly) in polys.iter().enumerate() {
        for i in 0..poly.verts.len() {
            let (x, y) = (poly.verts[i], poly.verts[(i + 1) % poly.verts.len()]);
            let key = if x < y { (x, y) } else { (y, x) };
            edge_sides.entry(key).or_default().push((pi, i));
        }
    }
    let g_bevel = out.group_id("bevel");
    // Strip busur per edge; baris t=0..=segments, kolom [ujung a, ujung b]
    // dengan a->b arah edge pada poligon sisi pertama.
    struct Strip { a_vert: u32, f1: usize, rows: Vec<[u32; 2]> }
    let mut strips: HashMap<(u32, u32), Strip> = HashMap::new();
    let mut edge_keys: Vec<(u32, u32)> = edge_sides.keys().copied().collect();
    edge_keys.sort_unstable();
    for key in edge_keys {
        let sides = &edge_sides[&key];
        if sides.len() != 2 {
            return Err("bevel_arc: edge non-manifold setelah rekonstruksi quad".into());
        }
        let (f1, i1) = sides[0];
        let (f2, i2) = sides[1];
        let p1 = &polys[f1];
        let p2 = &polys[f2];
        let (va, vb) = (p1.verts[i1], p1.verts[(i1 + 1) % p1.verts.len()]);
        if p2.verts[i2] != vb || p2.verts[(i2 + 1) % p2.verts.len()] != va {
            return Err("bevel_arc: winding face tidak konsisten di satu edge".into());
        }
        let a0 = inset_id[f1][i1];
        let b0 = inset_id[f1][(i1 + 1) % p1.verts.len()];
        let a1 = inset_id[f2][(i2 + 1) % p2.verts.len()];
        let b1 = inset_id[f2][i2];
        let (pa0, pb0) = (out.vertices[a0 as usize], out.vertices[b0 as usize]);
        let (pa1, pb1) = (out.vertices[a1 as usize], out.vertices[b1 as usize]);
        let (n1, n2) = (normals[f1], normals[f2]);
        let e_hat = norm(sub(owned.vertices[vb as usize], owned.vertices[va as usize]));
        // Alpha bertanda: positif untuk edge konveks, negatif cekung.
        let alpha = dot(cross(n1, n2), e_hat).atan2(dot(n1, n2));
        let mut rows: Vec<[u32; 2]> = Vec::with_capacity(segments + 1);
        rows.push([a0, b0]);
        for t in 1..segments {
            let s = t as f64 / segments as f64;
            let arc_point = |p_start: V3, p_end: V3| -> V3 {
                if alpha.abs() < 0.02 {
                    // Nyaris koplanar: busur degenerat jadi garis lurus.
                    return lerp(p_start, p_end, s);
                }
                let r = width / (alpha / 2.0).tan();
                // Pusat busur: berjarak r dari kedua bidang face;
                // dirata-rata dari kedua ujung singgung.
                let center = scale(add(sub(p_start, scale(n1, r)),
                                       sub(p_end, scale(n2, r))), 0.5);
                let omega = alpha.abs();
                let dir = scale(add(scale(n1, ((1.0 - s) * omega).sin()),
                                    scale(n2, (s * omega).sin())),
                                1.0 / omega.sin());
                add(center, scale(dir, r))
            };
            let pa = arc_point(pa0, pa1);
            let pb = arc_point(pb0, pb1);
            rows.push([out.push_vert(pa), out.push_vert(pb)]);
        }
        rows.push([a1, b1]);
        for t in 0..segments {
            // Winding: baris awal dilalui b->a (melawan face pertama).
            out.push_quad(rows[t][1], rows[t][0], rows[t + 1][0], rows[t + 1][1], g_bevel);
        }
        strips.insert(key, Strip { a_vert: va, f1, rows });
    }

    // Tutup celah di tiap vertex lama: siklus titik inset + titik
    // busur ujung strip mengelilingi vertex, fan dari titik bola.
    let mut directed_poly: HashMap<(u32, u32), usize> = HashMap::new();
    for (pi, poly) in polys.iter().enumerate() {
        for i in 0..poly.verts.len() {
            directed_poly.insert(
                (poly.verts[i], poly.verts[(i + 1) % poly.verts.len()]), pi);
        }
    }
    let mut incident: Vec<Vec<usize>> = vec![Vec::new(); owned.vertices.len()];
    for (pi, poly) in polys.iter().enumerate() {
        for &v in &poly.verts { incident[v as usize].push(pi); }
    }
    for (vi, faces) in incident.iter().enumerate() {
        if faces.is_empty() { continue; }
        let v = vi as u32;
        // Telusuri ring poligon mengelilingi vertex secara topologis.
        let mut ring: Vec<usize> = Vec::new();
        let mut cur = faces[0];
        loop {
            ring.push(cur);
            let poly = &polys[cur];
            let i = poly.verts.iter().position(|&x| x == v).unwrap();
            let next_vert = poly.verts[(i + 1) % poly.verts.len()];
            match directed_poly.get(&(next_vert, v)) {
                Some(&next) if next != faces[0] && !ring.contains(&next) => cur = next,
                _ => break,
            }
            if ring.len() > faces.len() { break; }
        }
        if ring.len() != faces.len() {
            return Err("bevel_arc: ring face di satu vertex tidak tertutup".into());
        }
        // Siklus batas celah: titik inset tiap face, diselingi titik
        // busur strip edge bersama menuju face berikutnya.
        let mut cycle: Vec<u32> = Vec::new();
        for &pi in &ring {
            let poly = &polys[pi];
            let i = poly.verts.iter().position(|&x| x == v).unwrap();
            cycle.push(inset_id[pi][i]);
            let next_vert = poly.verts[(i + 1) % poly.verts.len()];
            let key = if v < next_vert { (v, next_vert) } else { (next_vert, v) };
            let strip = &strips[&key];
            let col = if strip.a_vert == v { 0 } else { 1 };
            if strip.f1 == pi {
                for t in 1..segments { cycle.push(strip.rows[t][col]); }
            } else {
                for t in (1..segments).rev() { cycle.push(strip.rows[t][col]); }
            }
        }
        if cycle.len() < 3 { continue; }
        // Pusat bola pendekatan sudut: rata-rata titik inset digeser
        // masuk sejauh width sepanjang normal face-nya.
        let mut center = [0.0; 3];
        for &pi in &ring {
            let i = polys[pi].verts.iter().position(|&x| x == v).unwrap();
            center = add(center, sub(inset_pos[pi][i], scale(normals[pi], width)));
        }
        center = scale(center, 1.0 / ring.len() as f64);
        let radius: f64 = cycle.iter()
            .map(|&id| len(sub(out.vertices[id as usize], center)))
            .sum::<f64>() / cycle.len() as f64;
        let to_vertex = sub(owned.vertices[vi], center);
        let apex = if len(to_vertex) > 1e-12 && radius > 1e-12 {
            add(center, scale(norm(to_vertex), radius))
        } else {
            scale(cycle.iter().fold([0.0; 3], |acc, &id| {
                add(acc, out.vertices[id as usize])
            }), 1.0 / cycle.len() as f64)
        };
        let apex_id = out.push_vert(apex);
        for i in 0..cycle.len() {
            let j = (i + 1) % cycle.len();
            out.push_face(apex_id, cycle[j], cycle[i], g_bevel);
        }
    }
    out.compact();
    *mesh = out;
    Ok(())
}

/// Subdivide manual (linear/midpoint): tiap segitiga jadi 4,
/// bentuk tidak berubah. `levels` kali.
pub fn subdivide_linear(mesh: &mut Mesh, levels: usize) {
    for _ in 0..levels.max(1) {
        let old = mesh.clone();
        let mut out = Mesh { groups: old.groups.clone(), ..Default::default() };
        out.vertices = old.vertices.clone();
        let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
        let mut midpoint = |out: &mut Mesh, a: u32, b: u32| -> u32 {
            let key = if a < b { (a, b) } else { (b, a) };
            if let Some(&id) = mid.get(&key) { return id; }
            let p = lerp(old.vertices[a as usize], old.vertices[b as usize], 0.5);
            let id = out.push_vert(p);
            mid.insert(key, id);
            id
        };
        for (fi, f) in old.faces.iter().enumerate() {
            let (a, b, c) = (f[0], f[1], f[2]);
            let ab = midpoint(&mut out, a, b);
            let bc = midpoint(&mut out, b, c);
            let ca = midpoint(&mut out, c, a);
            let g = old.face_group[fi];
            out.push_face(a, ab, ca, g);
            out.push_face(ab, b, bc, g);
            out.push_face(ca, bc, c, g);
            out.push_face(ab, bc, ca, g);
        }
        *mesh = out;
    }
    mesh.uvs.clear();
}

/// Subdivision surface halus untuk mesh segitiga (skema Loop,
/// padanan Catmull-Clark untuk quad). `levels` kali.
pub fn subdivision_smooth(mesh: &mut Mesh, levels: usize) {
    for _ in 0..levels.max(1) {
        *mesh = loop_once(mesh);
    }
    mesh.uvs.clear();
}

fn loop_once(old: &Mesh) -> Mesh {
    // Tetangga & face per edge.
    let mut edge_opp: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    let mut neighbors: Vec<Vec<u32>> = vec![Vec::new(); old.vertices.len()];
    for f in &old.faces {
        for i in 0..3 {
            let (a, b, c) = (f[i], f[(i + 1) % 3], f[(i + 2) % 3]);
            let key = if a < b { (a, b) } else { (b, a) };
            edge_opp.entry(key).or_default().push(c);
            if !neighbors[a as usize].contains(&b) { neighbors[a as usize].push(b); }
            if !neighbors[b as usize].contains(&a) { neighbors[b as usize].push(a); }
        }
    }
    let mut out = Mesh { groups: old.groups.clone(), ..Default::default() };
    // Vertex lama diperhalus.
    for (vi, v) in old.vertices.iter().enumerate() {
        let nbrs = &neighbors[vi];
        let n = nbrs.len();
        let boundary_nbrs: Vec<u32> = nbrs.iter().copied().filter(|&b| {
            let key = if (vi as u32) < b { (vi as u32, b) } else { (b, vi as u32) };
            edge_opp.get(&key).map(|o| o.len()) == Some(1)
        }).collect();
        let p = if boundary_nbrs.len() == 2 {
            let a = old.vertices[boundary_nbrs[0] as usize];
            let b = old.vertices[boundary_nbrs[1] as usize];
            scale(add(add(scale(*v, 6.0), a), b), 1.0 / 8.0)
        } else if n == 0 {
            *v
        } else {
            let beta = if n == 3 { 3.0 / 16.0 } else { 3.0 / (8.0 * n as f64) };
            let mut sum = scale(*v, 1.0 - n as f64 * beta);
            for &b in nbrs {
                sum = add(sum, scale(old.vertices[b as usize], beta));
            }
            sum
        };
        out.push_vert(p);
    }
    // Titik edge.
    let mut mid: HashMap<(u32, u32), u32> = HashMap::new();
    for (fi, f) in old.faces.iter().enumerate() {
        let _ = fi;
        for i in 0..3 {
            let (a, b) = (f[i], f[(i + 1) % 3]);
            let key = if a < b { (a, b) } else { (b, a) };
            if mid.contains_key(&key) { continue; }
            let (pa, pb) = (old.vertices[a as usize], old.vertices[b as usize]);
            let opp = edge_opp.get(&key).cloned().unwrap_or_default();
            let p = if opp.len() == 2 {
                let pc = old.vertices[opp[0] as usize];
                let pd = old.vertices[opp[1] as usize];
                scale(add(add(scale(add(pa, pb), 3.0), pc), pd), 1.0 / 8.0)
            } else {
                lerp(pa, pb, 0.5)
            };
            let id = out.push_vert(p);
            mid.insert(key, id);
        }
    }
    for (fi, f) in old.faces.iter().enumerate() {
        let (a, b, c) = (f[0], f[1], f[2]);
        let key = |x: u32, y: u32| if x < y { (x, y) } else { (y, x) };
        let (ab, bc, ca) = (mid[&key(a, b)], mid[&key(b, c)], mid[&key(c, a)]);
        let g = old.face_group[fi];
        out.push_face(a, ab, ca, g);
        out.push_face(ab, b, bc, g);
        out.push_face(ca, bc, c, g);
        out.push_face(ab, bc, ca, g);
    }
    out
}

/// Subdivision Catmull-Clark sejati, `levels` kali.
///
/// Mesh internal segitiga, jadi quad direkonstruksi dulu dengan
/// memasangkan segitiga koplanar berbagi edge (normal nyaris
/// sama, grup sama, quad konveks — lihat rekonstruksi poligon di
/// modul ini), lalu skema Catmull-Clark generik untuk poligon
/// dijalankan pada mesh poligon itu selama semua level (bukan
/// ditriangulasi di antara level), dan hasil akhir ditriangulasi
/// fan per quad. Segitiga yang tidak berpasangan ikut sebagai
/// poligon 3 sisi dan menjadi quad setelah level pertama.
///
/// Aturan standar: face point = rata-rata vertex face; edge
/// point interior = rata-rata dua ujung edge dan dua face point
/// tetangga; vertex point interior valensi n =
/// (Q + 2R + (n-3)S) / n dengan Q rata-rata face point
/// tetangga, R rata-rata titik tengah edge tetangga, S posisi
/// asal. Aturan boundary: edge point batas = titik tengah edge;
/// vertex batas dengan tepat dua edge batas =
/// (6S + B1 + B2) / 8; vertex sudut batas/non-manifold lain
/// (jumlah edge batas bukan 2) dipertahankan di tempat.
/// Catatan jujur soal penyusutan: sudut kubus bervalensi 3
/// tertarik kuat oleh aturan vertex standar, jadi volume kubus
/// sisi 2 setelah 1 level CC adalah 10/3 ≈ 3,33 — lebih kecil
/// daripada Loop [`subdivision_smooth`] pada kubus
/// tertriangulasi (≈ 4,01), karena diagonal segitiga Loop ikut
/// menahan bentuk. Itu perilaku Catmull-Clark yang benar
/// (sama seperti Blender tanpa crease), bukan bug; pada mesh
/// quad-dominan seperti silinder CC justru mempertahankan
/// volume lebih baik daripada Loop.
/// `levels` = 0 tidak mengubah mesh. Grup face dipertahankan;
/// UV dan warna cat dibuang (topologi berubah total).
/// Jumlah face naik ~4x per level, jadi level besar cepat berat.
pub fn subdivision_cc(mesh: &mut Mesh, levels: usize) {
    if levels == 0 || mesh.faces.is_empty() { return; }
    let mut polys = reconstruct_polygons(mesh);
    let mut verts: Vec<V3> = mesh.vertices.clone();
    for _ in 0..levels {
        let (v, p) = cc_once(&verts, &polys);
        verts = v;
        polys = p;
    }
    let mut out = Mesh { groups: mesh.groups.clone(), ..Default::default() };
    out.vertices = verts;
    for poly in &polys {
        for i in 1..poly.verts.len() - 1 {
            out.push_face(poly.verts[0], poly.verts[i], poly.verts[i + 1], poly.group);
        }
    }
    out.compact();
    *mesh = out;
}

/// Satu level Catmull-Clark pada mesh poligon: tiap sudut
/// poligon menjadi satu quad baru (vertex point, edge point
/// keluar, face point, edge point masuk).
fn cc_once(verts: &[V3], polys: &[Poly]) -> (Vec<V3>, Vec<Poly>) {
    // Face point: rata-rata vertex face.
    let face_points: Vec<V3> = polys.iter().map(|poly| {
        let mut c = [0.0; 3];
        for &v in &poly.verts { c = add(c, verts[v as usize]); }
        scale(c, 1.0 / poly.verts.len() as f64)
    }).collect();

    // Edge tak berarah -> face tetangga.
    let mut edge_faces: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (pi, poly) in polys.iter().enumerate() {
        for i in 0..poly.verts.len() {
            let (a, b) = (poly.verts[i], poly.verts[(i + 1) % poly.verts.len()]);
            let key = if a < b { (a, b) } else { (b, a) };
            edge_faces.entry(key).or_default().push(pi);
        }
    }
    // Ketetanggaan per vertex.
    let mut incident_faces: Vec<Vec<usize>> = vec![Vec::new(); verts.len()];
    for (pi, poly) in polys.iter().enumerate() {
        for &v in &poly.verts { incident_faces[v as usize].push(pi); }
    }
    let mut incident_edges: Vec<Vec<(u32, u32)>> = vec![Vec::new(); verts.len()];
    for &key in edge_faces.keys() {
        incident_edges[key.0 as usize].push(key);
        incident_edges[key.1 as usize].push(key);
    }

    let mut out_verts: Vec<V3> = Vec::new();
    // Vertex point (indeks sama dengan vertex asal).
    for (vi, &s) in verts.iter().enumerate() {
        let faces = &incident_faces[vi];
        if faces.is_empty() {
            out_verts.push(s);
            continue;
        }
        // Tetangga sepanjang edge batas.
        let boundary_nbrs: Vec<u32> = incident_edges[vi].iter()
            .filter(|key| edge_faces[key].len() == 1)
            .map(|key| if key.0 == vi as u32 { key.1 } else { key.0 })
            .collect();
        let p = if boundary_nbrs.len() == 2 {
            // Aturan boundary Catmull-Clark (kurva B-spline kubik).
            let b1 = verts[boundary_nbrs[0] as usize];
            let b2 = verts[boundary_nbrs[1] as usize];
            scale(add(add(scale(s, 6.0), b1), b2), 1.0 / 8.0)
        } else if !boundary_nbrs.is_empty() {
            // Sudut batas / non-manifold: dipertahankan di tempat.
            s
        } else {
            let n = faces.len() as f64;
            let mut q = [0.0; 3];
            for &pi in faces { q = add(q, face_points[pi]); }
            q = scale(q, 1.0 / n);
            let mut r = [0.0; 3];
            for key in &incident_edges[vi] {
                r = add(r, lerp(verts[key.0 as usize], verts[key.1 as usize], 0.5));
            }
            r = scale(r, 1.0 / incident_edges[vi].len() as f64);
            scale(add(add(q, scale(r, 2.0)), scale(s, n - 3.0)), 1.0 / n)
        };
        out_verts.push(p);
    }
    // Face point.
    let face_point_id: Vec<u32> = face_points.iter().map(|&p| {
        out_verts.push(p);
        (out_verts.len() - 1) as u32
    }).collect();
    // Edge point, urutan kunci terurut supaya deterministik.
    let mut edge_keys: Vec<(u32, u32)> = edge_faces.keys().copied().collect();
    edge_keys.sort_unstable();
    let mut edge_point_id: HashMap<(u32, u32), u32> = HashMap::new();
    for key in edge_keys {
        let (pa, pb) = (verts[key.0 as usize], verts[key.1 as usize]);
        let faces = &edge_faces[&key];
        let p = if faces.len() == 1 {
            // Edge batas: titik tengah.
            lerp(pa, pb, 0.5)
        } else {
            // Interior: rata-rata ujung + face point tetangga
            // (untuk non-manifold >2 face, semua face point ikut).
            let mut sum = add(pa, pb);
            for &pi in faces { sum = add(sum, face_points[pi]); }
            scale(sum, 1.0 / (2 + faces.len()) as f64)
        };
        out_verts.push(p);
        edge_point_id.insert(key, (out_verts.len() - 1) as u32);
    }
    // Quad baru per sudut poligon.
    let mut out_polys: Vec<Poly> = Vec::new();
    for (pi, poly) in polys.iter().enumerate() {
        let m = poly.verts.len();
        for i in 0..m {
            let v = poly.verts[i];
            let next = poly.verts[(i + 1) % m];
            let prev = poly.verts[(i + m - 1) % m];
            let key_out = if v < next { (v, next) } else { (next, v) };
            let key_in = if prev < v { (prev, v) } else { (v, prev) };
            out_polys.push(Poly {
                verts: vec![v, edge_point_id[&key_out],
                            face_point_id[pi], edge_point_id[&key_in]],
                group: poly.group,
            });
        }
    }
    (out_verts, out_polys)
}

/// Potong mesh dengan bidang (loop cut / knife): segitiga yang
/// dilintasi bidang dibelah, menghasilkan loop edge baru di bidang
/// itu. Bentuk & volume tidak berubah.
pub fn knife(mesh: &mut Mesh, normal: V3, point: V3) -> Result<(), String> {
    let n = norm(normal);
    if len(n) == 0.0 { return Err("knife: normal nol".into()); }
    let dist = |p: V3| dot(sub(p, point), n);
    let mut out = Mesh { groups: mesh.groups.clone(), ..Default::default() };
    out.vertices = mesh.vertices.clone();
    let mut cut_any = false;
    for (fi, f) in mesh.faces.iter().enumerate() {
        let pts: Vec<V3> = f.iter().map(|&i| mesh.vertices[i as usize]).collect();
        let ds: Vec<f64> = pts.iter().map(|p| dist(*p)).collect();
        if ds.iter().all(|d| *d > 1e-9) || ds.iter().all(|d| *d < -1e-9) {
            out.push_face(f[0], f[1], f[2], mesh.face_group[fi]);
            continue;
        }
        cut_any = true;
        // Sutherland-Hodgman dua sisi, lalu fan-triangulasi.
        for side in [1.0f64, -1.0] {
            let mut poly: Vec<V3> = Vec::new();
            for i in 0..3 {
                let (p, q) = (pts[i], pts[(i + 1) % 3]);
                let (dp, dq) = (ds[i] * side, ds[(i + 1) % 3] * side);
                if dp >= -1e-9 { poly.push(p); }
                if (dp > 1e-9 && dq < -1e-9) || (dp < -1e-9 && dq > 1e-9) {
                    let t = dp / (dp - dq);
                    poly.push(lerp(p, q, t));
                }
            }
            if poly.len() < 3 { continue; }
            let ids: Vec<u32> = poly.iter().map(|p| out.push_vert(*p)).collect();
            for i in 1..ids.len() - 1 {
                out.push_face(ids[0], ids[i], ids[i + 1], mesh.face_group[fi]);
            }
        }
    }
    if !cut_any {
        return Err("knife/loopcut: bidang tidak memotong mesh".into());
    }
    out.weld();
    out.compact();
    *mesh = out;
    Ok(())
}

/// Mirror modifier: gabung salinan cermin terhadap bidang
/// `axis = pos`. Bidang temu yang berimpit dibersihkan.
pub fn mirror(mesh: &mut Mesh, axis: Axis, pos: f64) {
    let mut copy = mesh.clone();
    let i = axis.index();
    for v in &mut copy.vertices { v[i] = 2.0 * pos - v[i]; }
    copy.flip();
    mesh.merge(&copy);
    mesh.weld();
    mesh.remove_opposite_duplicate_faces();
    mesh.uvs.clear();
}

/// Array modifier: `count` salinan total (termasuk asli),
/// tiap salinan bergeser `offset` dari sebelumnya.
pub fn array(mesh: &mut Mesh, count: usize, offset: V3) {
    let orig = mesh.clone();
    for k in 1..count.max(1) {
        let mut copy = orig.clone();
        copy.translate(scale(offset, k as f64));
        mesh.merge(&copy);
    }
    mesh.weld();
    mesh.remove_opposite_duplicate_faces();
}

/// Solidify modifier: beri ketebalan pada permukaan terbuka
/// (kulit kedua digeser sepanjang normal, batas dijahit).
pub fn solidify(mesh: &mut Mesh, thickness: f64) {
    let normals = mesh.vertex_normals();
    let base = mesh.vertices.len() as u32;
    for (i, v) in mesh.vertices.clone().iter().enumerate() {
        mesh.push_vert(sub(*v, scale(normals[i], thickness)));
    }
    let orig_faces: Vec<([u32; 3], u32)> = mesh.faces.iter().copied()
        .zip(mesh.face_group.iter().copied()).collect();
    for (f, g) in &orig_faces {
        mesh.push_face(f[0] + base, f[2] + base, f[1] + base, *g);
    }
    // Jahit edge batas.
    let mut directed: HashMap<(u32, u32), usize> = HashMap::new();
    for (f, _) in &orig_faces {
        for i in 0..3 { *directed.entry((f[i], f[(i + 1) % 3])).or_insert(0) += 1; }
    }
    let g = mesh.group_id("solidify");
    let boundary: Vec<(u32, u32)> = directed.keys().copied()
        .filter(|e| !directed.contains_key(&(e.1, e.0))).collect();
    for (a, b) in boundary {
        mesh.push_quad(b, a, a + base, b + base, g);
    }
    mesh.uvs.clear();
    mesh.compact();
}

/// Screw modifier: putar profil (mesh terbuka di bidang XZ)
/// mengelilingi sumbu Z sebesar `angle_deg` dalam `steps` langkah,
/// naik `height` total. 360 derajat = tertutup tanpa tutup ujung.
pub fn screw(mesh: &mut Mesh, angle_deg: f64, steps: usize, height: f64) -> Result<(), String> {
    let steps = steps.max(1);
    let orig = mesh.clone();
    let boundary = {
        let sel: Vec<usize> = (0..orig.faces.len()).collect();
        region_boundary(&orig, &sel)
    };
    if boundary.is_empty() {
        return Err("screw: profil harus mesh terbuka (mis. plane)".into());
    }
    let full = (angle_deg.abs() - 360.0).abs() < 1e-6 && height.abs() < 1e-9;
    let mut out = Mesh { groups: orig.groups.clone(), ..Default::default() };
    let rot = |p: V3, t: f64| -> V3 {
        let a = angle_deg.to_radians() * t;
        let (s, c) = a.sin_cos();
        [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2] + height * t]
    };
    let rings = if full { steps } else { steps + 1 };
    let mut ring_ids: Vec<Vec<u32>> = Vec::new();
    for k in 0..rings {
        let t = k as f64 / steps as f64;
        let mut ids = Vec::new();
        for v in &orig.vertices { ids.push(out.push_vert(rot(*v, t))); }
        ring_ids.push(ids);
    }
    let g = out.group_id("screw");
    for k in 0..steps {
        let cur = &ring_ids[k];
        let nxt = &ring_ids[(k + 1) % rings];
        for (a, b) in &boundary {
            out.push_quad(cur[*a as usize], cur[*b as usize],
                          nxt[*b as usize], nxt[*a as usize], g);
        }
    }
    if !full {
        for (fi, f) in orig.faces.iter().enumerate() {
            let s = &ring_ids[0];
            out.push_face(s[f[0] as usize], s[f[2] as usize], s[f[1] as usize],
                          orig.face_group[fi]);
            let e = &ring_ids[steps];
            out.push_face(e[f[0] as usize], e[f[1] as usize], e[f[2] as usize],
                          orig.face_group[fi]);
        }
    }
    out.weld();
    out.compact();
    if out.volume() < 0.0 { out.flip(); }
    *mesh = out;
    Ok(())
}

/// Displace modifier prosedural: vertex digeser sepanjang normal
/// sebesar gelombang sinus deterministik.
pub fn displace(mesh: &mut Mesh, amplitude: f64, frequency: f64) {
    let normals = mesh.vertex_normals();
    for (i, v) in mesh.vertices.iter_mut().enumerate() {
        let d = amplitude
            * (frequency * v[0]).sin()
            * (frequency * v[1] + 1.7).sin()
            * (frequency * v[2] + 0.6).cos();
        *v = add(*v, scale(normals[i], d));
    }
}

/// Kurva Bezier kubik dengan bevel: tabung mengikuti kurva,
/// `radius` penampang, `sides` sisi penampang, tutup di ujung.
pub fn bezier_tube(name: &str, p: [V3; 4], segments: usize,
                   radius: f64, sides: usize) -> Mesh {
    let segments = segments.max(2);
    let sides = sides.max(3);
    let point = |t: f64| -> V3 {
        let u = 1.0 - t;
        let mut r = [0.0; 3];
        let w = [u*u*u, 3.0*u*u*t, 3.0*u*t*t, t*t*t];
        for i in 0..4 { r = add(r, scale(p[i], w[i])); }
        r
    };
    let tangent = |t: f64| -> V3 {
        let u = 1.0 - t;
        let mut r = [0.0; 3];
        r = add(r, scale(sub(p[1], p[0]), 3.0 * u * u));
        r = add(r, scale(sub(p[2], p[1]), 6.0 * u * t));
        r = add(r, scale(sub(p[3], p[2]), 3.0 * t * t));
        norm(r)
    };
    let mut m = Mesh::new(name);
    // Frame sejajar-transport sederhana dari normal awal.
    let t0 = tangent(0.0);
    let helper = if t0[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let mut normal = norm(cross(helper, t0));
    let mut rings: Vec<Vec<u32>> = Vec::new();
    for k in 0..=segments {
        let t = k as f64 / segments as f64;
        let c = point(t);
        let tan = tangent(t);
        // Proyeksikan normal lama tegak lurus tangent baru.
        normal = norm(sub(normal, scale(tan, dot(normal, tan))));
        if len(normal) == 0.0 { normal = norm(cross(helper, tan)); }
        let binormal = cross(tan, normal);
        let mut ring = Vec::new();
        for j in 0..sides {
            let a = 2.0 * PI * j as f64 / sides as f64;
            let off = add(scale(normal, radius * a.cos()),
                          scale(binormal, radius * a.sin()));
            ring.push(m.push_vert(add(c, off)));
        }
        rings.push(ring);
    }
    for k in 0..segments {
        for j in 0..sides {
            let nj = (j + 1) % sides;
            m.push_quad(rings[k][j], rings[k][nj],
                        rings[k + 1][nj], rings[k + 1][j], 0);
        }
    }
    let c0 = m.push_vert(point(0.0));
    let c1 = m.push_vert(point(1.0));
    for j in 0..sides {
        let nj = (j + 1) % sides;
        m.push_face(c0, rings[0][nj], rings[0][j], 0);
        m.push_face(c1, rings[segments][j], rings[segments][nj], 0);
    }
    if m.volume() < 0.0 { m.flip(); }
    m
}

/// Font piksel 5x7 bawaan (ditulis sendiri) untuk teks 3D.
fn glyph(ch: char) -> Option<[&'static str; 7]> {
    Some(match ch {
        'A' => [".###.","#...#","#...#","#####","#...#","#...#","#...#"],
        'B' => ["####.","#...#","#...#","####.","#...#","#...#","####."],
        'C' => [".###.","#...#","#....","#....","#....","#...#",".###."],
        'D' => ["###..","#..#.","#...#","#...#","#...#","#..#.","###.."],
        'E' => ["#####","#....","#....","####.","#....","#....","#####"],
        'F' => ["#####","#....","#....","####.","#....","#....","#...."],
        'G' => [".###.","#...#","#....","#.###","#...#","#...#",".###."],
        'H' => ["#...#","#...#","#...#","#####","#...#","#...#","#...#"],
        'I' => [".###.","..#..","..#..","..#..","..#..","..#..",".###."],
        'J' => ["..###","...#.","...#.","...#.","...#.","#..#.",".##.."],
        'K' => ["#...#","#..#.","#.#..","##...","#.#..","#..#.","#...#"],
        'L' => ["#....","#....","#....","#....","#....","#....","#####"],
        'M' => ["#...#","##.##","#.#.#","#.#.#","#...#","#...#","#...#"],
        'N' => ["#...#","##..#","#.#.#","#..##","#...#","#...#","#...#"],
        'O' => [".###.","#...#","#...#","#...#","#...#","#...#",".###."],
        'P' => ["####.","#...#","#...#","####.","#....","#....","#...."],
        'Q' => [".###.","#...#","#...#","#...#","#.#.#","#..#.",".##.#"],
        'R' => ["####.","#...#","#...#","####.","#.#..","#..#.","#...#"],
        'S' => [".####","#....","#....",".###.","....#","....#","####."],
        'T' => ["#####","..#..","..#..","..#..","..#..","..#..","..#.."],
        'U' => ["#...#","#...#","#...#","#...#","#...#","#...#",".###."],
        'V' => ["#...#","#...#","#...#","#...#","#...#",".#.#.","..#.."],
        'W' => ["#...#","#...#","#...#","#.#.#","#.#.#","##.##","#...#"],
        'X' => ["#...#",".#.#.","..#..","..#..","..#..",".#.#.","#...#"],
        'Y' => ["#...#","#...#",".#.#.","..#..","..#..","..#..","..#.."],
        'Z' => ["#####","....#","...#.","..#..",".#...","#....","#####"],
        '0' => [".###.","#..##","#.#.#","##..#","#...#","#...#",".###."],
        '1' => ["..#..",".##..","..#..","..#..","..#..","..#..",".###."],
        '2' => [".###.","#...#","....#","...#.","..#..",".#...","#####"],
        '3' => ["####.","....#","....#",".###.","....#","....#","####."],
        '4' => ["...#.","..##.",".#.#.","#..#.","#####","...#.","...#."],
        '5' => ["#####","#....","####.","....#","....#","#...#",".###."],
        '6' => [".###.","#....","#....","####.","#...#","#...#",".###."],
        '7' => ["#####","....#","...#.","..#..","..#..","..#..","..#.."],
        '8' => [".###.","#...#","#...#",".###.","#...#","#...#",".###."],
        '9' => [".###.","#...#","#...#",".####","....#","....#",".###."],
        ' ' => [".....",".....",".....",".....",".....",".....","....."],
        '-' => [".....",".....",".....","#####",".....",".....","....."],
        '.' => [".....",".....",".....",".....",".....",".##..",".##.."],
        '!' => ["..#..","..#..","..#..","..#..","..#..",".....","..#.."],
        '?' => [".###.","#...#","....#","...#.","..#..",".....","..#.."],
        _ => return None,
    })
}

/// Teks 3D dari font piksel bawaan: tiap piksel jadi kolom solid,
/// dinding hanya di batas huruf. `size` = tinggi huruf,
/// `depth` = ketebalan. Huruf kecil otomatis jadi kapital.
pub fn text3d(name: &str, text: &str, size: f64, depth: f64) -> Result<Mesh, String> {
    let chars: Vec<char> = text.to_uppercase().chars().collect();
    if chars.is_empty() { return Err("text: teks kosong".into()); }
    let px = size / 7.0;
    let cols_per_char = 6usize; // 5 piksel + 1 spasi
    let total_cols = chars.len() * cols_per_char - 1;
    let filled = |col: isize, row: isize| -> bool {
        if col < 0 || row < 0 || row >= 7 || col >= total_cols as isize {
            return false;
        }
        let ci = col as usize / cols_per_char;
        let cx = col as usize % cols_per_char;
        if cx >= 5 { return false; }
        match glyph(chars[ci]) {
            Some(g) => g[row as usize].as_bytes()[cx] == b'#',
            None => false,
        }
    };
    for &ch in &chars {
        if glyph(ch).is_none() {
            return Err(format!("text: karakter '{}' belum ada di font bawaan (A-Z 0-9 spasi - . ! ?)", ch));
        }
    }
    let mut m = Mesh::new(name);
    let x0 = -(total_cols as f64) * px / 2.0;
    let z0 = -size / 2.0;
    // Vertex grid depan (y=+depth/2) dan belakang, dibuat malas.
    // Titik grid tempat piksel hanya bersentuhan diagonal (pinch)
    // harus dipisah per kuadran, kalau tidak edge vertikalnya
    // dipakai 4 face (non-manifold).
    let pinch_tag = |gx: isize, gz: isize, col: isize, row: isize| -> u8 {
        let nw = filled(gx - 1, gz - 1);
        let ne = filled(gx, gz - 1);
        let sw = filled(gx - 1, gz);
        let se = filled(gx, gz);
        let pinch = (nw && se && !ne && !sw) || (ne && sw && !nw && !se);
        if !pinch { return 0; }
        ((col >= gx) as u8) | (((row >= gz) as u8) << 1)
    };
    let mut front: HashMap<(isize, isize, u8), u32> = HashMap::new();
    let mut back: HashMap<(isize, isize, u8), u32> = HashMap::new();
    let vert = |m: &mut Mesh, map: &mut HashMap<(isize, isize, u8), u32>,
                    gx: isize, gz: isize, y: f64, tag: u8| -> u32 {
        if let Some(&id) = map.get(&(gx, gz, tag)) { return id; }
        let p = [x0 + gx as f64 * px, y, z0 + (7 - gz) as f64 * px];
        let id = m.push_vert(p);
        map.insert((gx, gz, tag), id);
        id
    };
    for row in 0..7isize {
        for col in 0..total_cols as isize {
            if !filled(col, row) { continue; }
            let (gx, gz) = (col, row);
            let f00 = vert(&mut m, &mut front, gx, gz, depth / 2.0, pinch_tag(gx, gz, col, row));
            let f10 = vert(&mut m, &mut front, gx + 1, gz, depth / 2.0, pinch_tag(gx + 1, gz, col, row));
            let f11 = vert(&mut m, &mut front, gx + 1, gz + 1, depth / 2.0, pinch_tag(gx + 1, gz + 1, col, row));
            let f01 = vert(&mut m, &mut front, gx, gz + 1, depth / 2.0, pinch_tag(gx, gz + 1, col, row));
            let b00 = vert(&mut m, &mut back, gx, gz, -depth / 2.0, pinch_tag(gx, gz, col, row));
            let b10 = vert(&mut m, &mut back, gx + 1, gz, -depth / 2.0, pinch_tag(gx + 1, gz, col, row));
            let b11 = vert(&mut m, &mut back, gx + 1, gz + 1, -depth / 2.0, pinch_tag(gx + 1, gz + 1, col, row));
            let b01 = vert(&mut m, &mut back, gx, gz + 1, -depth / 2.0, pinch_tag(gx, gz + 1, col, row));
            // Depan menghadap +Y, belakang -Y.
            m.push_quad(f01, f11, f10, f00, 0);
            m.push_quad(b00, b10, b11, b01, 0);
            // Dinding di sisi yang tetangganya kosong.
            if !filled(col, row - 1) { m.push_quad(f00, f10, b10, b00, 0); } // atas
            if !filled(col, row + 1) { m.push_quad(b01, b11, f11, f01, 0); } // bawah
            if !filled(col - 1, row) { m.push_quad(b00, b01, f01, f00, 0); } // kiri
            if !filled(col + 1, row) { m.push_quad(f10, f11, b11, b10, 0); } // kanan
        }
    }
    if m.faces.is_empty() { return Err("text: tidak ada piksel huruf".into()); }
    if m.volume() < 0.0 { m.flip(); }
    Ok(m)
}

/// Glyph garis tunggal (single-stroke, gaya Hershey tapi
/// koordinat ditulis sendiri ringkas) pada grid x 0..4, y 0..6
/// (y ke atas). Format: stroke dipisah `;`, titik `x,y`
/// dipisah spasi. Stroke satu titik = titik (dot).
fn glyph_stroke(ch: char) -> Option<&'static str> {
    Some(match ch {
        'A' => "0,0 2,6 4,0;0.7,2 3.3,2",
        'B' => "0,0 0,6 2.6,6 3.6,5 3.6,4 2.6,3 0,3;2.6,3 3.6,2 3.6,1 2.6,0 0,0",
        'C' => "3.8,5 2.8,6 1.2,6 0,4.8 0,1.2 1.2,0 2.8,0 3.8,1",
        'D' => "0,0 0,6 2.2,6 3.8,4.5 3.8,1.5 2.2,0 0,0",
        'E' => "3.8,6 0,6 0,0 3.8,0;0,3 3,3",
        'F' => "3.8,6 0,6 0,0;0,3 3,3",
        'G' => "3.8,5 2.8,6 1.2,6 0,4.8 0,1.2 1.2,0 2.8,0 4,1.2 4,2.6 2.4,2.6",
        'H' => "0,0 0,6;4,0 4,6;0,3 4,3",
        'I' => "2,0 2,6;0.6,6 3.4,6;0.6,0 3.4,0",
        'J' => "4,6 4,1.2 3,0 1.2,0 0,1.2",
        'K' => "0,0 0,6;3.8,6 0.4,3.2;1.2,3.8 4,0",
        'L' => "0,6 0,0 3.8,0",
        'M' => "0,0 0,6 2,3.4 4,6 4,0",
        'N' => "0,0 0,6 4,0 4,6",
        'O' => "1.2,6 2.8,6 4,4.8 4,1.2 2.8,0 1.2,0 0,1.2 0,4.8 1.2,6",
        'P' => "0,0 0,6 2.8,6 4,5 4,3.8 2.8,3 0,3",
        'Q' => "1.2,6 2.8,6 4,4.8 4,1.2 2.8,0 1.2,0 0,1.2 0,4.8 1.2,6;2.4,1.8 4.1,0",
        'R' => "0,0 0,6 2.8,6 4,5 4,3.8 2.8,3 0,3;2.2,3 4,0",
        'S' => "3.8,5.2 2.8,6 1.2,6 0.2,5 0.2,4 1.2,3.2 2.8,2.8 3.8,2 3.8,1 2.8,0 1.2,0 0.2,0.8",
        'T' => "0,6 4,6;2,6 2,0",
        'U' => "0,6 0,1.2 1.2,0 2.8,0 4,1.2 4,6",
        'V' => "0,6 2,0 4,6",
        'W' => "0,6 0.9,0 2,3.6 3.1,0 4,6",
        'X' => "0,0 4,6;0,6 4,0",
        'Y' => "0,6 2,3.4 4,6;2,3.4 2,0",
        'Z' => "0,6 4,6 0,0 4,0",
        '0' => "1.2,6 2.8,6 4,4.8 4,1.2 2.8,0 1.2,0 0,1.2 0,4.8 1.2,6;1,1 3,5",
        '1' => "1,4.8 2.4,6 2.4,0;0.8,0 3.6,0",
        '2' => "0.2,5 1.2,6 2.8,6 3.8,5 3.8,3.8 0,0 4,0",
        '3' => "0.4,5.4 1.4,6 2.8,6 3.8,5 3.8,4 2.8,3.2 1.6,3.2;2.8,3.2 3.8,2.2 3.8,1 2.8,0 1.2,0 0.2,0.8",
        '4' => "0,2 2.8,6 2.8,0;0,2 4,2",
        '5' => "3.8,6 0.4,6 0.4,3.4 2.8,3.4 3.8,2.4 3.8,1 2.8,0 1,0 0.2,0.9",
        '6' => "3.6,5.2 2.6,6 1.4,5.6 0.2,3.8 0.2,1.2 1.2,0 2.8,0 3.8,1 3.8,2.2 2.8,3 1.2,3 0.2,2.2",
        '7' => "0,6 4,6 2,0",
        '8' => "1.2,6 2.8,6 3.6,5.2 3.6,4.2 2.8,3.4 1.2,3.4 0.4,4.2 0.4,5.2 1.2,6;1.2,3.4 2.8,3.4 3.8,2.4 3.8,1 2.8,0 1.2,0 0.2,1 0.2,2.4 1.2,3.4",
        '9' => "0.4,0.8 1.4,0 2.6,0.4 3.8,2.2 3.8,4.8 2.8,6 1.2,6 0.2,5 0.2,3.8 1.2,3 2.8,3 3.8,3.8",
        ' ' => "",
        '-' => "0.4,3 3.6,3",
        '.' => "2,0.3",
        '!' => "2,6 2,1.8;2,0.3",
        '?' => "0.4,5 1.2,6 2.8,6 3.8,5 3.8,4 2,2.8 2,1.8;2,0.3",
        _ => return None,
    })
}

/// Satu segmen stroke jadi box bervolume: sumbu u sepanjang
/// segmen (bidang XZ), v tegak lurus u di bidang XZ, w sumbu Y.
/// Box diperpanjang `radius` di kedua ujung supaya sambungan
/// antar segmen tertutup; lebar box 2*radius, tebal `depth`.
fn stroke_box(m: &mut Mesh, p: V3, q: V3, radius: f64, depth: f64) {
    let d = sub(q, p);
    let seg_len = len(d);
    let u = if seg_len > 1e-12 { scale(d, 1.0 / seg_len) } else { [1.0, 0.0, 0.0] };
    // (u, v, w) right-handed: cross(u, v) = w = +Y.
    let v = [u[2], 0.0, -u[0]];
    let w = [0.0, 1.0, 0.0];
    let center = lerp(p, q, 0.5);
    let hu = seg_len / 2.0 + radius;
    let mut ids = [0u32; 8];
    for (i, (su, sv, sw)) in [
        (-1.0, -1.0, -1.0), (1.0, -1.0, -1.0),
        (1.0, 1.0, -1.0), (-1.0, 1.0, -1.0),
        (-1.0, -1.0, 1.0), (1.0, -1.0, 1.0),
        (1.0, 1.0, 1.0), (-1.0, 1.0, 1.0),
    ].iter().enumerate() {
        let pos = add(center, add(add(scale(u, su * hu), scale(v, sv * radius)),
                                  scale(w, sw * depth / 2.0)));
        ids[i] = m.push_vert(pos);
    }
    // Winding keluar untuk sumbu right-handed (u, v, w).
    let faces: [[usize; 3]; 12] = [
        [0, 2, 1], [0, 3, 2], // -w
        [4, 5, 6], [4, 6, 7], // +w
        [0, 4, 7], [0, 7, 3], // -u
        [1, 2, 6], [1, 6, 5], // +u
        [0, 1, 5], [0, 5, 4], // -v
        [3, 7, 6], [3, 6, 2], // +v
    ];
    for f in faces {
        m.push_face(ids[f[0]], ids[f[1]], ids[f[2]], 0);
    }
}

/// Teks 3D stroke font: jauh lebih halus daripada font piksel
/// [`text3d`] karena glyph-nya garis tunggal (single-stroke,
/// gaya Hershey, koordinat ditulis sendiri) A-Z 0-9 spasi
/// `- . ! ?`, dan tiap segmen stroke menjadi box bervolume.
/// `size` = tinggi huruf nominal termasuk ketebalan stroke
/// (radius stroke = 0.06 * size; bbox tegak bisa melebihi
/// `size` sampai sekitar satu radius di tiap sisi karena box
/// segmen diperpanjang di ujung sambungan), `depth` = ketebalan huruf
/// sepanjang Y. Teks berpusat di origin: X mendatar, Z tegak,
/// Y kedalaman. Huruf kecil otomatis jadi kapital.
///
/// Tiap box segmen tertutup manifold sendiri, jadi audit
/// topologis keseluruhan tertutup; box yang bersambungan/
/// bersilangan (mis. palang A, silang X) saling menembus di
/// dalam — tidak di-boolean-union, jadi volume total menghitung
/// daerah tumpang tindih lebih dari sekali dan permukaan dalam
/// tetap ada (tidak terlihat dari luar).
pub fn text3d_stroke(name: &str, text: &str, size: f64, depth: f64) -> Result<Mesh, String> {
    let chars: Vec<char> = text.to_uppercase().chars().collect();
    if chars.is_empty() { return Err("text_stroke: teks kosong".into()); }
    if size <= 0.0 || !size.is_finite() {
        return Err("text_stroke: size harus positif".into());
    }
    if depth <= 0.0 || !depth.is_finite() {
        return Err("text_stroke: depth harus positif".into());
    }
    for &ch in &chars {
        if glyph_stroke(ch).is_none() {
            return Err(format!(
                "text_stroke: karakter '{}' belum ada di font stroke (A-Z 0-9 spasi - . ! ?)", ch));
        }
    }
    let radius = 0.06 * size;
    // Grid glyph 4x6 satuan; satuan dipilih supaya tinggi total
    // (6 satuan + diameter stroke) tepat `size`.
    let unit = (size - 2.0 * radius) / 6.0;
    let advance = 5.6 * unit;
    let total_w = (chars.len() - 1) as f64 * advance + 4.0 * unit + 2.0 * radius;
    let mut m = Mesh::new(name);
    for (ci, &ch) in chars.iter().enumerate() {
        let spec = glyph_stroke(ch).unwrap();
        if spec.is_empty() { continue; }
        let x_base = -total_w / 2.0 + radius + ci as f64 * advance;
        let to_world = |gx: f64, gy: f64| -> V3 {
            [x_base + gx * unit, 0.0, -size / 2.0 + radius + gy * unit]
        };
        for stroke in spec.split(';') {
            let pts: Vec<V3> = stroke.split_whitespace().map(|tok| {
                let mut it = tok.split(',');
                let gx: f64 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                let gy: f64 = it.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
                to_world(gx, gy)
            }).collect();
            if pts.len() == 1 {
                // Dot: box kecil di titik itu.
                stroke_box(&mut m, pts[0], pts[0], radius, depth);
            }
            for pair in pts.windows(2) {
                stroke_box(&mut m, pair[0], pair[1], radius, depth);
            }
        }
    }
    if m.faces.is_empty() {
        return Err("text_stroke: tidak ada stroke huruf (teks hanya spasi?)".into());
    }
    Ok(m)
}

/// UV unwrap dasar: `box` (proyeksi dari sisi dominan normal)
/// atau `planar` (proyeksi XY). `scale` pengali koordinat UV.
pub fn uv_unwrap(mesh: &mut Mesh, mode: &str, scale_uv: f64) -> Result<(), String> {
    let (lo, hi) = mesh.bbox();
    let size = sub(hi, lo);
    let mut uvs = vec![[0.0, 0.0]; mesh.vertices.len()];
    match mode {
        "planar" => {
            for (i, v) in mesh.vertices.iter().enumerate() {
                uvs[i] = [v[0] * scale_uv, v[1] * scale_uv];
            }
        }
        "box" => {
            let normals = mesh.vertex_normals();
            for (i, v) in mesh.vertices.iter().enumerate() {
                let n = normals[i];
                let (a, b) = if n[0].abs() >= n[1].abs() && n[0].abs() >= n[2].abs() {
                    (1, 2)
                } else if n[1].abs() >= n[2].abs() {
                    (0, 2)
                } else {
                    (0, 1)
                };
                let da = if size[a] > 0.0 { size[a] } else { 1.0 };
                let db = if size[b] > 0.0 { size[b] } else { 1.0 };
                uvs[i] = [(v[a] - lo[a]) / da * scale_uv,
                          (v[b] - lo[b]) / db * scale_uv];
            }
        }
        other => return Err(format!("uv: mode '{}' tidak dikenal (box|planar)", other)),
    }
    mesh.uvs = uvs;
    Ok(())
}

/// Snap semua vertex ke kelipatan `grid`.
pub fn snap(mesh: &mut Mesh, grid: f64) {
    if grid <= 0.0 { return; }
    for v in &mut mesh.vertices {
        for c in v.iter_mut() { *c = (*c / grid).round() * grid; }
    }
    mesh.weld();
    mesh.compact();
}

/// Jarak antara centroid dua mesh.
pub fn distance(a: &Mesh, b: &Mesh) -> f64 {
    len(sub(a.centroid(), b.centroid()))
}

/// Sudut (derajat) di centroid `b` antara centroid `a` dan `c`.
pub fn angle_deg(a: &Mesh, b: &Mesh, c: &Mesh) -> f64 {
    let u = norm(sub(a.centroid(), b.centroid()));
    let v = norm(sub(c.centroid(), b.centroid()));
    dot(u, v).clamp(-1.0, 1.0).acos().to_degrees()
}

/// UV editor (versi teks, tahap 3): transform semua UV —
/// skala, offset, rotasi derajat terhadap titik (0.5, 0.5).
pub fn uv_transform(mesh: &mut Mesh, scale_uv: [f64; 2],
                    offset: [f64; 2], rotate_deg: f64) -> Result<(), String> {
    if mesh.uvs.len() != mesh.vertices.len() || mesh.uvs.is_empty() {
        return Err("uvtransform: objek belum punya UV (jalankan `uv <nama> box` dulu)".into());
    }
    let (s, c) = rotate_deg.to_radians().sin_cos();
    for uv in &mut mesh.uvs {
        let x = (uv[0] - 0.5) * scale_uv[0];
        let y = (uv[1] - 0.5) * scale_uv[1];
        uv[0] = 0.5 + x * c - y * s + offset[0];
        uv[1] = 0.5 + x * s + y * c + offset[1];
    }
    Ok(())
}

/// Laporan cek UV: rentang, jumlah di luar 0..1, face UV degenerat.
pub fn uv_check(mesh: &Mesh) -> String {
    if mesh.uvs.len() != mesh.vertices.len() || mesh.uvs.is_empty() {
        return "belum punya UV".to_string();
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    let mut outside = 0usize;
    for uv in &mesh.uvs {
        for k in 0..2 {
            lo[k] = lo[k].min(uv[k]);
            hi[k] = hi[k].max(uv[k]);
        }
        if !(0.0..=1.0).contains(&uv[0]) || !(0.0..=1.0).contains(&uv[1]) {
            outside += 1;
        }
    }
    let mut degenerate = 0usize;
    for f in &mesh.faces {
        let (a, b, c) = (mesh.uvs[f[0] as usize], mesh.uvs[f[1] as usize],
                         mesh.uvs[f[2] as usize]);
        let area2 = ((b[0] - a[0]) * (c[1] - a[1])
            - (b[1] - a[1]) * (c[0] - a[0])).abs();
        if area2 < 1e-12 { degenerate += 1; }
    }
    format!("UV rentang [{:.3},{:.3}]..[{:.3},{:.3}], {} vertex di luar 0..1, {} face UV degenerat",
            lo[0], lo[1], hi[0], hi[1], outside, degenerate)
}

/// Texture painting dasar (tahap 3): cat warna per-face atau
/// per-vertex pada region `all|top|bottom|side` (berdasarkan
/// normal face / normal vertex terhadap sumbu Z).
/// Hasilnya menggantikan base color saat render.
pub fn paint(mesh: &mut Mesh, mode: &str, region: &str,
             color: [f64; 3], base: [f64; 3]) -> Result<usize, String> {
    let in_region = |nz: f64| match region {
        "all" => true,
        "top" => nz > 0.7,
        "bottom" => nz < -0.7,
        "side" => nz.abs() <= 0.7,
        _ => false,
    };
    if !matches!(region, "all" | "top" | "bottom" | "side") {
        return Err(format!("paint: region '{}' tidak dikenal (all|top|bottom|side)", region));
    }
    match mode {
        "face" => {
            if mesh.face_colors.len() != mesh.faces.len() {
                // Face yang belum dicat mempertahankan base color objek.
                mesh.face_colors = vec![base; mesh.faces.len()];
            }
            let mut count = 0;
            for i in 0..mesh.faces.len() {
                let n = mesh.face_normal(mesh.faces[i]);
                if in_region(n[2]) {
                    mesh.face_colors[i] = color;
                    count += 1;
                }
            }
            Ok(count)
        }
        "vertex" => {
            if mesh.vertex_colors.len() != mesh.vertices.len() {
                mesh.vertex_colors = vec![base; mesh.vertices.len()];
            }
            let normals = mesh.vertex_normals();
            let mut count = 0;
            for i in 0..mesh.vertices.len() {
                if in_region(normals[i][2]) {
                    mesh.vertex_colors[i] = color;
                    count += 1;
                }
            }
            Ok(count)
        }
        other => Err(format!("paint: mode '{}' tidak dikenal (face|vertex)", other)),
    }
}

// ------------------------------------------ perbaikan 4: dyntopo sculpt
//
// Implementasi dyntopo (subdivisi adaptif lokal saat brush) ada
// di `sim.rs` bersama brush sculpt-nya; di-re-export di sini
// karena secara konsep ini operasi modeling/topologi.
pub use crate::sim::{
    dyntopo_refine, sculpt_dyntopo, DyntopoParams, DyntopoReport,
};
