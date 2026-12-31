//! Perbaikan kekurangan putaran 2: PnP motion tracking 3D,
//! USD animasi (timeSamples), FBX binary subset + FBX ASCII
//! animasi/kamera, paint brush UV. Std saja, clean-room.
use crate::mesh::*;

// ------------------------------------------------------------ PnP 3D

/// Hasil estimasi pose kamera PnP: titik dunia X -> kamera
/// `R*X + t` (sumbu kamera x kanan, y bawah, z ke depan),
/// proyeksi `u = cx + f*x/z`, `v = cy + f*y/z`.
#[derive(Clone, Debug)]
pub struct PnpPose {
    pub r: [[f64; 3]; 3],
    pub t: V3,
    /// RMS error reproyeksi piksel.
    pub rms_px: f64,
}

fn rodrigues(w: V3) -> [[f64; 3]; 3] {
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
fn mat_vec(m: [[f64; 3]; 3], v: V3) -> V3 {
    [dot(m[0], v), dot(m[1], v), dot(m[2], v)]
}
fn mat_mul(a: [[f64; 3]; 3], b: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut o = [[0.0; 3]; 3];
    for i in 0..3 { for j in 0..3 {
        o[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j]
            + a[i][2] * b[2][j];
    } }
    o
}

/// Estimasi pose kamera dari >=6 korespondensi titik 3D dunia <->
/// piksel 2D, intrinsik focal `f` + pusat (cx, cy). Gauss-Newton
/// Levenberg dari tebakan awal kamera di `cam_guess` menghadap
/// centroid titik. Akurasi jujur: kasar, sensitif tebakan awal &
/// distribusi titik; bukan bundle adjustment.
pub fn solve_pnp(points3d: &[V3], points2d: &[[f64; 2]],
                 focal: f64, cx: f64, cy: f64, cam_guess: V3)
    -> Result<PnpPose, String> {
    if points3d.len() != points2d.len() || points3d.len() < 6 {
        return Err("pnp: butuh >=6 korespondensi 3D-2D".into());
    }
    if focal <= 0.0 { return Err("pnp: focal harus > 0".into()); }
    let mut centroid = [0.0; 3];
    for p in points3d { centroid = add(centroid, *p); }
    centroid = scale(centroid, 1.0 / points3d.len() as f64);
    // Basis kamera awal: z ke centroid, x kanan, y bawah.
    let fwd = norm(sub(centroid, cam_guess));
    if len(fwd) == 0.0 { return Err("pnp: tebakan kamera = centroid".into()); }
    let right = norm(cross(fwd, [0.0, 0.0, 1.0]));
    let right = if len(right) == 0.0 { [1.0, 0.0, 0.0] } else { right };
    let down = cross(fwd, right);
    // R baris = sumbu kamera dalam dunia.
    let mut r = [right, down, fwd];
    let mut t = scale(mat_vec(r, cam_guess), -1.0);
    let residuals = |r: [[f64; 3]; 3], t: V3| -> Vec<f64> {
        let mut out = Vec::with_capacity(points3d.len() * 2);
        for (p, q) in points3d.iter().zip(points2d) {
            let c = add(mat_vec(r, *p), t);
            let z = c[2].max(1e-6);
            out.push(cx + focal * c[0] / z - q[0]);
            out.push(cy + focal * c[1] / z - q[1]);
        }
        out
    };
    let cost = |res: &[f64]| res.iter().map(|x| x * x).sum::<f64>();
    let mut res = residuals(r, t);
    let mut cur = cost(&res);
    let mut lambda = 1e-3f64;
    for _ in 0..200 {
        // Jacobian numerik 6 parameter (rotvec delta, t delta).
        let n = res.len();
        let mut j = vec![[0.0; 6]; n];
        for k in 0..6 {
            let eps = 1e-6;
            let (r2, t2) = if k < 3 {
                let mut w = [0.0; 3]; w[k] = eps;
                (mat_mul(rodrigues(w), r), t)
            } else {
                let mut tt = t; tt[k - 3] += eps; (r, tt)
            };
            let res2 = residuals(r2, t2);
            for i in 0..n { j[i][k] = (res2[i] - res[i]) / eps; }
        }
        // (J^T J + lambda I) delta = -J^T res, eliminasi Gauss.
        let mut a = [[0.0; 7]; 6];
        for i in 0..6 {
            for jj in 0..6 {
                a[i][jj] = (0..n).map(|row| j[row][i] * j[row][jj]).sum();
            }
            a[i][i] += lambda;
            a[i][6] = -(0..n).map(|row| j[row][i] * res[row]).sum::<f64>();
        }
        for col in 0..6 {
            let piv = (col..6).max_by(|&x, &y|
                a[x][col].abs().partial_cmp(&a[y][col].abs())
                    .unwrap_or(std::cmp::Ordering::Equal)).unwrap();
            if a[piv][col].abs() < 1e-14 { continue; }
            a.swap(col, piv);
            let d = a[col][col];
            for jj in col..7 { a[col][jj] /= d; }
            for row in 0..6 {
                if row != col {
                    let f = a[row][col];
                    for jj in col..7 { a[row][jj] -= f * a[col][jj]; }
                }
            }
        }
        let delta: [f64; 6] = [a[0][6], a[1][6], a[2][6],
                               a[3][6], a[4][6], a[5][6]];
        let r_new = mat_mul(rodrigues([delta[0], delta[1], delta[2]]), r);
        let t_new = add(t, [delta[3], delta[4], delta[5]]);
        let res_new = residuals(r_new, t_new);
        let new_cost = cost(&res_new);
        if new_cost < cur {
            let done = (cur - new_cost) < 1e-12 * (cur + 1.0);
            r = r_new; t = t_new; res = res_new; cur = new_cost;
            lambda = (lambda * 0.3).max(1e-12);
            if done { break; }
        } else {
            lambda *= 10.0;
            if lambda > 1e12 { break; }
        }
    }
    Ok(PnpPose { r, t, rms_px: (cur / res.len() as f64).sqrt() })
}

impl PnpPose {
    /// Posisi kamera dunia: -R^T t.
    pub fn camera_position(&self) -> V3 {
        let rt = [[self.r[0][0], self.r[1][0], self.r[2][0]],
                  [self.r[0][1], self.r[1][1], self.r[2][1]],
                  [self.r[0][2], self.r[1][2], self.r[2][2]]];
        scale(mat_vec(rt, self.t), -1.0)
    }
    pub fn project(&self, p: V3, focal: f64, cx: f64, cy: f64)
        -> [f64; 2] {
        let c = add(mat_vec(self.r, p), self.t);
        [cx + focal * c[0] / c[2].max(1e-9),
         cy + focal * c[1] / c[2].max(1e-9)]
    }
}

// -------------------------------------------------------- USD animasi

/// USDA dengan animasi: mesh statis dari `stage6::to_usda` plus
/// prim Xform per objek beranimasi berisi
/// `xformOp:translate.timeSamples` (delta loc dari track) dan
/// kamera `focalLength.timeSamples` dari track fov. USDC biner
/// tidak ditulis (format crate biner kompleks) — jujur.
pub fn to_usda_animated(scene: &Scene) -> String {
    let mut s = crate::stage6::to_usda(scene);
    // Sisipkan metadata rentang waktu di header.
    s = s.replacen("    upAxis = \"Z\"\n)",
        &format!("    upAxis = \"Z\"\n    startTimeCode = {}\n    \
                  endTimeCode = {}\n    timeCodesPerSecond = {}\n)",
                 scene.anim.frame_start, scene.anim.frame_end,
                 scene.anim.fps), 1);
    let mut extra = String::new();
    for o in &scene.objects {
        if let Some(track) = scene.anim.track(&o.name, "loc") {
            if track.keys.is_empty() { continue; }
            let name: String = o.name.chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_'
                     { c } else { '_' }).collect();
            extra.push_str(&format!(
                "    def Xform \"{}_anim\"\n    {{\n        \
                 double3 xformOp:translate.timeSamples = {{\n",
                name));
            for k in &track.keys {
                let v = &k.values;
                extra.push_str(&format!(
                    "            {}: ({:.6}, {:.6}, {:.6}),\n", k.frame,
                    v.first().copied().unwrap_or(0.0),
                    v.get(1).copied().unwrap_or(0.0),
                    v.get(2).copied().unwrap_or(0.0)));
            }
            extra.push_str("        }\n        uniform token[] \
                            xformOpOrder = [\"xformOp:translate\"]\n    }\n");
        }
    }
    if let Some(track) = scene.anim.track("camera", "fov") {
        if !track.keys.is_empty() {
            extra.push_str("    def Camera \"CameraAnim\"\n    {\n        \
                            float focalLength.timeSamples = {\n");
            for k in &track.keys {
                let fov = k.values.first().copied().unwrap_or(50.0);
                extra.push_str(&format!(
                    "            {}: {:.4},\n", k.frame,
                    18.0 / (fov.to_radians() / 2.0).tan().max(1e-6)));
            }
            extra.push_str("        }\n    }\n");
        }
    }
    if !extra.is_empty() {
        // Masukkan sebelum kurung tutup World terakhir.
        if let Some(pos) = s.rfind("\n}\n") {
            s.insert_str(pos + 1, &extra);
        } else {
            s.push_str(&extra);
        }
    }
    s
}

// ------------------------------------------------------------- FBX

/// FBX ASCII diperkuat: isi `to_fbx_ascii` + Camera node +
/// AnimationStack/CurveNode/Curve untuk track loc objek
/// (Translation X/Y/Z, waktu FBX = frame * 46186158000/fps).
pub fn to_fbx_ascii_animated(scene: &Scene) -> String {
    let mut s = crate::stage6::to_fbx_ascii(scene);
    let insert = s.rfind("}\nConnections:");
    let mut objs = String::new();
    let c = &scene.camera;
    objs.push_str(&format!(
        "\tCamera: 9000, \"Camera::Camera\", \"\" {{\n\t\t\
         Properties70:  {{\n\t\t\tP: \"Position\", \"Vector3D\", \"Vector\", \
         \"\",{:.4},{:.4},{:.4}\n\t\t\tP: \"InterestPosition\", \
         \"Vector3D\", \"Vector\", \"\",{:.4},{:.4},{:.4}\n\t\t\t\
         P: \"FieldOfView\", \"Number\", \"\", \"A\",{:.3}\n\t\t}}\n\t}}\n\
         \tModel: 9001, \"Model::Camera\", \"Camera\" {{\n\t\tVersion: 232\n\t}}\n",
        c.position[0], c.position[1], c.position[2],
        c.target[0], c.target[1], c.target[2], c.fov_deg));
    let mut curve_id = 9100i64;
    let mut conns = String::from("\tC: \"OO\",9001,0\n\tC: \"OO\",9000,9001\n");
    let mut has_anim = false;
    for (i, o) in scene.objects.iter().enumerate() {
        let Some(track) = scene.anim.track(&o.name, "loc") else { continue };
        if track.keys.is_empty() { continue; }
        has_anim = true;
        let model_id = 1000 + i as i64 * 10 + 2;
        let node_id = curve_id; curve_id += 1;
        objs.push_str(&format!(
            "\tAnimationCurveNode: {}, \"AnimCurveNode::T\", \"\" {{\n\t\t\
             Properties70:  {{\n\t\t\tP: \"d|X\", \"Number\", \"\", \"A\",0\n\t\t\t\
             P: \"d|Y\", \"Number\", \"\", \"A\",0\n\t\t\tP: \"d|Z\", \"Number\", \
             \"\", \"A\",0\n\t\t}}\n\t}}\n", node_id));
        conns.push_str(&format!(
            "\tC: \"OP\",{}, {}, \"Lcl Translation\"\n", node_id, model_id)
            .replace(", ", ","));
        for axis in 0..3 {
            let cid = curve_id; curve_id += 1;
            let times: Vec<String> = track.keys.iter().map(|k|
                format!("{}", (k.frame / scene.anim.fps.max(1.0)
                               * 46186158000.0) as i64)).collect();
            let vals: Vec<String> = track.keys.iter().map(|k|
                format!("{:.6}", k.values.get(axis).copied()
                        .unwrap_or(0.0))).collect();
            objs.push_str(&format!(
                "\tAnimationCurve: {}, \"AnimCurve::\", \"\" {{\n\t\t\
                 KeyTime: *{} {{\n\t\t\ta: {}\n\t\t}}\n\t\t\
                 KeyValueFloat: *{} {{\n\t\t\ta: {}\n\t\t}}\n\t}}\n",
                cid, times.len(), times.join(","),
                vals.len(), vals.join(",")));
            conns.push_str(&format!("\tC: \"OP\",{},{},\"d|{}\"\n",
                                    cid, node_id,
                                    ["X", "Y", "Z"][axis]));
        }
    }
    if has_anim {
        objs.push_str("\tAnimationStack: 9050, \"AnimStack::Take 001\", \"\" {\n\t}\n\
                       \tAnimationLayer: 9051, \"AnimLayer::BaseLayer\", \"\" {\n\t}\n");
        conns.push_str("\tC: \"OO\",9051,9050\n");
    }
    if let Some(pos) = insert {
        s.insert_str(pos, &objs);
    }
    if let Some(pos) = s.rfind("}\n") {
        s.insert_str(pos, &conns);
    }
    s
}

