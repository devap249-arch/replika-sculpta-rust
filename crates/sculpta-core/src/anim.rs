//! Animasi tahap 4: keyframe + easing, kamera bergerak (preset
//! dolly/pan/orbit/zoom), F-curve versi teks, rigging/armature +
//! linear blend skinning, shape keys, parenting, render frame
//! sequence + encoder GIF animasi. Full Rust, std saja, clean-room.
//!
//! Model: mesh objek tersimpan dalam koordinat dunia (rest pose).
//! Track animasi menyimpan delta: `loc` = geser dari rest, `rot` =
//! rotasi derajat mengelilingi centroid rest, `scale` = faktor skala
//! mengelilingi centroid. [`evaluate`] menghasilkan Scene baru dengan
//! mesh sudah ditransformasi pada frame tertentu (shape key ->
//! skinning -> transform objek -> transform induk), kamera ikut
//! dievaluasi. Scene asal tidak diubah.
use crate::mesh::*;
use crate::render::Image;
use std::collections::HashMap;

// ------------------------------------------------------------- easing

/// Kurva easing untuk segmen yang dimulai dari sebuah keyframe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ease {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    /// Cubic-bezier CSS-style (x1,y1,x2,y2).
    Bezier(f64, f64, f64, f64),
    /// Tahan nilai sampai keyframe berikutnya (step).
    Constant,
}

impl Ease {
    pub fn parse(s: &str) -> Option<Ease> {
        match s {
            "linear" => Some(Ease::Linear),
            "ease-in" | "easein" | "in" => Some(Ease::EaseIn),
            "ease-out" | "easeout" | "out" => Some(Ease::EaseOut),
            "ease-in-out" | "easeinout" | "inout" | "smooth" =>
                Some(Ease::EaseInOut),
            "constant" | "step" => Some(Ease::Constant),
            _ => None,
        }
    }
    pub fn name(&self) -> String {
        match self {
            Ease::Linear => "linear".into(),
            Ease::EaseIn => "ease-in".into(),
            Ease::EaseOut => "ease-out".into(),
            Ease::EaseInOut => "ease-in-out".into(),
            Ease::Constant => "constant".into(),
            Ease::Bezier(a, b, c, d) =>
                format!("bezier({:.2},{:.2},{:.2},{:.2})", a, b, c, d),
        }
    }
    /// Kemiringan (turunan dy/dt) di ujung awal & akhir segmen,
    /// untuk tangent kurva FBX (cubic) / ekspor easing lain.
    /// Bezier: y1/x1 di awal, (1-y2)/(1-x2) di akhir, di-clamp
    /// 0..10 (x ujung 0 -> kemiringan tak hingga secara teori).
    pub fn end_slopes(&self) -> (f64, f64) {
        match *self {
            Ease::Linear => (1.0, 1.0),
            Ease::EaseIn => (0.0, 3.0),
            Ease::EaseOut => (3.0, 0.0),
            Ease::EaseInOut => (0.0, 0.0),
            Ease::Constant => (0.0, 0.0),
            Ease::Bezier(x1, y1, x2, y2) => {
                let s0 = if x1.abs() > 1e-9 { y1 / x1 } else { 10.0 };
                let s1 = if (1.0 - x2).abs() > 1e-9 {
                    (1.0 - y2) / (1.0 - x2)
                } else { 10.0 };
                (s0.clamp(0.0, 10.0), s1.clamp(0.0, 10.0))
            }
        }
    }
    /// Petakan t 0..1 -> 0..1. Monoton untuk semua varian bawaan.
    pub fn apply(&self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match *self {
            Ease::Linear => t,
            Ease::EaseIn => t * t * t,
            Ease::EaseOut => 1.0 - (1.0 - t).powi(3),
            Ease::EaseInOut => {
                if t < 0.5 { 4.0 * t * t * t }
                else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
            }
            Ease::Constant => if t >= 1.0 { 1.0 } else { 0.0 },
            Ease::Bezier(x1, y1, x2, y2) => {
                // Selesaikan x(u)=t dengan Newton + bisection cadangan.
                let bx = |u: f64| {
                    let v = 1.0 - u;
                    3.0 * v * v * u * x1 + 3.0 * v * u * u * x2 + u * u * u
                };
                let by = |u: f64| {
                    let v = 1.0 - u;
                    3.0 * v * v * u * y1 + 3.0 * v * u * u * y2 + u * u * u
                };
                let (mut lo, mut hi, mut u) = (0.0, 1.0, t);
                for _ in 0..40 {
                    let x = bx(u);
                    if (x - t).abs() < 1e-9 { break; }
                    if x < t { lo = u; } else { hi = u; }
                    u = 0.5 * (lo + hi);
                }
                by(u)
            }
        }
    }
}

// -------------------------------------------------------------- track

#[derive(Clone, Debug)]
pub struct Key {
    pub frame: f64,
    pub values: Vec<f64>,
    /// Easing segmen dari key ini ke key berikutnya.
    pub ease: Ease,
}

/// Satu kanal animasi: target (nama objek / "camera" / "bone:NAMA")
/// + channel ("loc"|"rot"|"scale"|"look"|"fov"|"shapekey:NAMA").
#[derive(Clone, Debug)]
pub struct Track {
    pub target: String,
    pub channel: String,
    pub keys: Vec<Key>,
}

impl Track {
    pub fn new(target: &str, channel: &str) -> Self {
        Track { target: target.into(), channel: channel.into(), keys: vec![] }
    }
    /// Sisipkan/ganti keyframe pada frame (toleransi 1e-9).
    pub fn set_key(&mut self, frame: f64, values: Vec<f64>, ease: Ease) {
        if let Some(k) = self.keys.iter_mut()
            .find(|k| (k.frame - frame).abs() < 1e-9) {
            k.values = values;
            k.ease = ease;
            return;
        }
        self.keys.push(Key { frame, values, ease });
        self.keys.sort_by(|a, b| a.frame.partial_cmp(&b.frame).unwrap());
    }
    pub fn remove_key(&mut self, frame: f64) -> bool {
        let n = self.keys.len();
        self.keys.retain(|k| (k.frame - frame).abs() >= 1e-9);
        self.keys.len() != n
    }
    /// Nilai pada frame; di luar rentang key ditahan (clamp).
    pub fn sample(&self, frame: f64) -> Option<Vec<f64>> {
        let first = self.keys.first()?;
        if frame <= first.frame { return Some(first.values.clone()); }
        let last = self.keys.last().unwrap();
        if frame >= last.frame { return Some(last.values.clone()); }
        for w in self.keys.windows(2) {
            let (a, b) = (&w[0], &w[1]);
            if frame >= a.frame && frame <= b.frame {
                let span = b.frame - a.frame;
                let t = if span <= 0.0 { 0.0 }
                        else { a.ease.apply((frame - a.frame) / span) };
                let n = a.values.len().max(b.values.len());
                return Some((0..n).map(|i| {
                    let va = a.values.get(i).copied().unwrap_or(0.0);
                    let vb = b.values.get(i).copied().unwrap_or(0.0);
                    va + (vb - va) * t
                }).collect());
            }
        }
        Some(last.values.clone())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LoopMode { Once, Loop, PingPong }

impl Default for LoopMode {
    fn default() -> Self { LoopMode::Once }
}

#[derive(Clone, Debug)]
pub struct Bone {
    pub name: String,
    pub head: V3,
    pub tail: V3,
    pub parent: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ShapeKeySet {
    pub object: String,
    /// Vertex basis (rest).
    pub basis: Vec<V3>,
    pub keys: Vec<(String, Vec<V3>)>,
    /// Nilai blend statis bila tidak ada track animasi.
    pub values: Vec<(String, f64)>,
}

impl ShapeKeySet {
    pub fn value_of(&self, name: &str) -> f64 {
        self.values.iter().find(|(n, _)| n == name)
            .map(|(_, v)| *v).unwrap_or(0.0)
    }
    pub fn set_value(&mut self, name: &str, v: f64) {
        if let Some(e) = self.values.iter_mut().find(|(n, _)| n == name) {
            e.1 = v;
        } else {
            self.values.push((name.to_string(), v));
        }
    }
}

/// Semua data animasi scene (tahap 4).
#[derive(Clone, Debug)]
pub struct Animation {
    pub tracks: Vec<Track>,
    pub frame_start: f64,
    pub frame_end: f64,
    pub fps: f64,
    pub loop_mode: LoopMode,
    /// (anak, induk)
    pub parents: Vec<(String, String)>,
    pub bones: Vec<Bone>,
    /// (objek, tulang, bobot per vertex)
    pub weights: Vec<(String, String, Vec<f64>)>,
    pub shape_keys: Vec<ShapeKeySet>,
    /// Keyframe ganti tekstur: (objek, frame, tekstur). Berlaku
    /// step: tekstur key terakhir pada/sebelum frame dipakai
    /// (ekspresi/kedip/gerak mulut karakter 2D).
    pub texture_keys: Vec<(String, f64, crate::mesh::Texture)>,
}

impl Default for Animation {
    fn default() -> Self {
        Animation { tracks: vec![], frame_start: 1.0, frame_end: 60.0,
                    fps: 24.0, loop_mode: LoopMode::Once,
                    parents: vec![], bones: vec![], weights: vec![],
                    shape_keys: vec![], texture_keys: vec![] }
    }
}

impl Animation {
    pub fn track_mut(&mut self, target: &str, channel: &str) -> &mut Track {
        if let Some(i) = self.tracks.iter()
            .position(|t| t.target == target && t.channel == channel) {
            return &mut self.tracks[i];
        }
        self.tracks.push(Track::new(target, channel));
        self.tracks.last_mut().unwrap()
    }
    pub fn track(&self, target: &str, channel: &str) -> Option<&Track> {
        self.tracks.iter()
            .find(|t| t.target == target && t.channel == channel)
    }
    pub fn set_key(&mut self, target: &str, channel: &str, frame: f64,
                   values: Vec<f64>, ease: Ease) {
        self.track_mut(target, channel).set_key(frame, values, ease);
    }
    pub fn sample(&self, target: &str, channel: &str, frame: f64)
        -> Option<Vec<f64>> {
        self.track(target, channel)?.sample(self.wrap_frame(frame))
    }
    pub fn sample3(&self, target: &str, channel: &str, frame: f64)
        -> Option<V3> {
        let v = self.sample(target, channel, frame)?;
        Some([v.first().copied().unwrap_or(0.0),
              v.get(1).copied().unwrap_or(0.0),
              v.get(2).copied().unwrap_or(0.0)])
    }
    /// Terapkan loop/pingpong pada frame.
    pub fn wrap_frame(&self, frame: f64) -> f64 {
        let (s, e) = (self.frame_start, self.frame_end);
        let span = e - s;
        if span <= 0.0 { return frame; }
        match self.loop_mode {
            LoopMode::Once => frame,
            LoopMode::Loop => s + (frame - s).rem_euclid(span),
            LoopMode::PingPong => {
                let t = (frame - s).rem_euclid(2.0 * span);
                if t <= span { s + t } else { s + 2.0 * span - t }
            }
        }
    }
    pub fn parent_of(&self, child: &str) -> Option<&str> {
        self.parents.iter().find(|(c, _)| c == child)
            .map(|(_, p)| p.as_str())
    }
    pub fn set_parent(&mut self, child: &str, parent: Option<&str>) {
        self.parents.retain(|(c, _)| c != child);
        if let Some(p) = parent {
            self.parents.push((child.to_string(), p.to_string()));
        }
    }
    /// Nama objek yang ber-skin (punya weight ke tulang ada).
    pub fn skinned_objects(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (obj, bone, _) in &self.weights {
            if self.bones.iter().any(|b| &b.name == bone)
                && !out.contains(obj) {
                out.push(obj.clone());
            }
        }
        out
    }
    /// Tulang yang memengaruhi objek (terbobot) + leluhurnya,
    /// urutan tulang asal — subset skin objek itu di GLB/FBX.
    pub fn bones_for_object(&self, object: &str) -> Vec<&Bone> {
        let mut include = vec![false; self.bones.len()];
        for (obj, bone, _) in &self.weights {
            if obj != object { continue; }
            let mut cur = self.bones.iter().position(|b| &b.name == bone);
            while let Some(bi) = cur {
                if include[bi] { break; }
                include[bi] = true;
                cur = self.bones[bi].parent.as_deref().and_then(|pn| {
                    self.bones.iter().position(|b| b.name == pn)
                });
            }
        }
        self.bones.iter().enumerate()
            .filter(|(i, _)| include[*i]).map(|(_, b)| b).collect()
    }
    pub fn is_empty(&self) -> bool {
        self.tracks.iter().all(|t| t.keys.is_empty())
            && self.parents.is_empty() && self.bones.is_empty()
            && self.shape_keys.is_empty()
            && self.texture_keys.is_empty()
    }
    /// Sisipkan/ganti keyframe tekstur objek pada frame.
    pub fn set_texture_key(&mut self, object: &str, frame: f64,
                           texture: crate::mesh::Texture) {
        if let Some(e) = self.texture_keys.iter_mut()
            .find(|(o, f, _)| o == object && (*f - frame).abs() < 1e-9) {
            e.2 = texture;
        } else {
            self.texture_keys.push(
                (object.to_string(), frame, texture));
        }
    }
    /// Tekstur keyframe berlaku pada frame (step, key terakhir
    /// pada/sebelum frame), None bila belum ada key.
    pub fn texture_at(&self, object: &str, frame: f64)
        -> Option<&crate::mesh::Texture> {
        let f = self.wrap_frame(frame);
        self.texture_keys.iter()
            .filter(|(o, kf, _)| o == object && *kf <= f + 1e-9)
            .max_by(|a, b| a.1.partial_cmp(&b.1)
                    .unwrap_or(std::cmp::Ordering::Equal))
            .map(|(_, _, t)| t)
    }
}

// ------------------------------------------------------------- matriks

/// Matriks 4x4 row-major, vektor kolom: p' = M * p.
pub type Mat4 = [f64; 16];

pub fn mat_identity() -> Mat4 {
    [1.0,0.0,0.0,0.0, 0.0,1.0,0.0,0.0,
     0.0,0.0,1.0,0.0, 0.0,0.0,0.0,1.0]
}
pub fn mat_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut m = [0.0; 16];
    for r in 0..4 {
        for c in 0..4 {
            m[r * 4 + c] = (0..4).map(|k| a[r * 4 + k] * b[k * 4 + c]).sum();
        }
    }
    m
}
pub fn mat_apply(m: &Mat4, p: V3) -> V3 {
    [m[0]*p[0] + m[1]*p[1] + m[2]*p[2] + m[3],
     m[4]*p[0] + m[5]*p[1] + m[6]*p[2] + m[7],
     m[8]*p[0] + m[9]*p[1] + m[10]*p[2] + m[11]]
}
pub fn mat_translation(d: V3) -> Mat4 {
    let mut m = mat_identity();
    m[3] = d[0]; m[7] = d[1]; m[11] = d[2];
    m
}
pub fn mat_scale(s: V3) -> Mat4 {
    let mut m = mat_identity();
    m[0] = s[0]; m[5] = s[1]; m[10] = s[2];
    m
}
/// Rotasi Euler derajat urutan X lalu Y lalu Z (sama dengan
/// `Mesh::rotate_deg`): R = Rz * Ry * Rx.
pub fn mat_rotation_deg(r: V3) -> Mat4 {
    let (sx, cx) = r[0].to_radians().sin_cos();
    let (sy, cy) = r[1].to_radians().sin_cos();
    let (sz, cz) = r[2].to_radians().sin_cos();
    let rx: Mat4 = [1.0,0.0,0.0,0.0, 0.0,cx,-sx,0.0,
                    0.0,sx,cx,0.0, 0.0,0.0,0.0,1.0];
    let ry: Mat4 = [cy,0.0,sy,0.0, 0.0,1.0,0.0,0.0,
                    -sy,0.0,cy,0.0, 0.0,0.0,0.0,1.0];
    let rz: Mat4 = [cz,-sz,0.0,0.0, sz,cz,0.0,0.0,
                    0.0,0.0,1.0,0.0, 0.0,0.0,0.0,1.0];
    mat_mul(&rz, &mat_mul(&ry, &rx))
}
/// Transform objek: geser loc, rotasi+skala mengelilingi pivot.
pub fn mat_object(pivot: V3, loc: V3, rot_deg: V3, scl: V3) -> Mat4 {
    let m = mat_mul(&mat_rotation_deg(rot_deg), &mat_scale(scl));
    let m = mat_mul(&mat_translation(add(pivot, loc)), &m);
    mat_mul(&m, &mat_translation(scale(pivot, -1.0)))
}

// ------------------------------------------------------------ evaluasi

fn centroid_of(verts: &[V3]) -> V3 {
    if verts.is_empty() { return [0.0; 3]; }
    let mut c = [0.0; 3];
    for v in verts { c = add(c, *v); }
    scale(c, 1.0 / verts.len() as f64)
}

/// Matriks dunia tiap tulang pada frame. Pose dari track
/// `bone:NAMA`: kanal `rot` = rotasi Euler derajat mengelilingi
/// head tulang, kanal `boneloc` = geser origin (head) tulang
/// sejauh delta tersebut (anak ikut bergeser lewat hierarki).
/// Matriks lokal tulang = T(head+boneloc) * R * T(-head), sehingga
/// tanpa pose matriksnya identitas (rest pose = koordinat dunia).
pub fn bone_matrices(anim: &Animation, frame: f64) -> HashMap<String, Mat4> {
    fn resolve(anim: &Animation, frame: f64, name: &str,
               out: &mut HashMap<String, Mat4>, depth: usize) -> Mat4 {
        if let Some(m) = out.get(name) { return *m; }
        if depth > 64 { return mat_identity(); }
        let bone = match anim.bones.iter().find(|b| b.name == name) {
            Some(b) => b.clone(),
            None => return mat_identity(),
        };
        let rot = anim.sample3(&format!("bone:{}", name), "rot", frame)
            .unwrap_or([0.0; 3]);
        let boneloc = anim.sample3(&format!("bone:{}", name),
                                   "boneloc", frame)
            .unwrap_or([0.0; 3]);
        let local = mat_object(bone.head, boneloc, rot, [1.0; 3]);
        let world = match &bone.parent {
            Some(p) => {
                let pm = resolve(anim, frame, p, out, depth + 1);
                mat_mul(&pm, &local)
            }
            None => local,
        };
        out.insert(name.to_string(), world);
        world
    }
    let mut out = HashMap::new();
    for b in &anim.bones {
        resolve(anim, frame, &b.name, &mut out, 0);
    }
    out
}

/// Matriks rotasi busur terpendek yang memetakan arah satuan `u`
/// ke arah satuan `v` (Rodrigues; kasus berlawanan arah memakai
/// sumbu tegak lurus sembarang yang stabil).
fn rotation_between(u: V3, v: V3) -> Mat4 {
    let c = dot(u, v).clamp(-1.0, 1.0);
    if c > 1.0 - 1e-12 { return mat_identity(); }
    let axis = if c < -1.0 + 1e-12 {
        // u dan v berlawanan: pilih sumbu tegak lurus u.
        let helper = if u[0].abs() < 0.9 { [1.0, 0.0, 0.0] }
                     else { [0.0, 1.0, 0.0] };
        norm(cross(u, helper))
    } else {
        norm(cross(u, v))
    };
    let s = (1.0 - c * c).max(0.0).sqrt();
    let (x, y, z) = (axis[0], axis[1], axis[2]);
    let t = 1.0 - c;
    [t*x*x + c,     t*x*y - s*z,   t*x*z + s*y,   0.0,
     t*x*y + s*z,   t*y*y + c,     t*y*z - s*x,   0.0,
     t*x*z - s*y,   t*y*z + s*x,   t*z*z + c,     0.0,
     0.0,           0.0,           0.0,           1.0]
}

/// Euler derajat (konvensi [`mat_rotation_deg`]: R = Rz*Ry*Rx)
/// dari matriks rotasi murni.
fn mat_to_euler_deg(m: &Mat4) -> V3 {
    // m[8] = -sin(y); m[9]/m[10] = cy*sx / cy*cx;
    // m[4]/m[0] = sz*cy / cz*cy.
    let sy = (-m[8]).clamp(-1.0, 1.0);
    let y = sy.asin();
    let (x, z) = if y.cos().abs() > 1e-9 {
        (m[9].atan2(m[10]), m[4].atan2(m[0]))
    } else {
        // Gimbal lock: kunci z = 0, x dari sisa matriks.
        (m[6].atan2(m[5]), 0.0)
    };
    [x.to_degrees(), y.to_degrees(), z.to_degrees()]
}

/// IK dua tulang: hitung rotasi Euler derajat untuk tulang `root`
/// dan `mid` (mid harus anak langsung root) supaya ujung (tail)
/// tulang mid mencapai `target` di ruang dunia rest.
///
/// Metode hukum kosinus: jarak target di-clamp ke jangkauan rantai
/// [|L1-L2|, L1+L2], jadi target di luar jangkauan menghasilkan
/// rantai lurus menunjuk target sejauh mungkin. `pole` (bila ada)
/// menentukan sisi tekukan sendi mid; tanpa pole, sisi tekukan
/// mengikuti arah rest tulang root. Hasil dikembalikan sebagai
/// peta nama tulang -> rotasi Euler derajat, siap dipasang sebagai
/// keyframe kanal `rot` track `bone:NAMA`. Diasumsikan tulang
/// leluhur root tidak berpose (matriks rest-nya identitas) dan
/// tidak ada `boneloc` aktif pada kedua tulang.
pub fn solve_two_bone_ik(anim: &Animation, root: &str, mid: &str,
                         target: V3, pole: Option<V3>)
    -> Result<HashMap<String, V3>, String> {
    let find = |name: &str| anim.bones.iter().find(|b| b.name == name)
        .ok_or_else(|| format!("ik: tulang '{}' tidak ada", name));
    let rb = find(root)?;
    let mb = find(mid)?;
    if mb.parent.as_deref() != Some(root) {
        return Err(format!(
            "ik: tulang '{}' bukan anak langsung '{}'", mid, root));
    }
    let a = rb.head;
    let (l1, l2) = (len(sub(mb.head, a)), len(sub(mb.tail, mb.head)));
    if l1 < 1e-12 || l2 < 1e-12 {
        return Err("ik: panjang tulang nol".to_string());
    }
    let u1 = scale(sub(mb.head, a), 1.0 / l1);
    let u2 = scale(sub(mb.tail, mb.head), 1.0 / l2);
    // Arah + jarak target ter-clamp ke jangkauan rantai.
    let to_target = sub(target, a);
    let dist_raw = len(to_target);
    let tdir = if dist_raw < 1e-12 { u1 }
               else { scale(to_target, 1.0 / dist_raw) };
    let dist = dist_raw.clamp((l1 - l2).abs().max(1e-9), l1 + l2);
    let clamped = add(a, scale(tdir, dist));
    // Sudut di root antara arah target dan tulang pertama.
    let cos_alpha = ((l1 * l1 + dist * dist - l2 * l2)
                     / (2.0 * l1 * dist)).clamp(-1.0, 1.0);
    let alpha = cos_alpha.acos();
    // Arah tekukan: komponen tegak lurus tdir dari pole (atau dari
    // arah rest u1 bila pole tidak ada / sejajar tdir).
    let bend_src = pole.map(|p| sub(p, a)).unwrap_or(u1);
    let perp_raw = sub(bend_src, scale(tdir, dot(bend_src, tdir)));
    let perp = if len(perp_raw) > 1e-12 {
        norm(perp_raw)
    } else {
        // Cadangan: tegak lurus tdir sembarang yang stabil.
        let helper = if tdir[2].abs() < 0.9 { [0.0, 0.0, 1.0] }
                     else { [1.0, 0.0, 0.0] };
        norm(cross(tdir, helper))
    };
    // Posisi sendi mid hasil dan arah tulang kedua.
    let d1 = add(scale(tdir, alpha.cos()), scale(perp, alpha.sin()));
    let joint = add(a, scale(d1, l1));
    let d2 = scale(sub(clamped, joint), 1.0 / l2);
    // Rotasi root memetakan u1 -> d1; rotasi mid (lokal, sebelum
    // rotasi root diterapkan hierarki) memetakan u2 -> R_root^-1 d2.
    let r_root = rotation_between(u1, d1);
    // Invers rotasi murni = transpose.
    let mut r_root_inv = mat_identity();
    for r in 0..3 {
        for c in 0..3 { r_root_inv[r * 4 + c] = r_root[c * 4 + r]; }
    }
    let d2_local = mat_apply(&r_root_inv, d2);
    let r_mid = rotation_between(u2, norm(d2_local));
    let mut out = HashMap::new();
    out.insert(root.to_string(), mat_to_euler_deg(&r_root));
    out.insert(mid.to_string(), mat_to_euler_deg(&r_mid));
    Ok(out)
}

/// Vertex objek setelah shape key + skinning (sebelum transform
/// objek/induk), pada frame tertentu.
fn deformed_vertices(scene: &Scene, obj: &Object, frame: f64,
                     bones: &HashMap<String, Mat4>) -> Vec<V3> {
    let anim = &scene.anim;
    let mut verts: Vec<V3> = match anim.shape_keys.iter()
        .find(|s| s.object == obj.name) {
        Some(set) if set.basis.len() == obj.mesh.vertices.len() => {
            let mut v = set.basis.clone();
            for (kname, kverts) in &set.keys {
                if kverts.len() != v.len() { continue; }
                let val = anim.sample(&obj.name,
                        &format!("shapekey:{}", kname), frame)
                    .and_then(|s| s.first().copied())
                    .unwrap_or_else(|| set.value_of(kname));
                if val != 0.0 {
                    for i in 0..v.len() {
                        v[i] = add(v[i],
                            scale(sub(kverts[i], set.basis[i]), val));
                    }
                }
            }
            v
        }
        _ => obj.mesh.vertices.clone(),
    };
    // Linear blend skinning.
    let obj_weights: Vec<&(String, String, Vec<f64>)> = anim.weights.iter()
        .filter(|(o, _, _)| o == &obj.name).collect();
    if !obj_weights.is_empty() && !bones.is_empty() {
        let src = verts.clone();
        for i in 0..verts.len() {
            let mut acc = [0.0; 3];
            let mut total = 0.0;
            for (_, bname, w) in &obj_weights {
                let wi = w.get(i).copied().unwrap_or(0.0);
                if wi == 0.0 { continue; }
                if let Some(m) = bones.get(bname.as_str()) {
                    acc = add(acc, scale(mat_apply(m, src[i]), wi));
                    total += wi;
                }
            }
            if total > 0.0 {
                // Bobot ternormalisasi; sisa bobot (<1) tetap di rest.
                verts[i] = if total >= 1.0 {
                    scale(acc, 1.0 / total)
                } else {
                    add(acc, scale(src[i], 1.0 - total))
                };
            }
        }
    }
    verts
}

/// Matriks dunia objek (transform sendiri + rantai induk).
fn object_world_matrix(scene: &Scene, name: &str, frame: f64,
                       depth: usize) -> Mat4 {
    if depth > 64 { return mat_identity(); }
    let anim = &scene.anim;
    let obj = match scene.get(name) {
        Some(o) => o,
        None => return mat_identity(),
    };
    let pivot = match anim.shape_keys.iter().find(|s| s.object == name) {
        Some(set) if !set.basis.is_empty() => centroid_of(&set.basis),
        _ => obj.mesh.centroid(),
    };
    let loc = anim.sample3(name, "loc", frame).unwrap_or([0.0; 3]);
    let rot = anim.sample3(name, "rot", frame).unwrap_or([0.0; 3]);
    let scl = anim.sample3(name, "scale", frame).unwrap_or([1.0; 3]);
    let local = mat_object(pivot, loc, rot, scl);
    match anim.parent_of(name) {
        Some(p) => {
            let pm = object_world_matrix(scene, p, frame, depth + 1);
            mat_mul(&pm, &local)
        }
        None => local,
    }
}

/// Scene pada frame tertentu: mesh terbake hasil animasi, kamera
/// hasil animasi. Scene asal tidak berubah; `anim` hasil dikosongkan
/// supaya tidak dievaluasi dua kali.
pub fn evaluate(scene: &Scene, frame: f64) -> Scene {
    let anim = &scene.anim;
    let f = anim.wrap_frame(frame);
    let bones = bone_matrices(anim, f);
    let mut out = scene.clone();
    out.anim = Animation::default();
    for obj in &mut out.objects {
        let src = scene.get(&obj.name).unwrap();
        let mut verts = deformed_vertices(scene, src, f, &bones);
        let m = object_world_matrix(scene, &obj.name, f, 0);
        for v in &mut verts { *v = mat_apply(&m, *v); }
        obj.mesh.vertices = verts;
        if let Some(tex) = anim.texture_at(&obj.name, f) {
            obj.texture = tex.clone();
        }
    }
    if let Some(p) = anim.sample3("camera", "loc", f) {
        out.camera.position = p;
    }
    if let Some(t) = anim.sample3("camera", "look", f) {
        out.camera.target = t;
    }
    if let Some(v) = anim.sample("camera", "fov", f) {
        if let Some(fov) = v.first() { out.camera.fov_deg = *fov; }
    }
    out
}

/// Dump F-curve satu target (semua kanal) sebagai teks.
pub fn fcurve_dump(anim: &Animation, target: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut any = false;
    for t in &anim.tracks {
        if t.target != target || t.keys.is_empty() { continue; }
        any = true;
        lines.push(format!("fcurve {} {} ({} keyframe):",
                           t.target, t.channel, t.keys.len()));
        for k in &t.keys {
            let vals: Vec<String> = k.values.iter()
                .map(|v| format!("{:.4}", v)).collect();
            lines.push(format!("  frame {:.1}: [{}] ease={}",
                               k.frame, vals.join(", "), k.ease.name()));
        }
    }
    if !any {
        lines.push(format!("fcurve {}: tidak ada keyframe", target));
    }
    lines
}

// ------------------------------------------------------ preset kamera

/// Preset orbit: kamera mengelilingi `center` dari sudut `from_deg`
/// ke `to_deg` (derajat, 0 = sumbu +X, berlawanan jarum jam dari
/// atas), radius bisa berubah radius0->radius1 (orbit+dolly),
/// tinggi height0->height1, look-at tetap `look`.
#[allow(clippy::too_many_arguments)]
pub fn camera_orbit(anim: &mut Animation, f0: f64, f1: f64,
                    center: V3, radius0: f64, radius1: f64,
                    height0: f64, height1: f64,
                    from_deg: f64, to_deg: f64, look: V3, ease: Ease) {
    // Keyframe rapat tiap frame supaya lintasan melengkung mulus
    // (interpolasi linear antar keyframe jauh akan memotong busur).
    let steps = ((f1 - f0).abs().ceil() as usize).max(1);
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let frame = f0 + (f1 - f0) * t;
        let e = ease.apply(t);
        let ang = (from_deg + (to_deg - from_deg) * e).to_radians();
        let r = radius0 + (radius1 - radius0) * e;
        let h = height0 + (height1 - height0) * e;
        let pos = [center[0] + r * ang.cos(),
                   center[1] + r * ang.sin(),
                   center[2] + h];
        anim.set_key("camera", "loc", frame, pos.to_vec(), Ease::Linear);
        anim.set_key("camera", "look", frame, look.to_vec(), Ease::Linear);
    }
}

/// Preset dolly: kamera bergerak lurus dari `from` ke `to`,
/// look-at tetap.
pub fn camera_dolly(anim: &mut Animation, f0: f64, f1: f64,
                    from: V3, to: V3, look: V3, ease: Ease) {
    anim.set_key("camera", "loc", f0, from.to_vec(), ease);
    anim.set_key("camera", "loc", f1, to.to_vec(), Ease::Linear);
    anim.set_key("camera", "look", f0, look.to_vec(), ease);
    anim.set_key("camera", "look", f1, look.to_vec(), Ease::Linear);
}

/// Preset pan: posisi + target kamera bergeser bersama sejauh delta.
pub fn camera_pan(anim: &mut Animation, f0: f64, f1: f64,
                  pos: V3, look: V3, delta: V3, ease: Ease) {
    anim.set_key("camera", "loc", f0, pos.to_vec(), ease);
    anim.set_key("camera", "loc", f1, add(pos, delta).to_vec(),
                 Ease::Linear);
    anim.set_key("camera", "look", f0, look.to_vec(), ease);
    anim.set_key("camera", "look", f1, add(look, delta).to_vec(),
                 Ease::Linear);
}

/// Preset zoom: fov berubah fov0 -> fov1 derajat.
pub fn camera_zoom(anim: &mut Animation, f0: f64, f1: f64,
                   fov0: f64, fov1: f64, ease: Ease) {
    anim.set_key("camera", "fov", f0, vec![fov0], ease);
    anim.set_key("camera", "fov", f1, vec![fov1], Ease::Linear);
}

// ------------------------------------------------------------ GIF

/// Encoder GIF animasi (GIF89a) ditulis dari nol: palet global
/// median-cut maks 256 warna dari semua frame, LZW, loop tak hingga.
/// Keterbatasan jujur: 256 warna, tanpa dithering.
pub fn encode_gif(frames: &[Image], fps: f64, exposure: f64) -> Vec<u8> {
    if frames.is_empty() { return Vec::new(); }
    let (w, h) = (frames[0].width, frames[0].height);
    let rgb_frames: Vec<Vec<u8>> = frames.iter()
        .map(|f| f.to_srgb_bytes(exposure)).collect();
    let palette = median_cut_palette(&rgb_frames, 256);
    let mut cache: HashMap<u32, u8> = HashMap::new();
    let mut nearest = |r: u8, g: u8, b: u8| -> u8 {
        let key = ((r as u32 >> 3) << 10) | ((g as u32 >> 3) << 5)
            | (b as u32 >> 3);
        if let Some(&i) = cache.get(&key) { return i; }
        let (mut best, mut best_d) = (0u8, u32::MAX);
        for (i, p) in palette.iter().enumerate() {
            let d = (r as i32 - p[0] as i32).pow(2) as u32
                + (g as i32 - p[1] as i32).pow(2) as u32
                + (b as i32 - p[2] as i32).pow(2) as u32;
            if d < best_d { best_d = d; best = i as u8; }
        }
        cache.insert(key, best);
        best
    };
    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"GIF89a");
    out.extend_from_slice(&(w as u16).to_le_bytes());
    out.extend_from_slice(&(h as u16).to_le_bytes());
    out.push(0xF7); // palet global 256 warna, resolusi warna 8 bit
    out.push(0);    // indeks latar
    out.push(0);    // aspek piksel
    for i in 0..256 {
        let p = palette.get(i).copied().unwrap_or([0, 0, 0]);
        out.extend_from_slice(&p);
    }
    // Loop tak hingga (NETSCAPE2.0).
    out.extend_from_slice(&[0x21, 0xFF, 11]);
    out.extend_from_slice(b"NETSCAPE2.0");
    out.extend_from_slice(&[3, 1, 0, 0, 0]);
    let delay = (100.0 / fps.max(1.0)).round().max(2.0) as u16;
    for rgb in &rgb_frames {
        // Graphic Control Extension.
        out.extend_from_slice(&[0x21, 0xF9, 4, 0]);
        out.extend_from_slice(&delay.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        // Image descriptor.
        out.push(0x2C);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(w as u16).to_le_bytes());
        out.extend_from_slice(&(h as u16).to_le_bytes());
        out.push(0);
        let indices: Vec<u8> = rgb.chunks_exact(3)
            .map(|p| nearest(p[0], p[1], p[2])).collect();
        out.push(8); // ukuran kode minimum LZW
        let compressed = gif_lzw(&indices, 8);
        for chunk in compressed.chunks(255) {
            out.push(chunk.len() as u8);
            out.extend_from_slice(chunk);
        }
        out.push(0); // terminator sub-blok
    }
    out.push(0x3B); // trailer
    out
}