// FBX binary 7400 yang bisa diimpor Blender sungguhan (teruji
// Blender 4.5.17 headless, perbaikan putaran 3): struktur node
// lengkap format publik FBX — FBXHeaderExtension (+SceneInfo),
// FileId/CreationTime/Creator, GlobalSettings (Z-up,
// UnitScaleFactor=100 alias 1 unit = 1 meter, jadi koordinat
// scene ditulis apa adanya), Documents, References, Definitions
// (+PropertyTemplate), Objects (Geometry dengan
// LayerElementNormal/UV/Material[/Color] + Layer, Model
// Properties70 Lcl Translation/Rotation/Scaling, Material Phong,
// NodeAttribute+Model kamera, AnimationStack/Layer/CurveNode/
// Curve), Connections, Takes. Array besar dikompresi zlib.
// Geometri ditulis relatif centroid objek (origin Model di
// centroid + delta loc), rotasi/skala animasi mengelilingi
// centroid — sama seperti semantik track `anim`.
// Sisa partial jujur: footer FBX resmi (magic penutup) tidak
// ditulis (Blender tidak membutuhkannya), tekstur gambar /
// skinning / blendshape tidak diekspor, easing keyframe tidak
// dibawa (kurva linear antar key). Parser membaca array zlib
// dan mengonversi sumbu/unit file asing (teruji file ekspor
// Blender Y-up cm -> Z-up meter).
struct FbxNode {
    name: String,
    props: Vec<FbxProp>,
    children: Vec<FbxNode>,
}
#[derive(Clone)]
enum FbxProp {
    I32(i32), I64(i64), F64(f64), Str(String), Raw(Vec<u8>),
    F64Arr(Vec<f64>), F32Arr(Vec<f32>), I32Arr(Vec<i32>),
    I64Arr(Vec<i64>),
}

/// 1 detik dalam satuan waktu FBX (KTime).
const FBX_KTIME: f64 = 46_186_158_000.0;

// --- zlib: kompres (deflate fixed-Huffman + LZ77, ditulis dari
// nol; render::zlib_deflate tidak pub) dan inflate penuh
// (stored/fixed/dynamic) untuk parser.

fn fbx_adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

struct FbxBitWriter { out: Vec<u8>, acc: u32, nbits: u32 }
impl FbxBitWriter {
    fn bits(&mut self, value: u32, n: u32) {
        self.acc |= value << self.nbits;
        self.nbits += n;
        while self.nbits >= 8 {
            self.out.push((self.acc & 0xFF) as u8);
            self.acc >>= 8;
            self.nbits -= 8;
        }
    }
    fn huff(&mut self, code: u32, n: u32) {
        let mut rev = 0u32;
        for i in 0..n {
            if code >> i & 1 != 0 { rev |= 1 << (n - 1 - i); }
        }
        self.bits(rev, n);
    }
    fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 { self.out.push((self.acc & 0xFF) as u8); }
        self.out
    }
}

fn fbx_fixed_lit_code(sym: u32) -> (u32, u32) {
    match sym {
        0..=143 => (0x30 + sym, 8),
        144..=255 => (0x190 + (sym - 144), 9),
        256..=279 => (sym - 256, 7),
        _ => (0xC0 + (sym - 280), 8),
    }
}
const FBX_LEN_BASE: [usize; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13,
    15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258];
const FBX_LEN_EXTRA: [u32; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1,
    1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const FBX_DIST_BASE: [usize; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25,
    33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049,
    3073, 4097, 6145, 8193, 12289, 16385, 24577];
const FBX_DIST_EXTRA: [u32; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4,
    4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

fn fbx_zlib_compress(data: &[u8]) -> Vec<u8> {
    let mut w = FbxBitWriter { out: Vec::new(), acc: 0, nbits: 0 };
    w.bits(1, 1); // BFINAL
    w.bits(1, 2); // BTYPE=01 fixed Huffman
    let n = data.len();
    let hash = |i: usize| -> usize {
        let v = (data[i] as usize) << 16
            | (data[i + 1] as usize) << 8 | data[i + 2] as usize;
        (v.wrapping_mul(0x9E37_79B1) >> 17) & 0x7FFF
    };
    let mut head = vec![-1i64; 0x8000];
    let mut prev = vec![-1i64; n];
    let mut i = 0usize;
    while i < n {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if i + 3 <= n {
            let mut cand = head[hash(i)];
            let mut tries = 0;
            while cand >= 0 && tries < 8 {
                let c = cand as usize;
                let dist = i - c;
                if dist > 32768 { break; }
                let max_len = (n - i).min(258);
                let mut l = 0;
                while l < max_len && data[c + l] == data[i + l] {
                    l += 1;
                }
                if l >= 3 && l > best_len {
                    best_len = l;
                    best_dist = dist;
                }
                cand = prev[c];
                tries += 1;
            }
        }
        if best_len >= 3 {
            let li = (0..29).rev()
                .find(|&k| FBX_LEN_BASE[k] <= best_len).unwrap();
            let (code, bits) = fbx_fixed_lit_code(257 + li as u32);
            w.huff(code, bits);
            if FBX_LEN_EXTRA[li] > 0 {
                w.bits((best_len - FBX_LEN_BASE[li]) as u32,
                       FBX_LEN_EXTRA[li]);
            }
            let di = (0..30).rev()
                .find(|&k| FBX_DIST_BASE[k] <= best_dist).unwrap();
            w.huff(di as u32, 5);
            if FBX_DIST_EXTRA[di] > 0 {
                w.bits((best_dist - FBX_DIST_BASE[di]) as u32,
                       FBX_DIST_EXTRA[di]);
            }
            for j in i..(i + best_len).min(n.saturating_sub(2)) {
                let h = hash(j);
                prev[j] = head[h];
                head[h] = j as i64;
            }
            i += best_len;
        } else {
            let (code, bits) = fbx_fixed_lit_code(data[i] as u32);
            w.huff(code, bits);
            if i + 3 <= n {
                let h = hash(i);
                prev[i] = head[h];
                head[h] = i as i64;
            }
            i += 1;
        }
    }
    let (code, bits) = fbx_fixed_lit_code(256);
    w.huff(code, bits);
    let mut out = vec![0x78, 0x9C];
    out.extend_from_slice(&w.finish());
    out.extend_from_slice(&fbx_adler32(data).to_be_bytes());
    out
}

struct FbxBitReader<'a> { data: &'a [u8], pos: usize, acc: u32,
                          nbits: u32 }
impl<'a> FbxBitReader<'a> {
    fn bits(&mut self, n: u32) -> Result<u32, String> {
        while self.nbits < n {
            let b = *self.data.get(self.pos)
                .ok_or("FBX zlib: data terpotong")?;
            self.pos += 1;
            self.acc |= (b as u32) << self.nbits;
            self.nbits += 8;
        }
        let v = if n == 0 { 0 } else { self.acc & ((1u32 << n) - 1) };
        self.acc >>= n;
        self.nbits -= n;
        Ok(v)
    }
    fn align_byte(&mut self) {
        let drop = self.nbits % 8;
        self.acc >>= drop;
        self.nbits -= drop;
    }
}

/// Tabel Huffman kanonis dari panjang kode per simbol.
struct FbxHuff { counts: [u16; 16], symbols: Vec<u16> }
impl FbxHuff {
    fn new(lengths: &[u8]) -> Result<FbxHuff, String> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l > 15 { return Err("FBX zlib: kode > 15 bit".into()); }
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        // Cek over-subscribed (kecuali tabel kosong/satu simbol).
        let mut left = 1i32;
        for len in 1..16 {
            left <<= 1;
            left -= counts[len] as i32;
            if left < 0 {
                return Err("FBX zlib: tabel Huffman rusak".into());
            }
        }
        let mut offs = [0u16; 16];
        for len in 1..15 {
            offs[len + 1] = offs[len] + counts[len];
        }
        let total: usize = counts.iter().map(|&c| c as usize).sum();
        let mut symbols = vec![0u16; total];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = sym as u16;
                offs[l as usize] += 1;
            }
        }
        Ok(FbxHuff { counts, symbols })
    }
    fn decode(&self, r: &mut FbxBitReader) -> Result<u16, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= r.bits(1)? as i32;
            let count = self.counts[len] as i32;
            if code - first < count {
                return Ok(self.symbols[(index + (code - first))
                                        as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("FBX zlib: kode Huffman tidak valid".into())
    }
}

/// Inflate zlib (RFC 1950/1951): blok stored, fixed, dynamic.
fn fbx_zlib_decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    if data.len() < 6 {
        return Err("FBX zlib: terlalu pendek".into());
    }
    let cmf = data[0] as u32;
    let flg = data[1] as u32;
    if cmf & 0x0F != 8 || (cmf << 8 | flg) % 31 != 0 {
        return Err("FBX zlib: header tidak valid".into());
    }
    if flg & 0x20 != 0 {
        return Err("FBX zlib: preset dictionary tidak didukung".into());
    }
    let mut r = FbxBitReader { data: &data[2..], pos: 0, acc: 0,
                               nbits: 0 };
    let mut out: Vec<u8> = Vec::new();
    loop {
        let bfinal = r.bits(1)?;
        match r.bits(2)? {
            0 => {
                r.align_byte();
                // Sisa byte di accumulator adalah byte utuh.
                let mut raw: Vec<u8> = Vec::new();
                while r.nbits >= 8 {
                    raw.push((r.acc & 0xFF) as u8);
                    r.acc >>= 8;
                    r.nbits -= 8;
                }
                raw.extend_from_slice(&r.data[r.pos..]);
                if raw.len() < 4 {
                    return Err("FBX zlib: blok stored terpotong".into());
                }
                let len = u16::from_le_bytes([raw[0], raw[1]]) as usize;
                let nlen = u16::from_le_bytes([raw[2], raw[3]]);
                if len != (!nlen) as usize || raw.len() < 4 + len {
                    return Err("FBX zlib: blok stored rusak".into());
                }
                out.extend_from_slice(&raw[4..4 + len]);
                // Posisikan ulang reader sesudah blok ini.
                let consumed = 4 + len - (raw.len() - (r.data.len()
                                                        - r.pos));
                r.pos += consumed;
                r.acc = 0;
                r.nbits = 0;
            }
            btype @ (1 | 2) => {
                let (lit, dist) = if btype == 1 {
                    let mut ll = [0u8; 288];
                    for (i, l) in ll.iter_mut().enumerate() {
                        *l = match i {
                            0..=143 => 8,
                            144..=255 => 9,
                            256..=279 => 7,
                            _ => 8,
                        };
                    }
                    (FbxHuff::new(&ll)?, FbxHuff::new(&[5u8; 30])?)
                } else {
                    let hlit = r.bits(5)? as usize + 257;
                    let hdist = r.bits(5)? as usize + 1;
                    let hclen = r.bits(4)? as usize + 4;
                    const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9,
                        6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                    let mut clen = [0u8; 19];
                    for &idx in ORDER.iter().take(hclen) {
                        clen[idx] = r.bits(3)? as u8;
                    }
                    let chuff = FbxHuff::new(&clen)?;
                    let total = hlit + hdist;
                    let mut lengths = vec![0u8; total];
                    let mut i = 0;
                    while i < total {
                        match chuff.decode(&mut r)? {
                            sym @ 0..=15 => {
                                lengths[i] = sym as u8;
                                i += 1;
                            }
                            16 => {
                                if i == 0 {
                                    return Err("FBX zlib: repeat \
                                                tanpa awal".into());
                                }
                                let prev = lengths[i - 1];
                                let rep = 3 + r.bits(2)? as usize;
                                for _ in 0..rep {
                                    if i >= total {
                                        return Err("FBX zlib: \
                                                    panjang kode \
                                                    berlebih".into());
                                    }
                                    lengths[i] = prev;
                                    i += 1;
                                }
                            }
                            17 => {
                                let rep = 3 + r.bits(3)? as usize;
                                i = (i + rep).min(total + 1);
                                if i > total {
                                    return Err("FBX zlib: panjang \
                                                kode berlebih".into());
                                }
                            }
                            18 => {
                                let rep = 11 + r.bits(7)? as usize;
                                i += rep;
                                if i > total {
                                    return Err("FBX zlib: panjang \
                                                kode berlebih".into());
                                }
                            }
                            _ => return Err("FBX zlib: simbol \
                                             panjang kode rusak".into()),
                        }
                    }
                    if lengths[256] == 0 {
                        return Err("FBX zlib: tanpa kode akhir".into());
                    }
                    (FbxHuff::new(&lengths[..hlit])?,
                     FbxHuff::new(&lengths[hlit..])?)
                };
                loop {
                    let sym = lit.decode(&mut r)?;
                    match sym {
                        0..=255 => out.push(sym as u8),
                        256 => break,
                        257..=285 => {
                            let li = (sym - 257) as usize;
                            if li >= 29 {
                                return Err("FBX zlib: kode panjang \
                                            rusak".into());
                            }
                            let length = FBX_LEN_BASE[li]
                                + r.bits(FBX_LEN_EXTRA[li])? as usize;
                            let dsym = dist.decode(&mut r)? as usize;
                            if dsym >= 30 {
                                return Err("FBX zlib: kode jarak \
                                            rusak".into());
                            }
                            let d = FBX_DIST_BASE[dsym]
                                + r.bits(FBX_DIST_EXTRA[dsym])? as usize;
                            if d > out.len() {
                                return Err("FBX zlib: jarak melebihi \
                                            output".into());
                            }
                            let start = out.len() - d;
                            for k in 0..length {
                                let b = out[start + k];
                                out.push(b);
                            }
                        }
                        _ => return Err("FBX zlib: simbol rusak".into()),
                    }
                }
            }
            _ => return Err("FBX zlib: BTYPE reservasi".into()),
        }
        if bfinal == 1 { break; }
    }
    Ok(out)
}

// --- Penulis node/properti ---

fn fbx_array_bytes(kind: u8, count: usize, raw: &[u8],
                   out: &mut Vec<u8>) {
    out.push(kind);
    out.extend_from_slice(&(count as u32).to_le_bytes());
    // Kompresi zlib bila cukup besar dan hasilnya lebih kecil.
    if raw.len() > 64 {
        let comp = fbx_zlib_compress(raw);
        if comp.len() < raw.len() {
            out.extend_from_slice(&1u32.to_le_bytes());
            out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            out.extend_from_slice(&comp);
            return;
        }
    }
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    out.extend_from_slice(raw);
}

fn fbx_prop_bytes(p: &FbxProp, out: &mut Vec<u8>) {
    match p {
        FbxProp::I32(v) => {
            out.push(b'I');
            out.extend_from_slice(&v.to_le_bytes());
        }
        FbxProp::I64(v) => {
            out.push(b'L');
            out.extend_from_slice(&v.to_le_bytes());
        }
        FbxProp::F64(v) => {
            out.push(b'D');
            out.extend_from_slice(&v.to_le_bytes());
        }
        FbxProp::Str(s) => {
            out.push(b'S');
            out.extend_from_slice(&(s.len() as u32).to_le_bytes());
            out.extend_from_slice(s.as_bytes());
        }
        FbxProp::Raw(b) => {
            out.push(b'R');
            out.extend_from_slice(&(b.len() as u32).to_le_bytes());
            out.extend_from_slice(b);
        }
        FbxProp::F64Arr(a) => {
            let mut raw = Vec::with_capacity(a.len() * 8);
            for v in a { raw.extend_from_slice(&v.to_le_bytes()); }
            fbx_array_bytes(b'd', a.len(), &raw, out);
        }
        FbxProp::F32Arr(a) => {
            let mut raw = Vec::with_capacity(a.len() * 4);
            for v in a { raw.extend_from_slice(&v.to_le_bytes()); }
            fbx_array_bytes(b'f', a.len(), &raw, out);
        }
        FbxProp::I32Arr(a) => {
            let mut raw = Vec::with_capacity(a.len() * 4);
            for v in a { raw.extend_from_slice(&v.to_le_bytes()); }
            fbx_array_bytes(b'i', a.len(), &raw, out);
        }
        FbxProp::I64Arr(a) => {
            let mut raw = Vec::with_capacity(a.len() * 8);
            for v in a { raw.extend_from_slice(&v.to_le_bytes()); }
            fbx_array_bytes(b'l', a.len(), &raw, out);
        }
    }
}