fn median_cut_palette(frames: &[Vec<u8>], max_colors: usize)
    -> Vec<[u8; 3]> {
    // Sampel piksel (tiap piksel ke-3) supaya cepat.
    let mut samples: Vec<[u8; 3]> = Vec::new();
    for rgb in frames {
        for p in rgb.chunks_exact(9) {
            samples.push([p[0], p[1], p[2]]);
        }
    }
    if samples.is_empty() { return vec![[0, 0, 0]]; }
    let mut boxes: Vec<Vec<[u8; 3]>> = vec![samples];
    while boxes.len() < max_colors {
        // Belah kotak dengan rentang kanal terbesar.
        let mut best: Option<(usize, usize, u8)> = None;
        for (bi, b) in boxes.iter().enumerate() {
            if b.len() < 2 { continue; }
            for ch in 0..3 {
                let lo = b.iter().map(|p| p[ch]).min().unwrap();
                let hi = b.iter().map(|p| p[ch]).max().unwrap();
                let range = hi - lo;
                if best.map(|(_, _, r)| range > r).unwrap_or(true) {
                    best = Some((bi, ch, range));
                }
            }
        }
        let (bi, ch, _range) = match best {
            Some(v) if v.2 > 0 => v,
            _ => break,
        };
        let mut b = boxes.remove(bi);
        b.sort_by_key(|p| p[ch]);
        let mid = b.len() / 2;
        let right = b.split_off(mid);
        boxes.push(b);
        boxes.push(right);
    }
    boxes.iter().map(|b| {
        let n = b.len().max(1) as u32;
        let mut sum = [0u32; 3];
        for p in b { for k in 0..3 { sum[k] += p[k] as u32; } }
        [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]
    }).collect()
}