fn fbx_node_bytes(node: &FbxNode, start: usize) -> Vec<u8> {
    let mut props = Vec::new();
    for p in &node.props { fbx_prop_bytes(p, &mut props); }
    let header = 4 + 4 + 4 + 1 + node.name.len();
    let mut children = Vec::new();
    if !node.children.is_empty() {
        let mut off = start + header + props.len();
        for c in &node.children {
            let b = fbx_node_bytes(c, off);
            off += b.len();
            children.extend_from_slice(&b);
        }
        children.extend_from_slice(&[0u8; 13]); // sentinel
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

// Pembantu bangun node ringkas.
fn fn_(name: &str, props: Vec<FbxProp>, children: Vec<FbxNode>)
    -> FbxNode {
    FbxNode { name: name.into(), props, children }
}
fn fs(s: &str) -> FbxProp { FbxProp::Str(s.into()) }
fn fi(v: i32) -> FbxProp { FbxProp::I32(v) }
fn fl(v: i64) -> FbxProp { FbxProp::I64(v) }
fn fd(v: f64) -> FbxProp { FbxProp::F64(v) }
fn leaf_i(name: &str, v: i32) -> FbxNode {
    fn_(name, vec![fi(v)], vec![])
}
fn leaf_s(name: &str, v: &str) -> FbxNode {
    fn_(name, vec![fs(v)], vec![])
}
/// Satu entri `P` di Properties70.
fn p70(name: &str, typ: &str, label: &str, flags: &str,
       vals: Vec<FbxProp>) -> FbxNode {
    let mut props = vec![fs(name), fs(typ), fs(label), fs(flags)];
    props.extend(vals);
    fn_("P", props, vec![])
}
fn p70_v3(name: &str, typ: &str, flags: &str, v: V3) -> FbxNode {
    p70(name, typ, "", flags, vec![fd(v[0]), fd(v[1]), fd(v[2])])
}
fn props70(children: Vec<FbxNode>) -> FbxNode {
    fn_("Properties70", vec![], children)
}

/// Euler derajat (konvensi R = Rz*Ry*Rx) untuk Model kamera FBX
/// yang, sesudah konversi importer Blender
/// (R_blender = R_fbx * Ry(-90°)), membuat kamera menghadap
/// `target` dari `pos` dengan up dunia `up`.
fn fbx_camera_euler_deg(pos: V3, target: V3, up: V3) -> V3 {
    let fwd = norm(sub(target, pos));
    let fwd = if len(fwd) == 0.0 { [0.0, 1.0, 0.0] } else { fwd };
    let mut right = norm(cross(fwd, up));
    if len(right) == 0.0 {
        right = norm(cross(fwd, [0.0, 1.0, 0.0]));
    }
    let true_up = cross(right, fwd);
    // R_blender kolom = (right, true_up, -fwd);
    // R_fbx = R_blender * Ry(90°): kolom Ry90 = (0,0,-1),(0,1,0),
    // (1,0,0) sehingga kolom R_fbx = (-z_bl, y_bl, x_bl).
    let cols = [scale(fwd, 1.0), true_up, right];
    // cols[0] = -(-fwd) = fwd. Matriks baris:
    let r = [[cols[0][0], cols[1][0], cols[2][0]],
             [cols[0][1], cols[1][1], cols[2][1]],
             [cols[0][2], cols[1][2], cols[2][2]]];
    let y = (-r[2][0]).clamp(-1.0, 1.0).asin();
    let (x, z) = if y.cos().abs() > 1e-9 {
        (r[2][1].atan2(r[2][2]), r[1][0].atan2(r[0][0]))
    } else {
        (r[1][2].atan2(r[1][1]), 0.0)
    };
    [x.to_degrees(), y.to_degrees(), z.to_degrees()]
}

/// Focal length mm dari fov vertikal derajat (sensor 24 mm).
fn fbx_focal_mm(fov_deg: f64) -> f64 {
    12.0 / (fov_deg.clamp(1.0, 179.0).to_radians() / 2.0).tan()
}

fn fbx_layer_element(kind: &str, name: &str, mapping: &str,
                     extra: Vec<FbxNode>) -> FbxNode {
    let mut children = vec![
        leaf_i("Version", 101),
        leaf_s("Name", name),
        leaf_s("MappingInformationType", mapping),
        leaf_s("ReferenceInformationType", "IndexToDirect"),
    ];
    children.extend(extra);
    fn_(kind, vec![fi(0)], children)
}

fn fbx_anim_curve(id: i64, times: &[i64], vals: &[f64]) -> FbxNode {
    fn_("AnimationCurve",
        vec![fl(id), fs("\0\u{1}AnimCurve"), fs("")],
        vec![
            fn_("Default", vec![fd(vals.first().copied()
                                    .unwrap_or(0.0))], vec![]),
            leaf_i("KeyVer", 4008),
            fn_("KeyTime", vec![FbxProp::I64Arr(times.to_vec())],
                vec![]),
            fn_("KeyValueFloat",
                vec![FbxProp::F32Arr(vals.iter()
                                      .map(|v| *v as f32).collect())],
                vec![]),
            fn_("KeyAttrFlags", vec![FbxProp::I32Arr(vec![24836])],
                vec![]),
            fn_("KeyAttrDataFloat",
                vec![FbxProp::F32Arr(vec![0.0; 4])], vec![]),
            fn_("KeyAttrRefCount",
                vec![FbxProp::I32Arr(vec![times.len() as i32])],
                vec![]),
        ])
}

fn fbx_anim_curve_node(id: i64, name: &str,
                       defaults: &[(&str, f64)]) -> FbxNode {
    fn_("AnimationCurveNode",
        vec![fl(id), fs(&format!("{}\0\u{1}AnimCurveNode", name)),
             fs("")],
        vec![props70(defaults.iter().map(|(axis, v)|
            p70(&format!("d|{}", axis), "Number", "", "A",
                vec![fd(*v)])).collect())])
}

/// Export FBX binary 7400 lengkap (lihat catatan di atas):
/// mesh + material Phong (warna/roughness/metallic/emission),
/// kamera, animasi loc/rot/scale objek + loc/look/fov kamera.
/// Teruji bisa diimpor Blender 4.5.17.
pub fn to_fbx_binary(scene: &Scene) -> Vec<u8> {
    let fps = scene.anim.fps.max(1.0);
    let frame_start = scene.anim.frame_start;
    let ktime = |frame: f64| -> i64 {
        ((frame - frame_start) / fps * FBX_KTIME).round() as i64
    };
    let mut objects: Vec<FbxNode> = Vec::new();
    let mut conns: Vec<FbxNode> = Vec::new();
    let conn_oo = |a: i64, b: i64| fn_("C", vec![fs("OO"), fl(a),
                                                   fl(b)], vec![]);
    let conn_op = |a: i64, b: i64, prop: &str|
        fn_("C", vec![fs("OP"), fl(a), fl(b), fs(prop)], vec![]);

    // --- Kamera (NodeAttribute + Model) ---
    let cam_attr_id = 1_000_000i64;
    let cam_model_id = 1_000_002i64;
    let cam = &scene.camera;
    let focal = fbx_focal_mm(cam.fov_deg);
    let fov_x = 2.0 * (18.0 / focal).atan().to_degrees();
    let cam_euler = fbx_camera_euler_deg(cam.position, cam.target,
                                         cam.up);
    let look_dir = norm(sub(cam.target, cam.position));
    objects.push(fn_("NodeAttribute",
        vec![fl(cam_attr_id), fs("Camera\0\u{1}NodeAttribute"),
             fs("Camera")],
        vec![
            props70(vec![
                p70_v3("Color", "ColorRGB", "", [0.8, 0.8, 0.8]),
                p70_v3("Position", "Vector", "A", cam.position),
                p70_v3("UpVector", "Vector", "A", cam.up),
                p70_v3("InterestPosition", "Vector", "A", cam.target),
                p70("FieldOfView", "FieldOfView", "", "A",
                    vec![fd(cam.fov_deg)]),
                p70("FieldOfViewX", "FieldOfViewX", "", "A",
                    vec![fd(fov_x)]),
                p70("FieldOfViewY", "FieldOfViewY", "", "A",
                    vec![fd(cam.fov_deg)]),
                p70("FocalLength", "Number", "", "A", vec![fd(focal)]),
                p70("ApertureMode", "enum", "", "", vec![fi(3)]),
                p70("GateFit", "enum", "", "", vec![fi(2)]),
                p70("AspectRatioMode", "enum", "", "", vec![fi(2)]),
                p70("AspectWidth", "double", "Number", "",
                    vec![fd(1920.0)]),
                p70("AspectHeight", "double", "Number", "",
                    vec![fd(1080.0)]),
                p70("FilmWidth", "double", "Number", "",
                    vec![fd(1.4173228346456692)]),
                p70("FilmHeight", "double", "Number", "",
                    vec![fd(0.9448818897637795)]),
                p70("FilmAspectRatio", "double", "Number", "",
                    vec![fd(1.5)]),
                p70("NearPlane", "double", "Number", "",
                    vec![fd(0.1)]),
                p70("FarPlane", "double", "Number", "",
                    vec![fd(1000.0)]),
            ]),
            leaf_s("TypeFlags", "Camera"),
            leaf_i("GeometryVersion", 124),
            fn_("Position", vec![fd(cam.position[0]),
                                 fd(cam.position[1]),
                                 fd(cam.position[2])], vec![]),
            fn_("Up", vec![fd(cam.up[0]), fd(cam.up[1]),
                           fd(cam.up[2])], vec![]),
            fn_("LookAt", vec![fd(look_dir[0]), fd(look_dir[1]),
                               fd(look_dir[2])], vec![]),
            leaf_i("ShowInfoOnMoving", 1),
            leaf_i("ShowAudio", 0),
            fn_("AudioColor", vec![fd(0.0), fd(1.0), fd(0.0)],
                vec![]),
            fn_("CameraOrthoZoom", vec![fd(1.0)], vec![]),
        ]));
    objects.push(fn_("Model",
        vec![fl(cam_model_id), fs("Camera\0\u{1}Model"),
             fs("Camera")],
        vec![
            leaf_i("Version", 232),
            props70(vec![
                p70_v3("Lcl Translation", "Lcl Translation", "A",
                       cam.position),
                p70_v3("Lcl Rotation", "Lcl Rotation", "A", cam_euler),
                p70_v3("Lcl Scaling", "Lcl Scaling", "A",
                       [1.0, 1.0, 1.0]),
                p70("DefaultAttributeIndex", "int", "Integer", "",
                    vec![fi(0)]),
                p70("InheritType", "enum", "", "", vec![fi(1)]),
            ]),
            leaf_i("MultiLayer", 0),
            leaf_i("MultiTake", 0),
            leaf_i("Shading", 1),
            leaf_s("Culling", "CullingOff"),
        ]));
    conns.push(conn_oo(cam_model_id, 0));
    conns.push(conn_oo(cam_attr_id, cam_model_id));

    // --- Objek mesh + material + model ---
    // (nama, model_id, pivot) untuk animasi.
    let mut model_ids: Vec<(String, i64, V3)> = Vec::new();
    for (i, o) in scene.objects.iter().enumerate() {
        let gid = 1000 + i as i64 * 10;
        let pivot = o.mesh.centroid();
        model_ids.push((o.name.clone(), gid + 2, pivot));
        let verts: Vec<f64> = o.mesh.vertices.iter()
            .flat_map(|v| sub(*v, pivot).into_iter()).collect();
        let mut polys: Vec<i32> = Vec::new();
        let mut normals: Vec<f64> = Vec::new();
        let mut normals_index: Vec<i32> = Vec::new();
        let mut uv_index: Vec<i32> = Vec::new();
        for f in &o.mesh.faces {
            let n = o.mesh.face_normal(*f);
            let ni = (normals.len() / 3) as i32;
            normals.extend_from_slice(&n);
            for (j, &idx) in f.iter().enumerate() {
                polys.push(if j < 2 { idx as i32 }
                           else { -(idx as i32) - 1 });
                normals_index.push(ni);
                uv_index.push(idx as i32);
            }
        }
        // UV: pakai UV mesh bila ada; selain itu planar XY
        // ternormalisasi bbox supaya LayerElementUV selalu ada.
        let uvs: Vec<f64> = if o.mesh.uvs.len()
            == o.mesh.vertices.len() && !o.mesh.uvs.is_empty() {
            o.mesh.uvs.iter().flat_map(|u| u.iter().copied()).collect()
        } else {
            let (lo, hi) = o.mesh.bbox();
            let span = [ (hi[0] - lo[0]).max(1e-9),
                         (hi[1] - lo[1]).max(1e-9) ];
            o.mesh.vertices.iter().flat_map(|v| [
                (v[0] - lo[0]) / span[0],
                (v[1] - lo[1]) / span[1],
            ]).collect()
        };
        let mut geo_children = vec![
            props70(vec![]),
            leaf_i("GeometryVersion", 124),
            fn_("Vertices", vec![FbxProp::F64Arr(verts)], vec![]),
            fn_("PolygonVertexIndex",
                vec![FbxProp::I32Arr(polys)], vec![]),
            fbx_layer_element("LayerElementNormal", "",
                "ByPolygonVertex",
                vec![
                    fn_("Normals",
                        vec![FbxProp::F32Arr(normals.iter()
                            .map(|v| *v as f32).collect())], vec![]),
                    fn_("NormalsIndex",
                        vec![FbxProp::I32Arr(normals_index)], vec![]),
                ]),
            fbx_layer_element("LayerElementUV", "UVMap",
                "ByPolygonVertex",
                vec![
                    fn_("UV",
                        vec![FbxProp::F32Arr(uvs.iter()
                            .map(|v| *v as f32).collect())], vec![]),
                    fn_("UVIndex", vec![FbxProp::I32Arr(uv_index)],
                        vec![]),
                ]),
            fbx_layer_element("LayerElementMaterial", "", "AllSame",
                vec![fn_("Materials",
                         vec![FbxProp::I32Arr(vec![0])], vec![])]),
        ];
        let mut layer_types = vec!["LayerElementNormal",
                                   "LayerElementUV",
                                   "LayerElementMaterial"];
        // Warna per vertex (paint) bila ada.
        if o.mesh.vertex_colors.len() == o.mesh.vertices.len()
            && !o.mesh.vertex_colors.is_empty() {
            let colors: Vec<f64> = o.mesh.vertex_colors.iter()
                .flat_map(|c| [c[0], c[1], c[2], 1.0]).collect();
            let color_index: Vec<i32> = o.mesh.faces.iter()
                .flat_map(|f| f.iter().map(|&idx| idx as i32))
                .collect();
            geo_children.push(fbx_layer_element(
                "LayerElementColor", "Color", "ByPolygonVertex",
                vec![
                    fn_("Colors",
                        vec![FbxProp::F32Arr(colors.iter()
                            .map(|v| *v as f32).collect())], vec![]),
                    fn_("ColorIndex",
                        vec![FbxProp::I32Arr(color_index)], vec![]),
                ]));
            layer_types.push("LayerElementColor");
        }
        let mut layer_children = vec![leaf_i("Version", 100)];
        for t in layer_types {
            layer_children.push(fn_("LayerElement", vec![], vec![
                leaf_s("Type", t),
                leaf_i("TypedIndex", 0),
            ]));
        }
        geo_children.push(fn_("Layer", vec![fi(0)], layer_children));
        objects.push(fn_("Geometry",
            vec![fl(gid),
                 fs(&format!("{}\0\u{1}Geometry", o.name)),
                 fs("Mesh")],
            geo_children));

        // Material Phong: Shininess=(1-roughness)^2*100 dan
        // ReflectionFactor=metallic adalah pemetaan yang dipakai
        // importer Blender (teruji bolak-balik).
        let rough = o.roughness.clamp(0.0, 1.0);
        let shininess = (1.0 - rough) * (1.0 - rough) * 100.0;
        let has_emission = o.emission.iter().any(|v| *v > 0.0);
        objects.push(fn_("Material",
            vec![fl(gid + 1),
                 fs(&format!("{}_material\0\u{1}Material", o.name)),
                 fs("")],
            vec![
                leaf_i("Version", 102),
                leaf_s("ShadingModel", "Phong"),
                leaf_i("MultiLayer", 0),
                props70(vec![
                    p70_v3("DiffuseColor", "Color", "A", o.color),
                    p70("DiffuseFactor", "Number", "", "A",
                        vec![fd(1.0)]),
                    p70_v3("EmissiveColor", "Color", "A",
                           if has_emission { o.emission }
                           else { [1.0, 1.0, 1.0] }),
                    p70("EmissiveFactor", "Number", "", "A",
                        vec![fd(if has_emission { 1.0 } else { 0.0 })]),
                    p70_v3("AmbientColor", "Color", "A", [0.0; 3]),
                    p70("AmbientFactor", "Number", "", "A",
                        vec![fd(0.0)]),
                    p70_v3("SpecularColor", "Color", "A", o.color),
                    p70("SpecularFactor", "Number", "", "A",
                        vec![fd(0.25)]),
                    p70("Shininess", "Number", "", "A",
                        vec![fd(shininess)]),
                    p70("ShininessExponent", "Number", "", "A",
                        vec![fd(shininess)]),
                    p70_v3("ReflectionColor", "Color", "A", o.color),
                    p70("ReflectionFactor", "Number", "", "A",
                        vec![fd(o.metallic.clamp(0.0, 1.0))]),
                    p70("TransparencyFactor", "Number", "", "A",
                        vec![fd(0.0)]),
                    p70("Opacity", "Number", "", "A", vec![fd(1.0)]),
                ]),
            ]));

        // Model: transform statis = nilai track pada frame_start
        // (atau rest), flag "A+" bila kanal itu beranimasi.
        let sample = |channel: &str, default: V3| -> (V3, bool) {
            match scene.anim.track(&o.name, channel) {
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
        let (loc0, anim_loc) = sample("loc", [0.0; 3]);
        let (rot0, anim_rot) = sample("rot", [0.0; 3]);
        let (scl0, anim_scl) = sample("scale", [1.0; 3]);
        let flag = |animated: bool| if animated { "A+" } else { "A" };
        objects.push(fn_("Model",
            vec![fl(gid + 2),
                 fs(&format!("{}\0\u{1}Model", o.name)),
                 fs("Mesh")],
            vec![
                leaf_i("Version", 232),
                props70(vec![
                    p70_v3("Lcl Translation", "Lcl Translation",
                           flag(anim_loc), add(pivot, loc0)),
                    p70_v3("Lcl Rotation", "Lcl Rotation",
                           flag(anim_rot), rot0),
                    p70_v3("Lcl Scaling", "Lcl Scaling",
                           flag(anim_scl), scl0),
                    p70("DefaultAttributeIndex", "int", "Integer",
                        "", vec![fi(0)]),
                    p70("InheritType", "enum", "", "", vec![fi(1)]),
                ]),
                leaf_i("MultiLayer", 0),
                leaf_i("MultiTake", 0),
                leaf_i("Shading", 1),
                leaf_s("Culling", "CullingOff"),
            ]));
        conns.push(conn_oo(gid + 2, 0));
        conns.push(conn_oo(gid, gid + 2));
        conns.push(conn_oo(gid + 1, gid + 2));
    }

    // --- Animasi ---
    // Kumpulkan kanal: (target model id, nama node, properti,
    // deret per sumbu [(frame, nilai)]).
    struct FbxChannel {
        target: i64,
        node_name: &'static str,
        prop: &'static str,
        axes: [Vec<(f64, f64)>; 3],
    }
    let mut channels: Vec<FbxChannel> = Vec::new();
    let mut last_frame = scene.anim.frame_end;
    for (name, model_id, pivot) in &model_ids {
        for (channel, node_name, prop, default) in [
            ("loc", "T", "Lcl Translation", [0.0; 3]),
            ("rot", "R", "Lcl Rotation", [0.0; 3]),
            ("scale", "S", "Lcl Scaling", [1.0; 3]),
        ] {
            let Some(track) = scene.anim.track(name, channel)
            else { continue };
            if track.keys.is_empty() { continue; }
            let mut axes: [Vec<(f64, f64)>; 3] =
                [Vec::new(), Vec::new(), Vec::new()];
            for k in &track.keys {
                last_frame = last_frame.max(k.frame);
                for axis in 0..3 {
                    let mut v = k.values.get(axis).copied()
                        .unwrap_or(default[axis]);
                    if channel == "loc" { v += pivot[axis]; }
                    axes[axis].push((k.frame, v));
                }
            }
            channels.push(FbxChannel { target: *model_id,
                                       node_name, prop, axes });
        }
    }
    // Kamera: loc/look -> Translation + Rotation (Euler per key
    // gabungan), fov -> FocalLength pada NodeAttribute.
    let cam_loc = scene.anim.track("camera", "loc")
        .filter(|t| !t.keys.is_empty());
    let cam_look = scene.anim.track("camera", "look")
        .filter(|t| !t.keys.is_empty());
    if cam_loc.is_some() || cam_look.is_some() {
        let mut frames: Vec<f64> = Vec::new();
        for t in [cam_loc, cam_look].into_iter().flatten() {
            for k in &t.keys {
                last_frame = last_frame.max(k.frame);
                if !frames.iter().any(|f| (f - k.frame).abs() < 1e-9)
                {
                    frames.push(k.frame);
                }
            }
        }
        frames.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut t_axes: [Vec<(f64, f64)>; 3] =
            [Vec::new(), Vec::new(), Vec::new()];
        let mut r_axes: [Vec<(f64, f64)>; 3] =
            [Vec::new(), Vec::new(), Vec::new()];
        for &frame in &frames {
            let pos = cam_loc
                .and_then(|t| t.sample(frame))
                .map(|v| [v.first().copied().unwrap_or(cam.position[0]),
                          v.get(1).copied().unwrap_or(cam.position[1]),
                          v.get(2).copied().unwrap_or(cam.position[2])])
                .unwrap_or(cam.position);
            let target = cam_look
                .and_then(|t| t.sample(frame))
                .map(|v| [v.first().copied().unwrap_or(cam.target[0]),
                          v.get(1).copied().unwrap_or(cam.target[1]),
                          v.get(2).copied().unwrap_or(cam.target[2])])
                .unwrap_or(cam.target);
            let euler = fbx_camera_euler_deg(pos, target, cam.up);
            for axis in 0..3 {
                t_axes[axis].push((frame, pos[axis]));
                r_axes[axis].push((frame, euler[axis]));
            }
        }
        channels.push(FbxChannel { target: cam_model_id,
                                   node_name: "T",
                                   prop: "Lcl Translation",
                                   axes: t_axes });
        channels.push(FbxChannel { target: cam_model_id,
                                   node_name: "R",
                                   prop: "Lcl Rotation",
                                   axes: r_axes });
    }
    let cam_fov = scene.anim.track("camera", "fov")
        .filter(|t| !t.keys.is_empty());
    let duration_kt = ktime(last_frame).max(0);
    let mut n_curve_nodes = 0i32;
    let mut n_curves = 0i32;
    if !channels.is_empty() || cam_fov.is_some() {
        let stack_id = 2_000_000i64;
        let layer_id = 2_000_001i64;
        objects.push(fn_("AnimationStack",
            vec![fl(stack_id), fs("Take 001\0\u{1}AnimStack"),
                 fs("")],
            vec![props70(vec![
                p70("LocalStart", "KTime", "Time", "", vec![fl(0)]),
                p70("LocalStop", "KTime", "Time", "",
                    vec![fl(duration_kt)]),
                p70("ReferenceStart", "KTime", "Time", "",
                    vec![fl(0)]),
                p70("ReferenceStop", "KTime", "Time", "",
                    vec![fl(duration_kt)]),
            ])]));
        objects.push(fn_("AnimationLayer",
            vec![fl(layer_id), fs("BaseLayer\0\u{1}AnimLayer"),
                 fs("")],
            vec![]));
        conns.push(conn_oo(layer_id, stack_id));
        let mut next_id = 2_000_010i64;
        for ch in &channels {
            let node_id = next_id;
            next_id += 1;
            n_curve_nodes += 1;
            let defaults: Vec<(&str, f64)> = ["X", "Y", "Z"].iter()
                .zip(ch.axes.iter())
                .map(|(axis, series)|
                    (*axis, series.first().map(|s| s.1)
                        .unwrap_or(0.0)))
                .collect();
            objects.push(fbx_anim_curve_node(node_id, ch.node_name,
                                             &defaults));
            conns.push(conn_oo(node_id, layer_id));
            conns.push(conn_op(node_id, ch.target, ch.prop));
            for (axis, series) in ch.axes.iter().enumerate() {
                let curve_id = next_id;
                next_id += 1;
                n_curves += 1;
                let times: Vec<i64> =
                    series.iter().map(|s| ktime(s.0)).collect();
                let vals: Vec<f64> =
                    series.iter().map(|s| s.1).collect();
                objects.push(fbx_anim_curve(curve_id, &times, &vals));
                conns.push(conn_op(curve_id, node_id,
                                   ["d|X", "d|Y", "d|Z"][axis]));
            }
        }
        if let Some(track) = cam_fov {
            let node_id = next_id;
            next_id += 1;
            n_curve_nodes += 1;
            let first_focal = track.keys.first()
                .map(|k| fbx_focal_mm(k.values.first().copied()
                                      .unwrap_or(cam.fov_deg)))
                .unwrap_or(focal);
            objects.push(fbx_anim_curve_node(
                node_id, "FocalLength",
                &[("FocalLength", first_focal)]));
            conns.push(conn_oo(node_id, layer_id));
            conns.push(conn_op(node_id, cam_attr_id, "FocalLength"));
            let curve_id = next_id;
            n_curves += 1;
            let times: Vec<i64> =
                track.keys.iter().map(|k| ktime(k.frame)).collect();
            let vals: Vec<f64> = track.keys.iter()
                .map(|k| fbx_focal_mm(k.values.first().copied()
                                      .unwrap_or(cam.fov_deg)))
                .collect();
            objects.push(fbx_anim_curve(curve_id, &times, &vals));
            conns.push(conn_op(curve_id, node_id, "d|FocalLength"));
        }
    }

    // --- Definitions ---
    let n_obj = scene.objects.len() as i32;
    let obj_type = |name: &str, count: i32,
                    template: Option<(&str, Vec<FbxNode>)>| {
        let mut children = vec![leaf_i("Count", count)];
        if let Some((tname, tprops)) = template {
            children.push(fn_("PropertyTemplate", vec![fs(tname)],
                              vec![props70(tprops)]));
        }
        fn_("ObjectType", vec![fs(name)], children)
    };
    let mut def_types = vec![
        obj_type("GlobalSettings", 1, None),
        obj_type("NodeAttribute", 1, Some(("FbxCamera", vec![
            p70_v3("Color", "ColorRGB", "", [0.8, 0.8, 0.8]),
            p70_v3("Position", "Vector", "A", [0.0, 0.0, 0.0]),
            p70_v3("UpVector", "Vector", "A", [0.0, 1.0, 0.0]),
            p70_v3("InterestPosition", "Vector", "A", [0.0; 3]),
            p70("FieldOfView", "FieldOfView", "", "A",
                vec![fd(40.0)]),
            p70("FocalLength", "Number", "", "A", vec![fd(34.89)]),
        ]))),
        obj_type("Geometry", n_obj, Some(("FbxMesh", vec![
            p70_v3("Color", "ColorRGB", "", [0.8, 0.8, 0.8]),
            p70("Primary Visibility", "bool", "", "", vec![fi(1)]),
            p70("Casts Shadows", "bool", "", "", vec![fi(1)]),
            p70("Receive Shadows", "bool", "", "", vec![fi(1)]),
        ]))),
        obj_type("Model", n_obj + 1, Some(("FbxNode", vec![
            p70("RotationOrder", "enum", "", "", vec![fi(0)]),
            p70("InheritType", "enum", "", "", vec![fi(0)]),
            p70_v3("Lcl Translation", "Lcl Translation", "A",
                   [0.0; 3]),
            p70_v3("Lcl Rotation", "Lcl Rotation", "A", [0.0; 3]),
            p70_v3("Lcl Scaling", "Lcl Scaling", "A", [1.0; 3]),
            p70("Visibility", "Visibility", "", "A", vec![fd(1.0)]),
            p70("DefaultAttributeIndex", "int", "Integer", "",
                vec![fi(-1)]),
        ]))),
        obj_type("Material", n_obj, Some(("FbxSurfacePhong", vec![
            p70("ShadingModel", "KString", "", "", vec![fs("Phong")]),
            p70("MultiLayer", "bool", "", "", vec![fi(0)]),
            p70_v3("DiffuseColor", "Color", "A", [0.8, 0.8, 0.8]),
            p70("DiffuseFactor", "Number", "", "A", vec![fd(1.0)]),
            p70_v3("EmissiveColor", "Color", "A", [0.0; 3]),
            p70("EmissiveFactor", "Number", "", "A", vec![fd(1.0)]),
            p70_v3("AmbientColor", "Color", "A", [0.2, 0.2, 0.2]),
            p70_v3("SpecularColor", "Color", "A", [0.2, 0.2, 0.2]),
            p70("Shininess", "Number", "", "A", vec![fd(20.0)]),
        ]))),
    ];
    if n_curves > 0 {
        def_types.push(obj_type("AnimationStack", 1,
            Some(("FbxAnimStack", vec![
                p70("LocalStart", "KTime", "Time", "", vec![fl(0)]),
                p70("LocalStop", "KTime", "Time", "", vec![fl(0)]),
                p70("ReferenceStart", "KTime", "Time", "",
                    vec![fl(0)]),
                p70("ReferenceStop", "KTime", "Time", "",
                    vec![fl(0)]),
            ]))));
        def_types.push(obj_type("AnimationLayer", 1,
            Some(("FbxAnimLayer", vec![
                p70("Weight", "Number", "", "A", vec![fd(100.0)]),
                p70("Mute", "bool", "", "", vec![fi(0)]),
                p70("Solo", "bool", "", "", vec![fi(0)]),
            ]))));
        def_types.push(obj_type("AnimationCurveNode", n_curve_nodes,
            Some(("FbxAnimCurveNode", vec![
                p70("d", "Compound", "", "", vec![]),
            ]))));
        def_types.push(obj_type("AnimationCurve", n_curves, None));
    }
    let n_def_types = def_types.len() as i32;
    let mut definitions_children =
        vec![leaf_i("Version", 100), leaf_i("Count", n_def_types)];
    definitions_children.extend(def_types);

    // --- Root ---
    let creator = "sculpta replika (Rust) - FBX 7400";
    let roots = vec![
        fn_("FBXHeaderExtension", vec![], vec![
            leaf_i("FBXHeaderVersion", 1003),
            leaf_i("FBXVersion", 7400),
            leaf_i("EncryptionType", 0),
            fn_("CreationTimeStamp", vec![], vec![
                leaf_i("Version", 1000),
                leaf_i("Year", 2026),
                leaf_i("Month", 1),
                leaf_i("Day", 1),
                leaf_i("Hour", 0),
                leaf_i("Minute", 0),
                leaf_i("Second", 0),
                leaf_i("Millisecond", 0),
            ]),
            leaf_s("Creator", creator),
            fn_("SceneInfo",
                vec![fs("GlobalInfo\0\u{1}SceneInfo"), fs("UserData")],
                vec![
                    leaf_s("Type", "UserData"),
                    leaf_i("Version", 100),
                    fn_("MetaData", vec![], vec![
                        leaf_i("Version", 100),
                        leaf_s("Title", ""),
                        leaf_s("Subject", ""),
                        leaf_s("Author", ""),
                        leaf_s("Keywords", ""),
                        leaf_s("Revision", ""),
                        leaf_s("Comment", ""),
                    ]),
                    props70(vec![
                        p70("DocumentUrl", "KString", "Url", "",
                            vec![fs("/scene.fbx")]),
                        p70("SrcDocumentUrl", "KString", "Url", "",
                            vec![fs("/scene.fbx")]),
                        p70("Original", "Compound", "", "", vec![]),
                        p70("Original|ApplicationVendor", "KString",
                            "", "", vec![fs("sculpta")]),
                        p70("Original|ApplicationName", "KString", "",
                            "", vec![fs("sculpta replika")]),
                        p70("Original|ApplicationVersion", "KString",
                            "", "", vec![fs("1.0")]),
                        p70("Original|DateTime_GMT", "DateTime", "",
                            "",
                            vec![fs("01/01/1970 00:00:00.000")]),
                        p70("Original|FileName", "KString", "", "",
                            vec![fs("/scene.fbx")]),
                        p70("LastSaved", "Compound", "", "", vec![]),
                        p70("LastSaved|ApplicationVendor", "KString",
                            "", "", vec![fs("sculpta")]),
                        p70("LastSaved|ApplicationName", "KString",
                            "", "", vec![fs("sculpta replika")]),
                        p70("LastSaved|ApplicationVersion", "KString",
                            "", "", vec![fs("1.0")]),
                        p70("LastSaved|DateTime_GMT", "DateTime", "",
                            "",
                            vec![fs("01/01/1970 00:00:00.000")]),
                        p70("Original|ApplicationNativeFile",
                            "KString", "", "", vec![fs("")]),
                    ]),
                ]),
        ]),
        fn_("FileId",
            vec![FbxProp::Raw(vec![0x73, 0x63, 0x75, 0x6C, 0x70,
                                   0x74, 0x61, 0x2D, 0x66, 0x62,
                                   0x78, 0x2D, 0x37, 0x34, 0x30,
                                   0x30])],
            vec![]),
        leaf_s("CreationTime", "1970-01-01 10:00:00:000"),
        leaf_s("Creator", creator),
        fn_("GlobalSettings", vec![], vec![
            leaf_i("Version", 1000),
            props70(vec![
                // Z-up, -Y depan, X kanan (seperti scene kita).
                p70("UpAxis", "int", "Integer", "", vec![fi(2)]),
                p70("UpAxisSign", "int", "Integer", "", vec![fi(1)]),
                p70("FrontAxis", "int", "Integer", "", vec![fi(1)]),
                p70("FrontAxisSign", "int", "Integer", "",
                    vec![fi(-1)]),
                p70("CoordAxis", "int", "Integer", "", vec![fi(0)]),
                p70("CoordAxisSign", "int", "Integer", "",
                    vec![fi(1)]),
                p70("OriginalUpAxis", "int", "Integer", "",
                    vec![fi(-1)]),
                p70("OriginalUpAxisSign", "int", "Integer", "",
                    vec![fi(1)]),
                // 1 unit FBX = 100 cm = 1 meter.
                p70("UnitScaleFactor", "double", "Number", "",
                    vec![fd(100.0)]),
                p70("OriginalUnitScaleFactor", "double", "Number",
                    "", vec![fd(100.0)]),
                p70_v3("AmbientColor", "ColorRGB", "", [0.0; 3]),
                p70("DefaultCamera", "KString", "", "",
                    vec![fs("Producer Perspective")]),
                p70("TimeMode", "enum", "", "", vec![fi(11)]),
                p70("TimeSpanStart", "KTime", "Time", "",
                    vec![fl(0)]),
                p70("TimeSpanStop", "KTime", "Time", "",
                    vec![fl(duration_kt)]),
                p70("CustomFrameRate", "double", "Number", "",
                    vec![fd(fps)]),
            ]),
        ]),
        fn_("Documents", vec![], vec![
            leaf_i("Count", 1),
            fn_("Document",
                vec![fl(500_000), fs("Scene"), fs("Scene")],
                vec![
                    props70(vec![
                        p70("SourceObject", "object", "", "",
                            vec![]),
                        p70("ActiveAnimStackName", "KString", "",
                            "", vec![fs("")]),
                    ]),
                    fn_("RootNode", vec![fl(0)], vec![]),
                ]),
        ]),
        fn_("References", vec![], vec![]),
        fn_("Definitions", vec![], definitions_children),
        fn_("Objects", vec![], objects),
        fn_("Connections", vec![], conns),
        fn_("Takes", vec![], vec![leaf_s("Current", "")]),
    ];
    let mut out = b"Kaydara FBX Binary  \x00\x1a\x00".to_vec();
    out.extend_from_slice(&7400u32.to_le_bytes());
    for node in &roots {
        let start = out.len();
        out.extend_from_slice(&fbx_node_bytes(node, start));
    }
    out.extend_from_slice(&[0u8; 13]);
    while out.len() % 16 != 0 { out.push(0); }
    out
}

struct FbxReader<'a> { data: &'a [u8], pos: usize }
impl<'a> FbxReader<'a> {
    fn u32(&mut self) -> Result<u32, String> {
        let b = self.data.get(self.pos..self.pos + 4)
            .ok_or("FBX binary terpotong")?;
        self.pos += 4;
        Ok(u32::from_le_bytes(b.try_into().unwrap()))
    }
    fn prop(&mut self) -> Result<FbxProp, String> {
        let kind = *self.data.get(self.pos)
            .ok_or("FBX binary terpotong")?;
        self.pos += 1;
        Ok(match kind {
            b'Y' => { let b = self.data.get(self.pos..self.pos + 2)
                          .ok_or("FBX terpotong")?;
                      self.pos += 2;
                      FbxProp::I64(i16::from_le_bytes(
                          b.try_into().unwrap()) as i64) }
            b'C' => { let b = *self.data.get(self.pos)
                          .ok_or("FBX terpotong")?;
                      self.pos += 1;
                      FbxProp::I64(b as i64) }
            b'I' => FbxProp::I64(self.u32()? as i32 as i64),
            b'L' => { let b = self.data.get(self.pos..self.pos + 8)
                          .ok_or("FBX terpotong")?;
                      self.pos += 8;
                      FbxProp::I64(i64::from_le_bytes(
                          b.try_into().unwrap())) }
            b'F' => { let b = self.data.get(self.pos..self.pos + 4)
                          .ok_or("FBX terpotong")?;
                      self.pos += 4;
                      FbxProp::F64(f32::from_le_bytes(
                          b.try_into().unwrap()) as f64) }
            b'D' => { let b = self.data.get(self.pos..self.pos + 8)
                          .ok_or("FBX terpotong")?;
                      self.pos += 8;
                      FbxProp::F64(f64::from_le_bytes(
                          b.try_into().unwrap())) }
            b'S' | b'R' => {
                let n = self.u32()? as usize;
                let b = self.data.get(self.pos..self.pos + n)
                    .ok_or("FBX terpotong")?;
                self.pos += n;
                if kind == b'R' {
                    FbxProp::Raw(b.to_vec())
                } else {
                    FbxProp::Str(String::from_utf8_lossy(b)
                                 .into_owned())
                }
            }
            b'd' | b'f' | b'i' | b'l' | b'b' | b'c' => {
                let n = self.u32()? as usize;
                let enc = self.u32()?;
                let clen = self.u32()? as usize;
                let raw_stored = self.data
                    .get(self.pos..self.pos + clen)
                    .ok_or("FBX terpotong")?;
                self.pos += clen;
                let raw: Vec<u8> = if enc == 1 {
                    fbx_zlib_decompress(raw_stored)?
                } else if enc == 0 {
                    raw_stored.to_vec()
                } else {
                    return Err(format!(
                        "FBX binary: encoding array {} tidak dikenal",
                        enc));
                };
                let elem = match kind {
                    b'd' | b'l' => 8,
                    b'f' | b'i' => 4,
                    _ => 1,
                };
                if raw.len() < n * elem {
                    return Err("FBX binary: array lebih pendek dari \
                                jumlah elemen".into());
                }
                match kind {
                    b'd' => FbxProp::F64Arr((0..n).map(|i|
                        f64::from_le_bytes(raw[i * 8..i * 8 + 8]
                            .try_into().unwrap())).collect()),
                    b'f' => FbxProp::F32Arr((0..n).map(|i|
                        f32::from_le_bytes(raw[i * 4..i * 4 + 4]
                            .try_into().unwrap())).collect()),
                    b'l' => FbxProp::I64Arr((0..n).map(|i|
                        i64::from_le_bytes(raw[i * 8..i * 8 + 8]
                            .try_into().unwrap())).collect()),
                    b'i' => FbxProp::I32Arr((0..n).map(|i|
                        i32::from_le_bytes(raw[i * 4..i * 4 + 4]
                            .try_into().unwrap())).collect()),
                    _ => FbxProp::I32Arr(raw[..n].iter()
                                         .map(|b| *b as i32)
                                         .collect()),
                }
            }
            other => return Err(format!(
                "FBX binary: tipe properti '{}' tidak dikenal",
                other as char)),
        })
    }
    fn node(&mut self) -> Result<Option<FbxNode>, String> {
        let end = self.u32()? as usize;
        let nprops = self.u32()? as usize;
        let _plen = self.u32()?;
        let nlen = *self.data.get(self.pos)
            .ok_or("FBX binary terpotong")? as usize;
        self.pos += 1;
        if end == 0 { return Ok(None); }
        let name = String::from_utf8_lossy(
            self.data.get(self.pos..self.pos + nlen)
                .ok_or("FBX terpotong")?).into_owned();
        self.pos += nlen;
        let mut props = Vec::new();
        for _ in 0..nprops { props.push(self.prop()?); }
        let mut children = Vec::new();
        while self.pos < end {
            match self.node()? {
                Some(c) => children.push(c),
                None => break,
            }
        }
        self.pos = end;
        Ok(Some(FbxNode { name, props, children }))
    }
}

fn fbx_prop_id(node: &FbxNode) -> Option<i64> {
    match node.props.first() {
        Some(FbxProp::I64(v)) => Some(*v),
        Some(FbxProp::I32(v)) => Some(*v as i64),
        _ => None,
    }
}
fn fbx_prop_name(node: &FbxNode) -> String {
    match node.props.get(1) {
        Some(FbxProp::Str(s)) => s.split('\0').next()
            .unwrap_or("mesh").to_string(),
        _ => "mesh".into(),
    }
}
/// Baca nilai V3 dari entri P bernama `name` di Properties70.
fn fbx_p70_v3(node: &FbxNode, name: &str) -> Option<V3> {
    for child in &node.children {
        if child.name != "Properties70" { continue; }
        for p in &child.children {
            if p.name != "P" { continue; }
            if let Some(FbxProp::Str(s)) = p.props.first() {
                if s == name {
                    let f: Vec<f64> = p.props.iter().filter_map(|v|
                        if let FbxProp::F64(x) = v { Some(*x) }
                        else { None }).collect();
                    if f.len() >= 3 {
                        return Some([f[0], f[1], f[2]]);
                    }
                }
            }
        }
    }
    None
}

/// Baca nilai skalar numerik entri P bernama `name`.
fn fbx_p70_scalar(node: &FbxNode, name: &str) -> Option<f64> {
    for child in &node.children {
        if child.name != "Properties70" { continue; }
        for p in &child.children {
            if p.name != "P" { continue; }
            if let Some(FbxProp::Str(s)) = p.props.first() {
                if s == name {
                    for v in &p.props[4.min(p.props.len())..] {
                        match v {
                            FbxProp::F64(x) => return Some(*x),
                            FbxProp::I64(x) => return Some(*x as f64),
                            FbxProp::I32(x) => return Some(*x as f64),
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    None
}

/// Import FBX binary: Geometry Vertices/PolygonVertexIndex
/// (termasuk array zlib), transform Model (Lcl
/// Translation/Rotation/Scaling) diterapkan ke vertex, warna
/// DiffuseColor material yang terhubung. GlobalSettings
/// dihormati: sumbu file (mis. Y-up) dikonversi ke Z-up scene
/// dan UnitScaleFactor ke meter (konvensi importer Blender:
/// faktor unit diterapkan ke translasi + skala Model).
pub fn from_fbx_binary(data: &[u8]) -> Result<Vec<Object>, String> {
    if !data.starts_with(b"Kaydara FBX Binary") {
        return Err("bukan FBX binary (magic tidak cocok)".into());
    }
    let mut r = FbxReader { data, pos: 27 };
    let mut roots = Vec::new();
    while r.pos + 13 <= data.len() {
        match r.node()? {
            Some(n) => roots.push(n),
            None => break,
        }
    }
    fn walk<'a>(n: &'a FbxNode, out: &mut Vec<&'a FbxNode>) {
        out.push(n);
        for c in &n.children { walk(c, out); }
    }
    let mut all = Vec::new();
    for root in &roots { walk(root, &mut all); }
    // GlobalSettings: sumbu + unit file -> konversi ke scene
    // (kanan X, depan -Y, atas Z, meter). Default FBX: Y-up, cm.
    let gs = roots.iter().find(|n| n.name == "GlobalSettings");
    let gs_val = |name: &str, default: f64| -> f64 {
        gs.and_then(|g| fbx_p70_scalar(g, name)).unwrap_or(default)
    };
    let up_axis = gs_val("UpAxis", 1.0) as usize;
    let up_sign = gs_val("UpAxisSign", 1.0);
    let front_axis = gs_val("FrontAxis", 2.0) as usize;
    let front_sign = gs_val("FrontAxisSign", 1.0);
    let coord_axis = gs_val("CoordAxis", 0.0) as usize;
    let coord_sign = gs_val("CoordAxisSign", 1.0);
    let unit = gs_val("UnitScaleFactor", 1.0) / 100.0;
    let axis_ok = [up_axis, front_axis, coord_axis]
        .iter().all(|a| *a < 3);
    let to_scene = |p: V3| -> V3 {
        if !axis_ok { return p; }
        [coord_sign * p[coord_axis],
         -front_sign * p[front_axis],
         up_sign * p[up_axis]]
    };
    // Determinan pemetaan sumbu: negatif = cermin, winding dibalik.
    let det_sign = {
        let e = [to_scene([1.0, 0.0, 0.0]), to_scene([0.0, 1.0, 0.0]),
                 to_scene([0.0, 0.0, 1.0])];
        dot(e[0], cross(e[1], e[2]))
    };
    // Peta id -> node dan koneksi OO anak -> induk.
    let mut by_id: std::collections::HashMap<i64, &FbxNode> =
        std::collections::HashMap::new();
    for n in &all {
        if matches!(n.name.as_str(),
                    "Geometry" | "Model" | "Material"
                    | "NodeAttribute") {
            if let Some(id) = fbx_prop_id(n) { by_id.insert(id, n); }
        }
    }
    let mut parent_of: std::collections::HashMap<i64, i64> =
        std::collections::HashMap::new();
    for n in &all {
        if n.name != "C" { continue; }
        if let (Some(FbxProp::Str(kind)), Some(FbxProp::I64(child)),
                Some(FbxProp::I64(parent))) =
            (n.props.first(), n.props.get(1), n.props.get(2)) {
            if kind == "OO" {
                parent_of.insert(*child, *parent);
            }
        }
    }
    // Warna material per model induknya (+ daftar urut cadangan).
    let mut color_by_model: std::collections::HashMap<i64, [f64; 3]> =
        std::collections::HashMap::new();
    let mut colors_ordered: Vec<[f64; 3]> = Vec::new();
    for n in &all {
        if n.name != "Material" { continue; }
        if let Some(c) = fbx_p70_v3(n, "DiffuseColor") {
            colors_ordered.push(c);
            if let Some(id) = fbx_prop_id(n) {
                if let Some(parent) = parent_of.get(&id) {
                    color_by_model.insert(*parent, c);
                }
            }
        }
    }
    let mut objects = Vec::new();
    for n in &all {
        if n.name != "Geometry" { continue; }
        let name = fbx_prop_name(n);
        let mut mesh = Mesh::new(&name);
        for c in &n.children {
            match (c.name.as_str(), c.props.first()) {
                ("Vertices", Some(FbxProp::F64Arr(a))) => {
                    for v in a.chunks_exact(3) {
                        mesh.push_vert([v[0], v[1], v[2]]);
                    }
                }
                ("Vertices", Some(FbxProp::F32Arr(a))) => {
                    for v in a.chunks_exact(3) {
                        mesh.push_vert([v[0] as f64, v[1] as f64,
                                        v[2] as f64]);
                    }
                }
                ("PolygonVertexIndex", Some(FbxProp::I32Arr(a))) => {
                    let g = mesh.group_id(&name);
                    let mut poly: Vec<u32> = Vec::new();
                    for &idx in a {
                        if idx < 0 {
                            poly.push((-idx - 1) as u32);
                            for i in 1..poly.len().saturating_sub(1) {
                                mesh.push_face(poly[0], poly[i],
                                               poly[i + 1], g);
                            }
                            poly.clear();
                        } else {
                            poly.push(idx as u32);
                        }
                    }
                }
                _ => {}
            }
        }
        if mesh.faces.is_empty() { continue; }
        // Transform Model induk: skala, rotasi Euler, translasi.
        let model = fbx_prop_id(n)
            .and_then(|id| parent_of.get(&id).copied())
            .and_then(|pid| by_id.get(&pid).copied())
            .filter(|m| m.name == "Model");
        let mut color = colors_ordered.get(objects.len()).copied();
        // Transform Model dalam ruang FBX lalu konversi sumbu:
        // p = A * (T*unit + R * (S*unit * v)), R = Rz*Ry*Rx.
        let (t, rot, scl) = match model {
            Some(m) => (
                fbx_p70_v3(m, "Lcl Translation").unwrap_or([0.0; 3]),
                fbx_p70_v3(m, "Lcl Rotation").unwrap_or([0.0; 3]),
                fbx_p70_v3(m, "Lcl Scaling").unwrap_or([1.0; 3]),
            ),
            None => ([0.0; 3], [0.0; 3], [1.0; 3]),
        };
        if let Some(m) = model {
            if let Some(mid) = fbx_prop_id(m) {
                if let Some(c) = color_by_model.get(&mid) {
                    color = Some(*c);
                }
            }
        }
        let (sx, cx) = rot[0].to_radians().sin_cos();
        let (sy, cy) = rot[1].to_radians().sin_cos();
        let (sz, cz) = rot[2].to_radians().sin_cos();
        for v in &mut mesh.vertices {
            let p = [v[0] * scl[0] * unit, v[1] * scl[1] * unit,
                     v[2] * scl[2] * unit];
            let p = [p[0], p[1] * cx - p[2] * sx,
                     p[1] * sx + p[2] * cx];
            let p = [p[0] * cy + p[2] * sy, p[1],
                     -p[0] * sy + p[2] * cy];
            let p = [p[0] * cz - p[1] * sz, p[0] * sz + p[1] * cz,
                     p[2]];
            *v = to_scene(add(p, scale(t, unit)));
        }
        if det_sign < 0.0 { mesh.flip(); }
        let mut obj = Object::new(&name, mesh);
        if let Some(c) = color { obj.color = c; }
        objects.push(obj);
    }
    if objects.is_empty() {
        return Err("FBX binary: tidak ada Geometry valid".into());
    }
    Ok(objects)
}

// ------------------------------------------------------- paint brush

/// Paint brush di ruang UV: vertex dengan UV dalam radius dari
/// (u, v) dicat warna dengan falloff halus (campur dari warna
/// vertex lama/base). Butuh UV; mengembalikan jumlah vertex.
pub fn paint_brush_uv(mesh: &mut Mesh, uv_center: [f64; 2],
                      radius: f64, color: [f64; 3], base: [f64; 3],
                      strength: f64) -> Result<usize, String> {
    if mesh.uvs.len() != mesh.vertices.len() || mesh.uvs.is_empty() {
        return Err("paintbrush: mesh belum punya UV (uv <obj> box)".into());
    }
    if radius <= 0.0 { return Err("paintbrush: radius harus > 0".into()); }
    if mesh.vertex_colors.len() != mesh.vertices.len() {
        mesh.vertex_colors = vec![base; mesh.vertices.len()];
    }
    let mut count = 0;
    for i in 0..mesh.vertices.len() {
        let d = ((mesh.uvs[i][0] - uv_center[0]).powi(2)
                 + (mesh.uvs[i][1] - uv_center[1]).powi(2)).sqrt();
        if d < radius {
            let fall = 0.5 + 0.5 * (std::f64::consts::PI * d / radius).cos();
            let a = (fall * strength).clamp(0.0, 1.0);
            for k in 0..3 {
                mesh.vertex_colors[i][k] =
                    mesh.vertex_colors[i][k] * (1.0 - a) + color[k] * a;
            }
            count += 1;
        }
    }
    Ok(count)
}

// --------------------------------- bundle: distorsi lensa + Huber
//
// Perbaikan putaran 4: bundle adjustment lama
// (`perbaikan3::bundle_adjust`) mengasumsikan kamera pinhole murni
// dan least-squares biasa, jadi distorsi radial nyata membias pose/
// titik dan satu outlier tracking bisa menarik seluruh solusi.
// Di sini model kamera ditambah distorsi radial Brown dua suku
// (k1, k2) yang ikut diestimasi, dan residual diboboti ulang tiap
// iterasi dengan bobot Huber (IRLS): observasi dengan error besar
// pengaruhnya dibatasi linear, bukan kuadratik.

use crate::perbaikan3::BundleCamera;

/// Proyeksi dengan distorsi radial: koordinat ternormalisasi
/// x=X/Z, y=Y/Z, r2=x^2+y^2, faktor = 1 + k1*r2 + k2*r2^2,
/// u = cx + f*x*faktor, v = cy + f*y*faktor.
pub fn project_distorted(cam: &BundleCamera, p: V3, focal: f64,
                         cx: f64, cy: f64, k1: f64, k2: f64)
    -> [f64; 2] {
    let c = add(mat_vec(cam.r, p), cam.t);
    let z = if c[2].abs() < 1e-12 { 1e-12 } else { c[2] };
    let (x, y) = (c[0] / z, c[1] / z);
    let r2 = x * x + y * y;
    let f = 1.0 + k1 * r2 + k2 * r2 * r2;
    [cx + focal * x * f, cy + focal * y * f]
}

/// Hasil [`bundle_adjust_distorted`].
#[derive(Clone, Debug)]
pub struct BundleDistortionResult {
    pub cameras: Vec<BundleCamera>,
    pub points: Vec<V3>,
    /// Koefisien distorsi radial hasil estimasi.
    pub k1: f64,
    pub k2: f64,
    /// RMS reproyeksi semua observasi sebelum optimasi (piksel,
    /// dengan k1/k2 awal).
    pub rms_before: f64,
    /// RMS semua observasi sesudah optimasi (outlier ikut).
    pub rms_after: f64,
    /// RMS observasi inlier saja (bobot Huber akhir > 0,5)
    /// sesudah optimasi; inilah ukuran kualitas solusi robust.
    pub rms_inlier_after: f64,
    /// Bobot Huber akhir per observasi (1 = inlier penuh,
    /// mendekati 0 = outlier yang pengaruhnya ditekan).
    pub weights: Vec<f64>,
    pub rounds: usize,
}

fn huber_weight(err_px: f64, delta: f64) -> f64 {
    if err_px <= delta { 1.0 } else { delta / err_px }
}

/// Selesaikan (J^T W J + lambda I) x = -J^T W r untuk Jacobian
/// numerik; baris residual sudah diskalakan sqrt(bobot) pemanggil.
fn solve_weighted(jac: &[Vec<f64>], res: &[f64], lambda: f64)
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
    for i in 0..n { a[i][i] += lambda * (a[i][i].abs() + 1.0); }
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

/// Bundle adjustment dengan distorsi radial k1/k2 yang diestimasi
/// bersama pose kamera (kamera 0 jangkar gauge, seperti versi lama)
/// dan titik 3D, memakai IRLS Huber: tiap iterasi Gauss-Newton,
/// residual observasi diskalakan sqrt(w), w = 1 untuk error
/// <= `huber_delta_px`, w = delta/error untuk error lebih besar.
/// Optimasi bergantian (kamera -> titik -> k1/k2) `rounds` putaran,
/// Jacobian beda-hingga. Focal + pusat tetap (k1/k2 teridentifikasi
/// dari pola radial residual terhadap pusat; focal bebas + k1 bebas
/// sekaligus lebih degenerat dan sengaja tidak dilakukan).
///
/// Batasan jujur: tanpa distorsi tangensial (p1/p2) dan tanpa
/// koefisien k3; tebakan awal pose/titik harus cukup dekat seperti
/// versi lama; outlier yang konsisten membentuk model lain tetap
/// bisa menang bila jumlahnya mendominasi inlier.
#[allow(clippy::too_many_arguments)]
pub fn bundle_adjust_distorted(
    cameras: &[BundleCamera], points: &[V3],
    observations: &[(usize, usize, [f64; 2])],
    focal: f64, cx: f64, cy: f64,
    k1_init: f64, k2_init: f64,
    huber_delta_px: f64, rounds: usize,
) -> Result<BundleDistortionResult, String> {
    if cameras.len() < 2 {
        return Err("bundle distorsi: butuh >=2 kamera".into());
    }
    if points.is_empty() || observations.len() < 6 {
        return Err("bundle distorsi: butuh titik + >=6 observasi"
            .into());
    }
    if focal <= 0.0 || huber_delta_px <= 0.0 {
        return Err("bundle distorsi: focal & delta Huber harus > 0"
            .into());
    }
    for &(ci, pi, _) in observations {
        if ci >= cameras.len() || pi >= points.len() {
            return Err("bundle distorsi: indeks observasi di luar \
                        rentang".into());
        }
    }
    let mut cams = cameras.to_vec();
    let mut pts = points.to_vec();
    let (mut k1, mut k2) = (k1_init, k2_init);
    let delta = huber_delta_px;
    let errors = |cams: &[BundleCamera], pts: &[V3],
                  k1: f64, k2: f64| -> Vec<f64> {
        observations.iter().map(|&(ci, pi, uv)| {
            let q = project_distorted(&cams[ci], pts[pi],
                                      focal, cx, cy, k1, k2);
            ((q[0] - uv[0]).powi(2) + (q[1] - uv[1]).powi(2)).sqrt()
        }).collect()
    };
    let rms_of = |errs: &[f64]| -> f64 {
        (errs.iter().map(|e| e * e).sum::<f64>()
            / errs.len().max(1) as f64).sqrt()
    };
    let rms_before = rms_of(&errors(&cams, &pts, k1, k2));
    let rounds = rounds.clamp(1, 200);
    // Delta Huber bertahap (graduated): tebakan awal yang jauh
    // membuat error inlier pun besar; delta awal longgar lalu
    // menyusut ke delta sasaran supaya outlier akhirnya ditekan
    // tanpa membuang inlier di awal.
    let mut delta_eff = delta * 16.0;

    // Satu langkah GN terboboti generik: `residual(params)` memberi
    // residual mentah per observasi terpilih (2 per observasi) dan
    // bobot per observasi; Jacobian numerik dari residual mentah,
    // lalu baris diskalakan sqrt(w) (IRLS).
    fn gn_step<F: Fn(&[f64]) -> (Vec<f64>, Vec<f64>)>(
        params: &[f64], eps: &[f64], lambda: f64, residual: F,
    ) -> Option<Vec<f64>> {
        let (res, w) = residual(params);
        let npar = params.len();
        let mut jac = vec![vec![0.0; npar]; res.len()];
        for k in 0..npar {
            let mut p2 = params.to_vec();
            p2[k] += eps[k];
            let (r2, _) = residual(&p2);
            for i in 0..res.len() {
                jac[i][k] = (r2[i] - res[i]) / eps[k];
            }
        }
        let mut wjac = jac;
        let mut wres = res;
        for i in 0..wres.len() {
            let s = w[i / 2].sqrt();
            wres[i] *= s;
            for v in &mut wjac[i] { *v *= s; }
        }
        solve_weighted(&wjac, &wres, lambda)
    }

    for _round in 0..rounds {
        // 1) Pose kamera 1.. (kamera 0 jangkar).
        for ci in 1..cams.len() {
            let obs: Vec<(usize, [f64; 2])> = observations.iter()
                .filter(|o| o.0 == ci)
                .map(|o| (o.1, o.2)).collect();
            if obs.len() < 3 { continue; }
            for _ in 0..6 {
                let base = cams[ci].clone();
                let (kk1, kk2) = (k1, k2);
                let pts_ref = &pts;
                let residual = |par: &[f64]| {
                    let mut cam = base.clone();
                    cam.r = mat_mul(
                        rodrigues([par[0], par[1], par[2]]), base.r);
                    cam.t = add(base.t, [par[3], par[4], par[5]]);
                    let mut res = Vec::with_capacity(obs.len() * 2);
                    let mut w = Vec::with_capacity(obs.len());
                    for &(pi, uv) in &obs {
                        let q = project_distorted(
                            &cam, pts_ref[pi], focal, cx, cy, kk1, kk2);
                        res.push(q[0] - uv[0]);
                        res.push(q[1] - uv[1]);
                        w.push(huber_weight(
                            ((q[0] - uv[0]).powi(2)
                                + (q[1] - uv[1]).powi(2)).sqrt(),
                            delta_eff));
                    }
                    (res, w)
                };
                let Some(step) = gn_step(
                    &[0.0; 6], &[1e-6; 6], 1e-6, residual)
                else { break };
                cams[ci].r = mat_mul(
                    rodrigues([step[0], step[1], step[2]]), base.r);
                cams[ci].t = add(base.t, [step[3], step[4], step[5]]);
                if step.iter().all(|s| s.abs() < 1e-11) { break; }
            }
        }
        // 2) Tiap titik 3D.
        for pi in 0..pts.len() {
            let obs: Vec<(usize, [f64; 2])> = observations.iter()
                .filter(|o| o.1 == pi)
                .map(|o| (o.0, o.2)).collect();
            if obs.len() < 2 { continue; }
            for _ in 0..6 {
                let base = pts[pi];
                let (kk1, kk2) = (k1, k2);
                let cams_ref = &cams;
                let residual = |par: &[f64]| {
                    let p = [par[0], par[1], par[2]];
                    let mut res = Vec::with_capacity(obs.len() * 2);
                    let mut w = Vec::with_capacity(obs.len());
                    for &(ci, uv) in &obs {
                        let q = project_distorted(
                            &cams_ref[ci], p, focal, cx, cy, kk1, kk2);
                        res.push(q[0] - uv[0]);
                        res.push(q[1] - uv[1]);
                        w.push(huber_weight(
                            ((q[0] - uv[0]).powi(2)
                                + (q[1] - uv[1]).powi(2)).sqrt(),
                            delta_eff));
                    }
                    (res, w)
                };
                let Some(step) = gn_step(
                    &base, &[1e-6; 3], 1e-9, residual)
                else { break };
                pts[pi] = [base[0] + step[0], base[1] + step[1],
                           base[2] + step[2]];
                if step.iter().all(|s| s.abs() < 1e-11) { break; }
            }
        }
        // 3) Distorsi k1/k2 global dari semua observasi.
        for _ in 0..6 {
            let cams_ref = &cams;
            let pts_ref = &pts;
            let residual = |par: &[f64]| {
                let mut res = Vec::with_capacity(observations.len() * 2);
                let mut w = Vec::with_capacity(observations.len());
                for &(ci, pi, uv) in observations {
                    let q = project_distorted(
                        &cams_ref[ci], pts_ref[pi], focal, cx, cy,
                        par[0], par[1]);
                    res.push(q[0] - uv[0]);
                    res.push(q[1] - uv[1]);
                    w.push(huber_weight(
                        ((q[0] - uv[0]).powi(2)
                            + (q[1] - uv[1]).powi(2)).sqrt(),
                        delta_eff));
                }
                (res, w)
            };
            let Some(step) = gn_step(&[k1, k2], &[1e-7, 1e-7],
                                     1e-9, residual)
            else { break };
            k1 = (k1 + step[0].clamp(-0.1, 0.1)).clamp(-2.0, 2.0);
            k2 = (k2 + step[1].clamp(-0.1, 0.1)).clamp(-2.0, 2.0);
            if step.iter().all(|s| s.abs() < 1e-12) { break; }
        }
        delta_eff = (delta_eff * 0.7).max(delta);
    }
    // 4) Poles bersama (joint) semua parameter sekaligus:
    // optimasi bergantian bisa berhenti di lembah dangkal tempat
    // pose/titik menyerap distorsi; langkah Levenberg gabungan
    // (kamera 1.. + semua titik + k1/k2) dengan bobot Huber delta
    // sasaran dan penerimaan langkah berbasis biaya robust
    // menyelesaikan kopling itu.
    let huber_cost = |errs: &[f64]| -> f64 {
        errs.iter().map(|&e| {
            if e <= delta { 0.5 * e * e }
            else { delta * (e - 0.5 * delta) }
        }).sum()
    };
    let mut lambda = 1e-6f64;
    for _ in 0..40 {
        let base_cams = cams.clone();
        let base_pts = pts.clone();
        let (bk1, bk2) = (k1, k2);
        let po = (cams.len() - 1) * 6;
        let npar = po + pts.len() * 3 + 2;
        // Terapkan vektor parameter (inkremen kamera, titik
        // absolut, k absolut) -> keadaan kandidat.
        let apply = |par: &[f64]| {
            let mut cs = base_cams.clone();
            for ci in 1..cs.len() {
                let o = (ci - 1) * 6;
                cs[ci].r = mat_mul(
                    rodrigues([par[o], par[o + 1], par[o + 2]]),
                    base_cams[ci].r);
                cs[ci].t = add(base_cams[ci].t,
                               [par[o + 3], par[o + 4], par[o + 5]]);
            }
            let ps: Vec<V3> = (0..base_pts.len()).map(|i| {
                [par[po + i * 3], par[po + i * 3 + 1],
                 par[po + i * 3 + 2]]
            }).collect();
            (cs, ps,
             par[po + base_pts.len() * 3].clamp(-2.0, 2.0),
             par[po + base_pts.len() * 3 + 1].clamp(-2.0, 2.0))
        };
        let residual = |par: &[f64]| {
            let (cs, ps, kk1, kk2) = apply(par);
            let mut res = Vec::with_capacity(observations.len() * 2);
            let mut w = Vec::with_capacity(observations.len());
            for &(ci, pi, uv) in observations {
                let q = project_distorted(&cs[ci], ps[pi], focal,
                                          cx, cy, kk1, kk2);
                res.push(q[0] - uv[0]);
                res.push(q[1] - uv[1]);
                w.push(huber_weight(
                    ((q[0] - uv[0]).powi(2)
                        + (q[1] - uv[1]).powi(2)).sqrt(), delta));
            }
            (res, w)
        };
        let mut params = vec![0.0; npar];
        for (i, p) in base_pts.iter().enumerate() {
            params[po + i * 3..po + i * 3 + 3].copy_from_slice(p);
        }
        params[po + base_pts.len() * 3] = bk1;
        params[po + base_pts.len() * 3 + 1] = bk2;
        let cost_now = huber_cost(&errors(&cams, &pts, k1, k2));
        // Jacobian numerik sekali, lalu coba lambda menaik sampai
        // biaya robust turun (Levenberg).
        let (res, w) = residual(&params);
        let mut jac = vec![vec![0.0; npar]; res.len()];
        for k in 0..npar {
            let eps = if k >= po + base_pts.len() * 3 {
                1e-7
            } else { 1e-6 };
            let mut p2 = params.clone();
            p2[k] += eps;
            let (r2, _) = residual(&p2);
            for i in 0..res.len() {
                jac[i][k] = (r2[i] - res[i]) / eps;
            }
        }
        for i in 0..res.len() {
            let sq = w[i / 2].sqrt();
            for v in &mut jac[i] { *v *= sq; }
        }
        let wres: Vec<f64> = res.iter().enumerate()
            .map(|(i, r)| r * w[i / 2].sqrt()).collect();
        let mut accepted = false;
        let mut step_norm = f64::INFINITY;
        for _try in 0..8 {
            let Some(step) = solve_weighted(&jac, &wres, lambda)
            else { break };
            let cand: Vec<f64> = params.iter().zip(&step)
                .map(|(a, b)| a + b).collect();
            let (cs, ps, kk1, kk2) = apply(&cand);
            let cost = huber_cost(&errors(&cs, &ps, kk1, kk2));
            if cost < cost_now {
                step_norm = step.iter()
                    .map(|v| v * v).sum::<f64>().sqrt();
                cams = cs;
                pts = ps;
                k1 = kk1;
                k2 = kk2;
                lambda = (lambda * 0.3).max(1e-12);
                accepted = true;
                break;
            }
            lambda *= 10.0;
            if lambda > 1e9 { break; }
        }
        if !accepted || step_norm < 1e-10 { break; }
    }
    let errs = errors(&cams, &pts, k1, k2);
    let weights: Vec<f64> = errs.iter()
        .map(|&e| huber_weight(e, delta)).collect();
    let inlier_errs: Vec<f64> = errs.iter().zip(&weights)
        .filter(|(_, &w)| w > 0.5).map(|(&e, _)| e).collect();
    Ok(BundleDistortionResult {
        cameras: cams,
        points: pts,
        k1,
        k2,
        rms_before,
        rms_after: rms_of(&errs),
        rms_inlier_after: if inlier_errs.is_empty() {
            rms_of(&errs)
        } else { rms_of(&inlier_errs) },
        weights,
        rounds,
    })
}