/// Kompresi LZW GIF (kode variabel, kamus maks 4096).
fn gif_lzw(indices: &[u8], min_code: u8) -> Vec<u8> {
    let clear = 1u16 << min_code;
    let eoi = clear + 1;
    let mut out: Vec<u8> = Vec::new();
    let mut bit_buf: u32 = 0;
    let mut bit_len: u32 = 0;
    let mut emit = |out: &mut Vec<u8>, code: u16, size: u32| {
        bit_buf |= (code as u32) << bit_len;
        bit_len += size;
        while bit_len >= 8 {
            out.push((bit_buf & 0xFF) as u8);
            bit_buf >>= 8;
            bit_len -= 8;
        }
    };
    let mut dict: HashMap<(u16, u8), u16> = HashMap::new();
    let mut next_code = eoi + 1;
    let mut code_size = min_code as u32 + 1;
    emit(&mut out, clear, code_size);
    if indices.is_empty() {
        emit(&mut out, eoi, code_size);
    } else {
        let mut prefix = indices[0] as u16;
        for &k in &indices[1..] {
            if let Some(&code) = dict.get(&(prefix, k)) {
                prefix = code;
            } else {
                emit(&mut out, prefix, code_size);
                if next_code < 4096 {
                    dict.insert((prefix, k), next_code);
                    next_code += 1;
                    if next_code > (1u16 << code_size) && code_size < 12 {
                        code_size += 1;
                    }
                } else {
                    emit(&mut out, clear, code_size);
                    dict.clear();
                    next_code = eoi + 1;
                    code_size = min_code as u32 + 1;
                }
                prefix = k as u16;
            }
        }
        emit(&mut out, prefix, code_size);
        emit(&mut out, eoi, code_size);
    }
    if bit_len > 0 { out.push((bit_buf & 0xFF) as u8); }
    out
}
