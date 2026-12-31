//! Tahap 6 (terakhir): shader node graph, geometry nodes,
//! compositor node, video sequencer, grease pencil 2D, motion
//! tracking, USD (USDA teks) + FBX ASCII import/export.
//! Semua versi teks/DSL, full Rust, std saja, clean-room.
//!
//! Keterbatasan jujur: node graph bukan editor GUI; shader
//! dievaluasi sebagai permukaan PBR (base/roughness/metallic/
//! emisi + perturbasi normal bump) di raster & path tracer.
//! FBX = ASCII subset (mesh+material), bukan binary proprietary.
//! Motion tracking = template matching skala kecil + estimasi
//! gerak kamera 2D (translasi/skala), bukan bundle adjustment 3D.
use crate::mesh::*;
use crate::render::{self, Image, RenderSettings};
use std::collections::HashMap;

// ---------------------------------------------------------- shader graph

/// Permukaan hasil evaluasi shader graph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub base: [f64; 3],
    pub roughness: f64,
    pub metallic: f64,
    pub emission: [f64; 3],
    /// Perturbasi normal dari node bump (vektor tangensial kecil).
    pub bump: V3,
}

impl Default for Surface {
    fn default() -> Self {
        Surface { base: [0.8; 3], roughness: 0.6, metallic: 0.0,
                  emission: [0.0; 3], bump: [0.0; 3] }
    }
}

/// Konteks shading untuk evaluasi node (fresnel/noise/bump).
#[derive(Clone, Copy, Debug)]
pub struct ShadeCtx {
    pub uv: [f64; 2],
    pub world: V3,
    pub normal: V3,
    pub view: V3,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShaderNodeKind {
    Principled { color: [f64; 3], roughness: f64, metallic: f64,
                 emission: [f64; 3] },
    Diffuse { color: [f64; 3], roughness: f64 },
    Glossy { color: [f64; 3], roughness: f64 },
    Emission { color: [f64; 3], strength: f64 },
    /// Campur dua permukaan; fac dari `fac_node` bila ada.
    Mix { a: String, b: String, fac: f64, fac_node: Option<String> },
    Fresnel { ior: f64 },
    Noise { scale: f64, color: [f64; 3], color2: [f64; 3] },
    Checker { scale: f64, color: [f64; 3], color2: [f64; 3] },
    /// Petakan luminansi input ke gradien warna a->b.
    ColorRamp { input: String, a: [f64; 3], b: [f64; 3] },
    /// Bungkus permukaan input dengan bump dari noise 3D posisi
    /// permukaan (bukan UV, jadi tanpa seam/garis kutub bola).
    Bump { input: String, strength: f64, scale: f64 },
    /// Warna konstan (dipakai ramp/mix fac bila perlu).
    Color { color: [f64; 3] },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShaderNode {
    pub id: String,
    pub kind: ShaderNodeKind,
}

/// Graph shader per objek: node bernama + satu node output.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShaderGraph {
    pub nodes: Vec<ShaderNode>,
    pub output: Option<String>,
}

enum SVal { Surf(Surface), Col([f64; 3]), Fac(f64) }

impl SVal {
    fn as_surface(&self) -> Surface {
        match self {
            SVal::Surf(s) => *s,
            SVal::Col(c) => Surface { base: *c, ..Surface::default() },
            SVal::Fac(f) => Surface { base: [*f; 3],
                                      ..Surface::default() },
        }
    }
    fn as_fac(&self) -> f64 {
        match self {
            SVal::Fac(f) => *f,
            SVal::Col(c) => (c[0] + c[1] + c[2]) / 3.0,
            SVal::Surf(s) => (s.base[0] + s.base[1] + s.base[2]) / 3.0,
        }
    }
}

impl ShaderGraph {
    pub fn set_node(&mut self, id: &str, kind: ShaderNodeKind) {
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
            n.kind = kind;
        } else {
            self.nodes.push(ShaderNode { id: id.to_string(), kind });
        }
    }
    fn get(&self, id: &str) -> Option<&ShaderNodeKind> {
        self.nodes.iter().find(|n| n.id == id).map(|n| &n.kind)
    }
    /// Evaluasi node output. None bila graph kosong/tak valid
    /// (renderer jatuh kembali ke material biasa).
    pub fn evaluate(&self, ctx: &ShadeCtx) -> Option<Surface> {
        let out = self.output.as_ref()?;
        let mut stack = Vec::new();
        self.eval(out, ctx, &mut stack).ok().map(|v| v.as_surface())
    }
    fn eval(&self, id: &str, ctx: &ShadeCtx, stack: &mut Vec<String>)
        -> Result<SVal, String> {
        if stack.iter().any(|s| s == id) {
            return Err(format!("shader graph siklus di node '{}'", id));
        }
        let kind = self.get(id)
            .ok_or_else(|| format!("node shader '{}' tidak ada", id))?;
        stack.push(id.to_string());
        let r = self.eval_kind(kind, ctx, stack);
        stack.pop();
        r
    }
    fn eval_kind(&self, kind: &ShaderNodeKind, ctx: &ShadeCtx,
                 stack: &mut Vec<String>) -> Result<SVal, String> {
        Ok(match kind {
            ShaderNodeKind::Principled { color, roughness, metallic,
                                         emission } =>
                SVal::Surf(Surface { base: *color, roughness: *roughness,
                    metallic: *metallic, emission: *emission,
                    bump: [0.0; 3] }),
            ShaderNodeKind::Diffuse { color, roughness } =>
                SVal::Surf(Surface { base: *color, roughness: *roughness,
                    metallic: 0.0, emission: [0.0; 3], bump: [0.0; 3] }),
            ShaderNodeKind::Glossy { color, roughness } =>
                SVal::Surf(Surface { base: *color, roughness: *roughness,
                    metallic: 1.0, emission: [0.0; 3], bump: [0.0; 3] }),
            ShaderNodeKind::Emission { color, strength } =>
                SVal::Surf(Surface { base: [0.0; 3], roughness: 1.0,
                    metallic: 0.0,
                    emission: [color[0] * strength, color[1] * strength,
                               color[2] * strength],
                    bump: [0.0; 3] }),
            ShaderNodeKind::Color { color } => SVal::Col(*color),
            ShaderNodeKind::Fresnel { ior } => {
                let f0 = ((ior - 1.0) / (ior + 1.0)).powi(2);
                let cos = dot(norm(ctx.normal), norm(ctx.view))
                    .clamp(0.0, 1.0);
                SVal::Fac(f0 + (1.0 - f0) * (1.0 - cos).powi(5))
            }
            ShaderNodeKind::Noise { scale, color, color2 } => {
                // Noise 3D dari posisi permukaan (world/object
                // space), bukan UV 2D: UV bola punya seam u=0/1
                // dan pemadatan kutub yang membuat pola bergaris
                // serta terputus di seam. `scale` = frekuensi per
                // satuan dunia. Checker tetap UV (memang tekstur).
                let t = render::surface_noise(ctx.world, *scale);
                SVal::Col([color[0] * (1.0 - t) + color2[0] * t,
                           color[1] * (1.0 - t) + color2[1] * t,
                           color[2] * (1.0 - t) + color2[2] * t])
            }
            ShaderNodeKind::Checker { scale, color, color2 } => {
                let cell = (ctx.uv[0] * scale).floor() as i64
                    + (ctx.uv[1] * scale).floor() as i64;
                SVal::Col(if cell.rem_euclid(2) == 0 { *color }
                          else { *color2 })
            }
            ShaderNodeKind::ColorRamp { input, a, b } => {
                let t = self.eval(input, ctx, stack)?.as_fac()
                    .clamp(0.0, 1.0);
                SVal::Col([a[0] * (1.0 - t) + b[0] * t,
                           a[1] * (1.0 - t) + b[1] * t,
                           a[2] * (1.0 - t) + b[2] * t])
            }
            ShaderNodeKind::Mix { a, b, fac, fac_node } => {
                let sa = self.eval(a, ctx, stack)?.as_surface();
                let sb = self.eval(b, ctx, stack)?.as_surface();
                let f = match fac_node {
                    Some(n) => self.eval(n, ctx, stack)?.as_fac(),
                    None => *fac,
                }.clamp(0.0, 1.0);
                let mix3 = |x: [f64; 3], y: [f64; 3]|
                    [x[0] * (1.0 - f) + y[0] * f,
                     x[1] * (1.0 - f) + y[1] * f,
                     x[2] * (1.0 - f) + y[2] * f];
                SVal::Surf(Surface {
                    base: mix3(sa.base, sb.base),
                    roughness: sa.roughness * (1.0 - f)
                        + sb.roughness * f,
                    metallic: sa.metallic * (1.0 - f) + sb.metallic * f,
                    emission: mix3(sa.emission, sb.emission),
                    bump: mix3(sa.bump, sb.bump),
                })
            }
            ShaderNodeKind::Bump { input, strength, scale: bscale } => {
                let mut s = self.eval(input, ctx, stack)?.as_surface();
                // Bump dari gradien noise 3D posisi permukaan.
                // Dulu: beda hingga UV e=0,01 TANPA dibagi 2e,
                // jadi perturbasi ~50x terlalu kecil (strength
                // 0,8 -> tilt normal RMS <1 derajat, tak terlihat)
                // dan ikut seam/pemadatan UV bola.
                // Sekarang tinggi h = A * fbm3(world, scale) dengan
                // amplitudo A=0,12 satuan dunia; perturbasi =
                // -strength * gradien tangensial h. Gradien dihitung
                // beda hingga tengah 3D lalu diproyeksikan ke bidang
                // singgung. Strength 0,8 scale 6 -> tilt RMS belasan
                // derajat (terlihat, masih wajar); scale kecil =
                // gundukan lebar landai, scale besar = slope curam
                // pada amplitudo sama, sesuai fisika bump.
                let sc = bscale.abs().max(1e-3);
                let e = 0.02 / sc;
                let h = |p: V3| crate::perbaikan3::fbm3(p, sc);
                let mut grad = [0.0; 3];
                for k in 0..3 {
                    let mut pp = ctx.world;
                    let mut pm = ctx.world;
                    pp[k] += e;
                    pm[k] -= e;
                    grad[k] = (h(pp) - h(pm)) / (2.0 * e);
                }
                let n = norm(ctx.normal);
                let grad_t = sub(grad, scale(n, dot(grad, n)));
                let mut pert = scale(grad_t, -strength * 0.12);
                // Soft-cap |perturbasi| < 1 (tilt <45 derajat)
                // supaya scale/strength ekstrem tidak membalik
                // normal; di daerah normal cap hampir tak terasa.
                let m = len(pert);
                if m > 1e-12 {
                    pert = scale(pert, (m / 1.0).tanh() / m);
                }
                s.bump = add(s.bump, pert);
                SVal::Surf(s)
            }
        })
    }
    pub fn describe(&self) -> String {
        let mut s = format!("{} node, output={}",
            self.nodes.len(), self.output.as_deref().unwrap_or("-"));
        for n in &self.nodes {
            s.push_str(&format!("\n  {}: {:?}", n.id,
                std::mem::discriminant(&n.kind)));
        }
        s
    }
}

// -------------------------------------------------------- geometry nodes

#[derive(Clone, Debug, PartialEq)]
pub enum GeoNodeKind {
    /// Mesh dari objek scene yang sudah ada.
    Input { object: String },
    /// Titik tersebar di permukaan mesh input (acak deterministik).
    Distribute { input: String, count: usize, seed: u64 },
    /// Grid titik di bidang XY.
    Grid { nx: usize, ny: usize, spacing: f64, z: f64 },
    /// Instance objek di tiap titik.
    Instance { points: String, object: String, scale: f64,
               random_scale: f64, seed: u64 },
    Transform { input: String, move_: V3, rotate: V3, scale: V3 },
    Join { a: String, b: String },
    Boolean { a: String, b: String, op: String },
    Extrude { input: String, dist: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct GeoNode { pub id: String, pub kind: GeoNodeKind }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GeoGraph {
    pub nodes: Vec<GeoNode>,
    pub output: Option<String>,
}

enum GVal { Mesh(Mesh), Points(Vec<V3>) }

fn hash01(seed: u64, i: u64) -> f64 {
    let mut x = seed ^ i.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 33; x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    x ^= x >> 33; x = x.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    x ^= x >> 33;
    (x >> 11) as f64 / (1u64 << 53) as f64
}

impl GeoGraph {
    pub fn set_node(&mut self, id: &str, kind: GeoNodeKind) {
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
            n.kind = kind;
        } else {
            self.nodes.push(GeoNode { id: id.to_string(), kind });
        }
    }
    /// Evaluasi graph menjadi mesh hasil. `lookup` mengambil mesh
    /// objek scene berdasarkan nama.
    pub fn evaluate(&self, lookup: &dyn Fn(&str) -> Option<Mesh>)
        -> Result<Mesh, String> {
        let out = self.output.clone()
            .ok_or("geometry nodes: output belum diset")?;
        let mut stack = Vec::new();
        match self.eval(&out, lookup, &mut stack)? {
            GVal::Mesh(m) => Ok(m),
            GVal::Points(_) =>
                Err("geometry nodes: output berupa titik, bukan mesh \
                     (tambah node instance)".into()),
        }
    }
    fn eval(&self, id: &str, lookup: &dyn Fn(&str) -> Option<Mesh>,
            stack: &mut Vec<String>) -> Result<GVal, String> {
        if stack.iter().any(|s| s == id) {
            return Err(format!("geometry nodes siklus di '{}'", id));
        }
        let node = self.nodes.iter().find(|n| n.id == id)
            .ok_or_else(|| format!("node geometri '{}' tidak ada", id))?;
        stack.push(id.to_string());
        let r = self.eval_kind(&node.kind, lookup, stack);
        stack.pop();
        r
    }
    fn eval_mesh(&self, id: &str, lookup: &dyn Fn(&str) -> Option<Mesh>,
                 stack: &mut Vec<String>) -> Result<Mesh, String> {
        match self.eval(id, lookup, stack)? {
            GVal::Mesh(m) => Ok(m),
            GVal::Points(_) =>
                Err(format!("node '{}' berupa titik, butuh mesh", id)),
        }
    }
    fn eval_kind(&self, kind: &GeoNodeKind,
                 lookup: &dyn Fn(&str) -> Option<Mesh>,
                 stack: &mut Vec<String>) -> Result<GVal, String> {
        Ok(match kind {
            GeoNodeKind::Input { object } => GVal::Mesh(
                lookup(object).ok_or_else(||
                    format!("objek input '{}' tidak ada", object))?),
            GeoNodeKind::Grid { nx, ny, spacing, z } => {
                let mut pts = Vec::new();
                for j in 0..*ny { for i in 0..*nx {
                    pts.push([(i as f64 - (*nx as f64 - 1.0) / 2.0)
                                  * spacing,
                              (j as f64 - (*ny as f64 - 1.0) / 2.0)
                                  * spacing, *z]);
                } }
                GVal::Points(pts)
            }
            GeoNodeKind::Distribute { input, count, seed } => {
                let m = self.eval_mesh(input, lookup, stack)?;
                if m.faces.is_empty() {
                    return Err("distribute: mesh input kosong".into());
                }
                // Pilih face berbobot luas, titik barycentric acak.
                let mut areas = Vec::with_capacity(m.faces.len());
                let mut total = 0.0;
                for f in &m.faces {
                    let (a, b, c) = (m.vertices[f[0] as usize],
                                     m.vertices[f[1] as usize],
                                     m.vertices[f[2] as usize]);
                    let ar = 0.5 * len(cross(sub(b, a), sub(c, a)));
                    total += ar; areas.push(total);
                }
                let mut pts = Vec::with_capacity(*count);
                for i in 0..*count {
                    let r = hash01(*seed, i as u64 * 3) * total;
                    let fi = areas.iter().position(|&a| a >= r)
                        .unwrap_or(areas.len() - 1);
                    let f = m.faces[fi];
                    let (a, b, c) = (m.vertices[f[0] as usize],
                                     m.vertices[f[1] as usize],
                                     m.vertices[f[2] as usize]);
                    let (mut u, mut v) = (hash01(*seed, i as u64 * 3 + 1),
                                          hash01(*seed, i as u64 * 3 + 2));
                    if u + v > 1.0 { u = 1.0 - u; v = 1.0 - v; }
                    pts.push(add(a, add(scale(sub(b, a), u),
                                        scale(sub(c, a), v))));
                }
                GVal::Points(pts)
            }
            GeoNodeKind::Instance { points, object, scale: iscale,
                                    random_scale, seed } => {
                let pts = match self.eval(points, lookup, stack)? {
                    GVal::Points(p) => p,
                    GVal::Mesh(_) => return Err(format!(
                        "node '{}' berupa mesh, butuh titik", points)),
                };
                let src = lookup(object).ok_or_else(||
                    format!("objek instance '{}' tidak ada", object))?;
                let c = src.centroid();
                let mut out = Mesh::new(object);
                for (i, p) in pts.iter().enumerate() {
                    let s = iscale * (1.0 + random_scale
                        * (hash01(*seed, i as u64) - 0.5) * 2.0);
                    let mut m = src.clone();
                    m.translate(scale(c, -1.0));
                    m.scale_xyz([s, s, s]);
                    m.translate(*p);
                    out.merge(&m);
                }
                GVal::Mesh(out)
            }
            GeoNodeKind::Transform { input, move_, rotate, scale: sc } => {
                let mut m = self.eval_mesh(input, lookup, stack)?;
                let c = m.centroid();
                m.translate(scale(c, -1.0));
                m.scale_xyz(*sc);
                m.rotate_deg(*rotate);
                m.translate(add(c, *move_));
                GVal::Mesh(m)
            }
            GeoNodeKind::Join { a, b } => {
                let mut m = self.eval_mesh(a, lookup, stack)?;
                m.merge(&self.eval_mesh(b, lookup, stack)?);
                GVal::Mesh(m)
            }
            GeoNodeKind::Boolean { a, b, op } => {
                let ma = self.eval_mesh(a, lookup, stack)?;
                let mb = self.eval_mesh(b, lookup, stack)?;
                let op = match op.as_str() {
                    "union" => crate::csg::BoolOp::Union,
                    "difference" => crate::csg::BoolOp::Difference,
                    "intersect" => crate::csg::BoolOp::Intersect,
                    other => return Err(format!(
                        "boolean geometry nodes: op '{}' tidak dikenal",
                        other)),
                };
                GVal::Mesh(crate::csg::boolean(&ma, &mb, op, "geonodes"))
            }
            GeoNodeKind::Extrude { input, dist } => {
                let mut m = self.eval_mesh(input, lookup, stack)?;
                crate::ops::extrude(&mut m, *dist, crate::ops::Axis::Z)?;
                GVal::Mesh(m)
            }
        })
    }
}

// ------------------------------------------------------------ compositor

/// Gambar komposit RGB + alpha per piksel.
#[derive(Clone, Debug)]
pub struct CompImage {
    pub img: Image,
    pub alpha: Vec<f64>,
}

impl CompImage {
    pub fn solid(w: usize, h: usize, color: [f64; 3], alpha: f64) -> Self {
        CompImage { img: Image::new(w, h, color),
                    alpha: vec![alpha; w * h] }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum CompNodeKind {
    /// Render scene saat ini; alpha dari beda terhadap latar.
    Render { pathtrace: bool, width: usize, height: usize,
             samples: usize },
    Blur { input: String, radius: usize },
    Glare { input: String, threshold: f64, strength: f64,
            radius: usize },
    ColorBalance { input: String, lift: f64, gamma: f64, gain: f64 },
    Vignette { input: String, strength: f64 },
    AlphaOver { bg: String, fg: String, opacity: f64 },
    /// Chroma keying (perbaikan4): alpha dari jarak warna ke
    /// `key`, `tolerance` = jarak yang masih transparan penuh,
    /// `feather` = lebar transisi alpha, `spill` 0..1 =
    /// kekuatan supresi tumpahan warna kunci. Lihat
    /// [`chroma_key`].
    ChromaKey { input: String, key: [f64; 3], tolerance: f64,
                feather: f64, spill: f64 },
    /// Distorsi lensa radial (perbaikan4): k1/k2 model
    /// r' = r(1 + k1 r^2 + k2 r^4) pada sampling invers;
    /// k1 > 0 barrel, k1 < 0 pincushion. Lihat
    /// [`lens_distortion`].
    LensDistortion { input: String, k1: f64, k2: f64 },
    /// Layer grease pencil (stroke frame tertentu / semua).
    Grease { width: usize, height: usize, frame: Option<f64> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompNode { pub id: String, pub kind: CompNodeKind }

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompGraph {
    pub nodes: Vec<CompNode>,
    pub output: Option<String>,
}

/// Bloom/glare compositor sebagai fungsi langsung (dipakai node
/// comp glare dan opsi `bloom` renderanim): piksel di atas
/// threshold di-blur dua kali lalu ditambahkan sebesar strength.
pub fn apply_glare(img: &Image, threshold: f64, strength: f64,
                   radius: usize) -> Image {
    let mut bright = Image::new(img.width, img.height, [0.0; 3]);
    for (i, p) in img.pixels.iter().enumerate() {
        let l = (p[0] + p[1] + p[2]) / 3.0;
        if l > threshold {
            let s = (l - threshold) / l.max(1e-6);
            bright.pixels[i] = [p[0] * s, p[1] * s, p[2] * s];
        }
    }
    let glow = box_blur(&box_blur(&bright, radius), radius);
    let mut out = img.clone();
    for i in 0..out.pixels.len() {
        for k in 0..3 {
            out.pixels[i][k] += glow.pixels[i][k] * strength;
        }
    }
    out
}

fn box_blur(img: &Image, radius: usize) -> Image {
    if radius == 0 { return img.clone(); }
    let (w, h) = (img.width, img.height);
    let mut tmp = Image::new(w, h, [0.0; 3]);
    let r = radius as i64;
    for y in 0..h { for x in 0..w {
        let mut acc = [0.0; 3]; let mut n = 0.0;
        for dx in -r..=r {
            let xx = (x as i64 + dx).clamp(0, w as i64 - 1) as usize;
            let p = img.pixel(xx, y);
            for k in 0..3 { acc[k] += p[k]; }
            n += 1.0;
        }
        tmp.pixels[y * w + x] = [acc[0] / n, acc[1] / n, acc[2] / n];
    } }
    let mut out = Image::new(w, h, [0.0; 3]);
    for y in 0..h { for x in 0..w {
        let mut acc = [0.0; 3]; let mut n = 0.0;
        for dy in -r..=r {
            let yy = (y as i64 + dy).clamp(0, h as i64 - 1) as usize;
            let p = tmp.pixel(x, yy);
            for k in 0..3 { acc[k] += p[k]; }
            n += 1.0;
        }
        out.pixels[y * w + x] = [acc[0] / n, acc[1] / n, acc[2] / n];
    } }
    out
}

/// Alpha chroma key satu piksel: 0 bila jarak RGB ke warna
/// kunci <= `tolerance`, 1 bila >= `tolerance + feather`,
/// smoothstep di antaranya. `feather` <= 0 = tepi keras.
pub fn chroma_key_alpha(pixel: [f64; 3], key: [f64; 3],
                        tolerance: f64, feather: f64) -> f64 {
    let d = ((pixel[0] - key[0]).powi(2)
        + (pixel[1] - key[1]).powi(2)
        + (pixel[2] - key[2]).powi(2)).sqrt();
    let tol = tolerance.max(0.0);
    if feather <= 0.0 {
        return if d <= tol { 0.0 } else { 1.0 };
    }
    let t = ((d - tol) / feather).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Chroma keying gambar (perbaikan4): alpha dari
/// [`chroma_key_alpha`], plus spill suppression sederhana —
/// kanal dominan warna kunci (mis. hijau pada green screen)
/// diturunkan menuju maksimum dua kanal lain sebesar faktor
/// `spill` (0 = mati, 1 = kanal dominan tidak pernah melebihi
/// kanal lain terbesar), supaya tepi foreground tidak kehijauan.
/// Warna piksel transparan penuh tetap di-despill (tidak
/// terlihat setelah AlphaOver). Alpha masukan [`Image`] tidak
/// dipakai; untuk node graph alpha digabung di eval.
pub fn chroma_key(img: &Image, key: [f64; 3], tolerance: f64,
                  feather: f64, spill: f64) -> CompImage {
    let spill = spill.clamp(0.0, 1.0);
    // Kanal dominan kunci; spill hanya masuk akal bila kunci
    // memang punya satu kanal yang jelas dominan.
    let dom = (0..3).max_by(|&a, &b| {
        key[a].partial_cmp(&key[b]).unwrap_or(std::cmp::Ordering::Equal)
    }).unwrap_or(1);
    let others_max_key = (0..3).filter(|&k| k != dom)
        .map(|k| key[k]).fold(f64::NEG_INFINITY, f64::max);
    let despill = spill > 0.0 && key[dom] > others_max_key + 0.05;
    let mut out = img.clone();
    let mut alpha = vec![0.0; img.pixels.len()];
    for (i, px) in img.pixels.iter().enumerate() {
        alpha[i] = chroma_key_alpha(*px, key, tolerance, feather);
        if despill {
            let other = (0..3).filter(|&k| k != dom)
                .map(|k| px[k]).fold(f64::NEG_INFINITY, f64::max);
            let excess = (px[dom] - other).max(0.0);
            out.pixels[i][dom] = px[dom] - spill * excess;
        }
    }
    out.alpha = alpha.clone();
    CompImage { img: out, alpha }
}

/// Sampling bilinear gambar+alpha di koordinat piksel kontinu;
/// di luar gambar = hitam transparan.
fn sample_bilinear(img: &Image, alpha: &[f64], x: f64, y: f64)
    -> ([f64; 3], f64) {
    let (w, h) = (img.width as i64, img.height as i64);
    if w == 0 || h == 0 || x < -0.5 || y < -0.5
        || x > w as f64 - 0.5 || y > h as f64 - 0.5 {
        return ([0.0; 3], 0.0);
    }
    let x0 = x.floor() as i64;
    let y0 = y.floor() as i64;
    let (fx, fy) = (x - x0 as f64, y - y0 as f64);
    let mut col = [0.0; 3];
    let mut a = 0.0;
    for (dx, dy, wgt) in [(0, 0, (1.0 - fx) * (1.0 - fy)),
                           (1, 0, fx * (1.0 - fy)),
                           (0, 1, (1.0 - fx) * fy),
                           (1, 1, fx * fy)] {
        let (xx, yy) = (x0 + dx, y0 + dy);
        if xx < 0 || yy < 0 || xx >= w || yy >= h { continue; }
        let i = yy as usize * img.width + xx as usize;
        for k in 0..3 { col[k] += img.pixels[i][k] * wgt; }
        a += alpha.get(i).copied().unwrap_or(1.0) * wgt;
    }
    (col, a)
}

/// Distorsi lensa radial (perbaikan4) pada CompImage: tiap
/// piksel keluaran di koordinat ternormalisasi isotropik
/// (u, v) (pusat gambar = 0, sisi pendek = +/-1) menyampling
/// masukan di (u, v) * (1 + k1 r^2 + k2 r^4), r^2 = u^2+v^2,
/// bilinear. k1 > 0 = barrel (tengah membesar, sudut tertarik
/// masuk / menyampling keluar gambar jadi transparan di sudut),
/// k1 < 0 = pincushion (isi terdorong ke tepi). k1 = k2 = 0 =
/// identitas. Ini model distorsi satu arah untuk efek visual,
/// bukan kalibrasi lensa / undistort presisi.
pub fn lens_distortion_comp(ci: &CompImage, k1: f64, k2: f64)
    -> CompImage {
    let (w, h) = (ci.img.width, ci.img.height);
    let mut img = Image::new(w, h, [0.0; 3]);
    let mut alpha = vec![0.0; w * h];
    if w == 0 || h == 0 {
        return CompImage { img, alpha };
    }
    let (cx, cy) = ((w as f64 - 1.0) / 2.0, (h as f64 - 1.0) / 2.0);
    let s = (w.min(h) as f64) / 2.0;
    for y in 0..h { for x in 0..w {
        let (u, v) = ((x as f64 - cx) / s, (y as f64 - cy) / s);
        let r2 = u * u + v * v;
        let f = 1.0 + k1 * r2 + k2 * r2 * r2;
        let (col, a) = sample_bilinear(&ci.img, &ci.alpha,
                                       cx + u * f * s,
                                       cy + v * f * s);
        img.pixels[y * w + x] = col;
        alpha[y * w + x] = a;
    } }
    img.alpha = alpha.clone();
    CompImage { img, alpha }
}

/// [`lens_distortion_comp`] untuk [`Image`] polos (alpha
/// masukan dari `img.alpha`, hasil alpha ikut terdistorsi).
pub fn lens_distortion(img: &Image, k1: f64, k2: f64) -> Image {
    let alpha = if img.alpha.len() == img.pixels.len() {
        img.alpha.clone()
    } else { vec![1.0; img.pixels.len()] };
    lens_distortion_comp(&CompImage { img: img.clone(), alpha },
                         k1, k2).img
}

/// Parse node compositor perbaikan4 dari token DSL (tanpa id):
/// `chromakey <input> [key r g b] [tolerance t] [feather f]
/// [spill s]` dan `lensdistortion <input> [k1 v] [k2 v]`
/// (alias `lens`). Default: key hijau (0,1,0), tolerance 0.25,
/// feather 0.15, spill 0.8; k1 0.2, k2 0. Integrasi perintah
/// `comp node` di dsl.rs memakai helper ini.
pub fn parse_comp_node_kind(tokens: &[&str])
    -> Result<CompNodeKind, String> {
    let kind = tokens.first().copied()
        .ok_or("comp node: jenis kosong")?;
    let input = tokens.get(1).copied()
        .ok_or("comp node: butuh input")?.to_string();
    let opt = |name: &str| -> Option<f64> {
        tokens.windows(2).find(|w| w[0] == name)
            .and_then(|w| w[1].parse::<f64>().ok())
    };
    match kind {
        "chromakey" | "chroma" => {
            let key = match tokens.iter().position(|t| *t == "key") {
                Some(i) => {
                    let g = |j: usize| -> Result<f64, String> {
                        tokens.get(i + j)
                            .and_then(|t| t.parse::<f64>().ok())
                            .ok_or_else(|| "chromakey key butuh r g b"
                                .to_string())
                    };
                    [g(1)?, g(2)?, g(3)?]
                }
                None => [0.0, 1.0, 0.0],
            };
            Ok(CompNodeKind::ChromaKey {
                input, key,
                tolerance: opt("tolerance").unwrap_or(0.25),
                feather: opt("feather").unwrap_or(0.15),
                spill: opt("spill").unwrap_or(0.8),
            })
        }
        "lensdistortion" | "lens" => Ok(CompNodeKind::LensDistortion {
            input,
            k1: opt("k1").unwrap_or(0.2),
            k2: opt("k2").unwrap_or(0.0),
        }),
        other => Err(format!(
            "jenis node compositor perbaikan4 '{}' tidak dikenal \
             (chromakey/lensdistortion)", other)),
    }
}

impl CompGraph {
    pub fn set_node(&mut self, id: &str, kind: CompNodeKind) {
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
            n.kind = kind;
        } else {
            self.nodes.push(CompNode { id: id.to_string(), kind });
        }
    }
    pub fn evaluate(&self, scene: &Scene, grease: &[Stroke])
        -> Result<CompImage, String> {
        let out = self.output.clone()
            .ok_or("compositor: output belum diset")?;
        let mut stack = Vec::new();
        self.eval(&out, scene, grease, &mut stack)
    }
    fn eval(&self, id: &str, scene: &Scene, grease: &[Stroke],
            stack: &mut Vec<String>) -> Result<CompImage, String> {
        if stack.iter().any(|s| s == id) {
            return Err(format!("compositor siklus di '{}'", id));
        }
        let node = self.nodes.iter().find(|n| n.id == id)
            .ok_or_else(|| format!("node compositor '{}' tidak ada", id))?;
        stack.push(id.to_string());
        let r = self.eval_kind(&node.kind, scene, grease, stack);
        stack.pop();
        r
    }
    fn eval_kind(&self, kind: &CompNodeKind, scene: &Scene,
                 grease: &[Stroke], stack: &mut Vec<String>)
        -> Result<CompImage, String> {
        Ok(match kind {
            CompNodeKind::Render { pathtrace, width, height, samples } => {
                let mut st = RenderSettings::default();
                st.width = *width; st.height = *height;
                st.samples = *samples;
                let img = if *pathtrace {
                    render::render_pathtrace(scene, &st)
                } else { render::render_raster(scene, &st) };
                // Alpha cakupan sejati dari render (hit/coverage).
                let alpha = if img.alpha.len() == img.pixels.len() {
                    img.alpha.clone()
                } else { vec![1.0; img.pixels.len()] };
                CompImage { img, alpha }
            }
            CompNodeKind::Grease { width, height, frame } => {
                let mut ci = CompImage::solid(*width, *height,
                                              [0.0; 3], 0.0);
                draw_strokes(&mut ci, grease, *frame);
                ci
            }
            CompNodeKind::Blur { input, radius } => {
                let ci = self.eval(input, scene, grease, stack)?;
                CompImage { img: box_blur(&ci.img, *radius),
                            alpha: ci.alpha }
            }
            CompNodeKind::Glare { input, threshold, strength, radius } => {
                let ci = self.eval(input, scene, grease, stack)?;
                CompImage {
                    img: apply_glare(&ci.img, *threshold, *strength,
                                     *radius),
                    alpha: ci.alpha }
            }
            CompNodeKind::ColorBalance { input, lift, gamma, gain } => {
                let ci = self.eval(input, scene, grease, stack)?;
                let mut img = ci.img.clone();
                for p in &mut img.pixels {
                    for k in 0..3 {
                        p[k] = ((p[k] + lift).max(0.0)
                            .powf(1.0 / gamma.max(0.01))) * gain;
                    }
                }
                CompImage { img, alpha: ci.alpha }
            }
            CompNodeKind::Vignette { input, strength } => {
                let ci = self.eval(input, scene, grease, stack)?;
                let (w, h) = (ci.img.width, ci.img.height);
                let mut img = ci.img.clone();
                for y in 0..h { for x in 0..w {
                    let dx = (x as f64 / w as f64 - 0.5) * 2.0;
                    let dy = (y as f64 / h as f64 - 0.5) * 2.0;
                    let d = (dx * dx + dy * dy).sqrt() / std::f64::consts::SQRT_2;
                    let f = 1.0 - strength * d * d;
                    let p = &mut img.pixels[y * w + x];
                    for k in 0..3 { p[k] *= f.max(0.0); }
                } }
                CompImage { img, alpha: ci.alpha }
            }
            CompNodeKind::AlphaOver { bg, fg, opacity } => {
                let b = self.eval(bg, scene, grease, stack)?;
                let f = self.eval(fg, scene, grease, stack)?;
                if b.img.width != f.img.width
                    || b.img.height != f.img.height {
                    return Err("alphaover: ukuran bg/fg beda".into());
                }
                let mut img = b.img.clone();
                let mut alpha = b.alpha.clone();
                for i in 0..img.pixels.len() {
                    let a = (f.alpha[i] * opacity).clamp(0.0, 1.0);
                    for k in 0..3 {
                        img.pixels[i][k] = f.img.pixels[i][k] * a
                            + img.pixels[i][k] * (1.0 - a);
                    }
                    alpha[i] = a + alpha[i] * (1.0 - a);
                }
                CompImage { img, alpha }
            }
            CompNodeKind::ChromaKey { input, key, tolerance,
                                      feather, spill } => {
                let ci = self.eval(input, scene, grease, stack)?;
                let mut out = chroma_key(&ci.img, *key, *tolerance,
                                         *feather, *spill);
                for i in 0..out.alpha.len() {
                    out.alpha[i] *= ci.alpha.get(i)
                        .copied().unwrap_or(1.0);
                }
                out.img.alpha = out.alpha.clone();
                out
            }
            CompNodeKind::LensDistortion { input, k1, k2 } => {
                let ci = self.eval(input, scene, grease, stack)?;
                lens_distortion_comp(&ci, *k1, *k2)
            }
        })
    }
}

// ---------------------------------------------------------- grease pencil

/// Satu stroke 2D grease pencil. Koordinat ternormalisasi
/// 0..1 (x kanan, y bawah), lebar dalam piksel pada lebar 640.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub points: Vec<[f64; 2]>,
    pub width: f64,
    pub color: [f64; 3],
    pub fill: bool,
    /// Frame tempat stroke tampil (None = selalu tampil).
    pub frame: Option<f64>,
    /// Layer grease pencil: digambar urut layer menaik
    /// (layer besar di atas). Default 0.
    pub layer: i32,
    /// Pressure per titik (pengali ketebalan, 1.0 normal);
    /// kosong = semua 1.0.
    pub pressures: Vec<f64>,
    pub layer_visible: bool,
}
impl Default for Stroke {
    fn default() -> Self {
        Stroke { points: Vec::new(), width: 4.0, color: [1.0; 3],
                 fill: false, frame: None, layer: 0,
                 pressures: Vec::new(), layer_visible: true }
    }
}

fn dist_seg(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let t = if ab[0] == 0.0 && ab[1] == 0.0 { 0.0 } else {
        (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1])
            / (ab[0] * ab[0] + ab[1] * ab[1])).clamp(0.0, 1.0)
    };
    let q = [a[0] + ab[0] * t, a[1] + ab[1] * t];
    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt()
}

fn point_in_poly(p: [f64; 2], poly: &[[f64; 2]]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 { return false; }
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (poly[i][0], poly[i][1]);
        let (xj, yj) = (poly[j][0], poly[j][1]);
        if (yi > p[1]) != (yj > p[1])
            && p[0] < (xj - xi) * (p[1] - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Gambar stroke ke CompImage (alpha terisi sesuai cakupan).
pub fn draw_strokes(ci: &mut CompImage, strokes: &[Stroke],
                    frame: Option<f64>) {
    let (w, h) = (ci.img.width, ci.img.height);
    let scale = w as f64 / 640.0;
    let mut order: Vec<&Stroke> = strokes.iter()
        .filter(|s| s.layer_visible).collect();
    order.sort_by_key(|s| s.layer);
    for s in order {
        if let (Some(sf), Some(f)) = (s.frame, frame) {
            if (sf - f).abs() > 0.5 { continue; }
        }
        if s.points.is_empty() { continue; }
        let pts: Vec<[f64; 2]> = s.points.iter()
            .map(|p| [p[0] * w as f64, p[1] * h as f64]).collect();
        let max_pr = s.pressures.iter().cloned()
            .fold(1.0f64, f64::max).max(0.0);
        let half = (s.width * scale * max_pr / 2.0).max(0.5);
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &pts {
            for k in 0..2 { lo[k] = lo[k].min(p[k]); hi[k] = hi[k].max(p[k]); }
        }
        let x0 = (lo[0] - half - 1.0).floor().max(0.0) as usize;
        let y0 = (lo[1] - half - 1.0).floor().max(0.0) as usize;
        let x1 = ((hi[0] + half + 1.0).ceil() as usize).min(w - 1);
        let y1 = ((hi[1] + half + 1.0).ceil() as usize).min(h - 1);
        for y in y0..=y1 { for x in x0..=x1 {
            let p = [x as f64 + 0.5, y as f64 + 0.5];
            let seg_cov = pts.windows(2).enumerate().any(|(i, seg)| {
                let pa = s.pressures.get(i).copied().unwrap_or(1.0);
                let pb = s.pressures.get(i + 1).copied().unwrap_or(1.0);
                // Ketebalan bervariasi: pakai pressure terdekat
                // sepanjang segmen (aproksimasi dua ujung).
                let d = dist_seg(p, seg[0], seg[1]);
                let t = {
                    let ab = [seg[1][0] - seg[0][0], seg[1][1] - seg[0][1]];
                    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
                    if l2 <= 0.0 { 0.0 } else {
                        (((p[0] - seg[0][0]) * ab[0]
                          + (p[1] - seg[0][1]) * ab[1]) / l2)
                            .clamp(0.0, 1.0)
                    }
                };
                let pr = pa + (pb - pa) * t;
                d <= (s.width * scale * pr / 2.0).max(0.5)
            });
            let covered = (s.fill && point_in_poly(p, &pts))
                || seg_cov
                || (pts.len() == 1 && dist_seg(p, pts[0], pts[0]) <= half);
            if covered {
                let i = y * w + x;
                ci.img.pixels[i] = s.color;
                ci.alpha[i] = 1.0;
            }
        } }
    }
}

// --------------------------------------------------------- motion tracking

/// Muat gambar PPM/PNG sebagai Image linear sederhana (0..1).
/// PNG didecode decoder sendiri (perbaikan2_media), tanpa FFmpeg.
pub fn load_image_any(path: &str) -> Result<Image, String> {
    if path.to_lowercase().ends_with(".png") {
        let data = std::fs::read(path)
            .map_err(|e| format!("gagal baca {}: {}", path, e))?;
        let (width, height, rgba) =
            crate::perbaikan2_media::decode_png(&data)?;
        let pixels: Vec<[f64; 3]> = rgba.iter()
            .map(|p| [p[0], p[1], p[2]]).collect();
        let alpha: Vec<f64> = rgba.iter().map(|p| p[3]).collect();
        return Ok(Image { width, height, pixels, alpha });
    }
    match render::load_ppm(path)? {
        Texture::Image { width, height, pixels, .. } =>
            Ok(Image { width, height, pixels,
                       alpha: vec![1.0; width * height] }),
        _ => Err(format!("{} bukan gambar PPM valid", path)),
    }
}

fn luma(p: [f64; 3]) -> f64 { 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2] }

/// Lacak satu titik antar frame dengan template matching (SSD)
/// di jendela pencarian sekitar posisi sebelumnya. Posisi dalam
/// piksel. Mengembalikan posisi per frame + skor SSD terbaik.
pub fn track_point(frames: &[Image], start: [f64; 2],
                   template_r: usize, search_r: usize)
    -> Vec<([f64; 2], f64)> {
    if frames.is_empty() { return Vec::new(); }
    let mut pos = start;
    let mut out = vec![(pos, 0.0)];
    let tr = template_r as i64;
    for pair in frames.windows(2) {
        let (prev, cur) = (&pair[0], &pair[1]);
        let (cx, cy) = (pos[0].round() as i64, pos[1].round() as i64);
        let mut best = (pos, f64::INFINITY);
        let sr = search_r as i64;
        for dy in -sr..=sr { for dx in -sr..=sr {
            let (nx, ny) = (cx + dx, cy + dy);
            if nx - tr < 0 || ny - tr < 0
                || nx + tr >= cur.width as i64
                || ny + tr >= cur.height as i64 { continue; }
            let mut ssd = 0.0; let mut n = 0.0;
            for ty in -tr..=tr { for tx in -tr..=tr {
                let (px, py) = (cx + tx, cy + ty);
                if px < 0 || py < 0 || px >= prev.width as i64
                    || py >= prev.height as i64 { continue; }
                let a = luma(prev.pixel(px as usize, py as usize));
                let b = luma(cur.pixel((nx + tx) as usize,
                                       (ny + ty) as usize));
                ssd += (a - b) * (a - b); n += 1.0;
            } }
            if n > 0.0 && ssd / n < best.1 {
                best = ([nx as f64, ny as f64], ssd / n);
            }
        } }
        pos = best.0;
        out.push(best);
    }
    out
}

/// Estimasi gerak kamera 2D kasar dari titik-titik terlacak:
/// translasi rata-rata + skala dari perubahan jarak antar titik.
/// Mengembalikan (dx, dy, skala) frame terakhir vs pertama.
pub fn estimate_camera_motion(tracks: &[Vec<([f64; 2], f64)>])
    -> (f64, f64, f64) {
    if tracks.is_empty() || tracks[0].is_empty() {
        return (0.0, 0.0, 1.0);
    }
    let (mut dx, mut dy) = (0.0, 0.0);
    for t in tracks {
        dx += t.last().unwrap().0[0] - t[0].0[0];
        dy += t.last().unwrap().0[1] - t[0].0[1];
    }
    dx /= tracks.len() as f64; dy /= tracks.len() as f64;
    let mut scale = 1.0;
    if tracks.len() >= 2 {
        let d0 = dist2(tracks[0][0].0, tracks[1][0].0);
        let d1 = dist2(tracks[0].last().unwrap().0,
                       tracks[1].last().unwrap().0);
        if d0 > 1e-6 { scale = d1 / d0; }
    }
    (dx, dy, scale)
}

fn dist2(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

// ------------------------------------------------------------------- USD

fn usd_name(s: &str) -> String {
    let mut out: String = s.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if out.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) {
        out = format!("_{}", out);
    }
    out
}

/// Export scene ke USDA teks: mesh (points, faceVertexIndices,
/// normals, uv), material UsdPreviewSurface, kamera.
pub fn to_usda(scene: &Scene) -> String {
    let mut s = String::from(
        "#usda 1.0\n(\n    defaultPrim = \"World\"\n    upAxis = \"Z\"\n)\n\ndef Xform \"World\"\n{\n");
    for o in &scene.objects {
        let name = usd_name(&o.name);
        s.push_str(&format!("    def Mesh \"{}\"\n    {{\n", name));
        s.push_str("        float3[] extent = [(-1, -1, -1), (1, 1, 1)]\n");
        s.push_str("        int[] faceVertexCounts = [");
        s.push_str(&vec!["3"; o.mesh.faces.len()].join(", "));
        s.push_str("]\n        int[] faceVertexIndices = [");
        let idx: Vec<String> = o.mesh.faces.iter()
            .flat_map(|f| f.iter().map(|i| i.to_string())).collect();
        s.push_str(&idx.join(", "));
        s.push_str("]\n        point3f[] points = [");
        let pts: Vec<String> = o.mesh.vertices.iter()
            .map(|v| format!("({:.6}, {:.6}, {:.6})", v[0], v[1], v[2]))
            .collect();
        s.push_str(&pts.join(", "));
        s.push_str("]\n");
        let normals = o.mesh.vertex_normals();
        s.push_str("        normal3f[] normals = [");
        let ns: Vec<String> = normals.iter()
            .map(|v| format!("({:.6}, {:.6}, {:.6})", v[0], v[1], v[2]))
            .collect();
        s.push_str(&ns.join(", "));
        s.push_str("] (\n            interpolation = \"vertex\"\n        )\n");
        if o.mesh.uvs.len() == o.mesh.vertices.len() && !o.mesh.uvs.is_empty() {
            s.push_str("        texCoord2f[] primvars:st = [");
            let uvs: Vec<String> = o.mesh.uvs.iter()
                .map(|u| format!("({:.6}, {:.6})", u[0], u[1])).collect();
            s.push_str(&uvs.join(", "));
            s.push_str("] (\n            interpolation = \"vertex\"\n        )\n");
        }
        s.push_str(&format!(
            "        rel material:binding = </World/{}_material>\n    }}\n",
            name));
        s.push_str(&format!(
            "    def Material \"{}_material\"\n    {{\n        \
             token outputs:surface.connect = \
             </World/{}_material/Preview.outputs:surface>\n        \
             def Shader \"Preview\"\n        {{\n            \
             uniform token info:id = \"UsdPreviewSurface\"\n            \
             color3f inputs:diffuseColor = ({:.4}, {:.4}, {:.4})\n            \
             float inputs:roughness = {:.4}\n            \
             float inputs:metallic = {:.4}\n            \
             color3f inputs:emissiveColor = ({:.4}, {:.4}, {:.4})\n            \
             token outputs:surface\n        }}\n    }}\n",
            name, name, o.color[0], o.color[1], o.color[2],
            o.roughness, o.metallic,
            o.emission[0], o.emission[1], o.emission[2]));
    }
    let c = &scene.camera;
    s.push_str(&format!(
        "    def Camera \"Camera\"\n    {{\n        \
         float focalLength = {:.3}\n        \
         double3 xformOp:translate = ({:.6}, {:.6}, {:.6})\n        \
         uniform token[] xformOpOrder = [\"xformOp:translate\"]\n        \
         # sculpta:lookAt = ({:.6}, {:.6}, {:.6}) fov = {:.3}\n    }}\n",
        18.0 / (c.fov_deg.to_radians() / 2.0).tan(),
        c.position[0], c.position[1], c.position[2],
        c.target[0], c.target[1], c.target[2], c.fov_deg));
    s.push_str("}\n");
    s
}

fn parse_floats(s: &str) -> Vec<f64> {
    s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'
                         || c == 'e' || c == 'E' || c == '+'))
        .filter(|t| !t.is_empty() && *t != "-" && *t != "+")
        .filter_map(|t| t.parse::<f64>().ok())
        .collect()
}

fn bracket<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let p = text.find(key)?;
    let rest = &text[p + key.len()..];
    let a = rest.find('[')?;
    let b = rest.find(']')?;
    Some(&rest[a + 1..b])
}

/// Import USDA teks (subset yang ditulis [`to_usda`] + file
/// sederhana sejenis): mesh, material diffuse/roughness/metallic,
/// kamera translate. Mengembalikan (objek, kamera bila ada).
pub fn from_usda(text: &str) -> Result<(Vec<Object>, Option<Camera>), String> {
    if !text.contains("#usda") && !text.contains("def ") {
        return Err("bukan file USDA teks".into());
    }
    let mut objects = Vec::new();
    let mut materials: HashMap<String, ([f64; 3], f64, f64, [f64; 3])> =
        HashMap::new();
    // Material dulu (nama prim material -> parameter).
    for chunk in text.split("def Material \"").skip(1) {
        let name = chunk.split('"').next().unwrap_or("").to_string();
        let get3 = |key: &str| -> [f64; 3] {
            match chunk.find(key) {
                Some(p) => {
                    let f = parse_floats(&chunk[p + key.len()..]
                        .split(')').next().unwrap_or(""));
                    if f.len() >= 3 { [f[0], f[1], f[2]] } else { [0.8; 3] }
                }
                None => [0.8; 3],
            }
        };
        let get1 = |key: &str, d: f64| -> f64 {
            match chunk.find(key) {
                Some(p) => parse_floats(&chunk[p + key.len()..]
                    .split('\n').next().unwrap_or(""))
                    .first().copied().unwrap_or(d),
                None => d,
            }
        };
        materials.insert(name, (get3("inputs:diffuseColor"),
            get1("inputs:roughness", 0.6), get1("inputs:metallic", 0.0),
            get3("inputs:emissiveColor")));
    }
    for chunk in text.split("def Mesh \"").skip(1) {
        let name = chunk.split('"').next().unwrap_or("mesh").to_string();
        let body = chunk.split("\n    }").next().unwrap_or(chunk);
        let pts = bracket(body, "points")
            .ok_or_else(|| format!("USD mesh '{}': points tidak ada", name))?;
        let pf = parse_floats(pts);
        let mut mesh = Mesh::new(&name);
        for v in pf.chunks_exact(3) { mesh.push_vert([v[0], v[1], v[2]]); }
        let idx = bracket(body, "faceVertexIndices")
            .ok_or_else(|| format!(
                "USD mesh '{}': faceVertexIndices tidak ada", name))?;
        let counts: Vec<usize> = bracket(body, "faceVertexCounts")
            .map(|c| parse_floats(c).iter().map(|x| *x as usize).collect())
            .unwrap_or_default();
        let indices: Vec<u32> = parse_floats(idx).iter()
            .map(|x| *x as u32).collect();
        let g = mesh.group_id(&name);
        let mut at = 0usize;
        if counts.is_empty() {
            for f in indices.chunks_exact(3) {
                mesh.push_face(f[0], f[1], f[2], g);
            }
        } else {
            for &cnt in &counts {
                if at + cnt > indices.len() { break; }
                for i in 1..cnt.saturating_sub(1) {
                    mesh.push_face(indices[at], indices[at + i],
                                   indices[at + i + 1], g);
                }
                at += cnt;
            }
        }
        if let Some(uvs) = bracket(body, "primvars:st") {
            let uf = parse_floats(uvs);
            if uf.len() == mesh.faces.len() * 6
                && uf.len() != mesh.vertices.len() * 2 {
                // faceVarying: UV per-corner (seam).
                let corners: Vec<[[f64; 2]; 3]> = uf
                    .chunks_exact(6)
                    .map(|c| [[c[0], c[1]], [c[2], c[3]],
                              [c[4], c[5]]])
                    .collect();
                let _ = mesh.set_face_uvs(corners);
            } else if uf.len() == mesh.vertices.len() * 2 {
                mesh.uvs = uf.chunks_exact(2)
                    .map(|u| [u[0], u[1]]).collect();
                mesh.sync_face_uvs_from_vertex();
            }
        }
        let mut obj = Object::new(&name, mesh);
        // Binding material bila ada, else <nama>_material.
        let mat_name = body.find("material:binding")
            .and_then(|p| body[p..].split('/').last())
            .map(|t| t.trim().trim_end_matches('>').to_string())
            .unwrap_or_else(|| format!("{}_material", name));
        if let Some((col, rough, metal, emis)) = materials.get(&mat_name)
            .or_else(|| materials.get(&format!("{}_material", name))) {
            obj.color = *col; obj.roughness = *rough;
            obj.metallic = *metal; obj.emission = *emis;
        }
        objects.push(obj);
    }
    let camera = text.split("def Camera \"").nth(1).map(|chunk| {
        let mut cam = Camera::default();
        if let Some(p) = chunk.find("xformOp:translate") {
            let f = parse_floats(&chunk[p..].split(')').next().unwrap_or(""));
            if f.len() >= 3 { cam.position = [f[0], f[1], f[2]]; }
        }
        if let Some(p) = chunk.find("sculpta:lookAt") {
            let f = parse_floats(&chunk[p..].split('\n').next().unwrap_or(""));
            if f.len() >= 4 {
                cam.target = [f[0], f[1], f[2]]; cam.fov_deg = f[3];
            }
        }
        cam
    });
    if objects.is_empty() {
        return Err("USD: tidak ada mesh ditemukan".into());
    }
    Ok((objects, camera))
}

// ------------------------------------------------------------------- FBX

/// Export FBX ASCII subset: Geometry (Vertices, PolygonVertexIndex
/// dengan indeks terakhir dinegasikan ala FBX), Material Phong,
/// Model. Bukan FBX binary proprietary.
pub fn to_fbx_ascii(scene: &Scene) -> String {
    let mut s = String::from(
        "; FBX 7.4.0 project file (ASCII subset, sculpta)\n\
         FBXHeaderExtension:  {\n\tFBXHeaderVersion: 1003\n\t\
         FBXVersion: 7400\n}\nGlobalSettings:  {\n\tVersion: 1000\n\t\
         Properties70:  {\n\t\tP: \"UpAxis\", \"int\", \"Integer\", \"\",2\n\t}\n}\n\
         Objects:  {\n");
    for (i, o) in scene.objects.iter().enumerate() {
        let gid = 1000 + i * 10;
        s.push_str(&format!(
            "\tGeometry: {}, \"Geometry::{}\", \"Mesh\" {{\n\t\tVertices: *{} {{\n\t\t\ta: ",
            gid, o.name, o.mesh.vertices.len() * 3));
        let vs: Vec<String> = o.mesh.vertices.iter()
            .flat_map(|v| v.iter().map(|x| format!("{:.6}", x)))
            .collect();
        s.push_str(&vs.join(","));
        s.push_str(&format!(
            "\n\t\t}}\n\t\tPolygonVertexIndex: *{} {{\n\t\t\ta: ",
            o.mesh.faces.len() * 3));
        let fs: Vec<String> = o.mesh.faces.iter().flat_map(|f| {
            vec![f[0].to_string(), f[1].to_string(),
                 (-(f[2] as i64) - 1).to_string()]
        }).collect();
        s.push_str(&fs.join(","));
        s.push_str("\n\t\t}\n\t}\n");
        s.push_str(&format!(
            "\tMaterial: {}, \"Material::{}_material\", \"\" {{\n\t\t\
             ShadingModel: \"phong\"\n\t\tProperties70:  {{\n\t\t\t\
             P: \"DiffuseColor\", \"Color\", \"\", \"A\",{:.4},{:.4},{:.4}\n\t\t\t\
             P: \"ShininessExponent\", \"Number\", \"\", \"A\",{:.2}\n\t\t}}\n\t}}\n",
            gid + 1, o.name, o.color[0], o.color[1], o.color[2],
            (1.0 - o.roughness) * 100.0));
        s.push_str(&format!(
            "\tModel: {}, \"Model::{}\", \"Mesh\" {{\n\t\tVersion: 232\n\t}}\n",
            gid + 2, o.name));
    }
    s.push_str("}\nConnections:  {\n");
    for (i, _) in scene.objects.iter().enumerate() {
        let gid = 1000 + i * 10;
        s.push_str(&format!("\tC: \"OO\",{},0\n\tC: \"OO\",{},{}\n\tC: \"OO\",{},{}\n",
                            gid + 2, gid, gid + 2, gid + 1, gid + 2));
    }
    s.push_str("}\n");
    s
}

/// Import FBX ASCII subset (yang ditulis [`to_fbx_ascii`] + file
/// ASCII sederhana): Geometry Vertices/PolygonVertexIndex +
/// DiffuseColor material terdekat. FBX binary ditolak jujur.
pub fn from_fbx_ascii(data: &[u8]) -> Result<Vec<Object>, String> {
    let text = std::str::from_utf8(data).map_err(|_|
        "FBX binary tidak didukung (proprietary); pakai FBX ASCII".to_string())?;
    if !text.contains("Geometry:") {
        return Err("FBX ASCII: tidak ada Geometry".into());
    }
    let mut objects = Vec::new();
    for chunk in text.split("Geometry: ").skip(1)
        .filter(|c| c.contains("\"Geometry::") && c.contains("Vertices:")) {
        let name = chunk.split("Geometry::").nth(1)
            .and_then(|t| t.split('"').next())
            .unwrap_or("mesh").to_string();
        let verts = chunk.split("Vertices:").nth(1)
            .and_then(|b| b.split("a:").nth(1))
            .map(|b| b.split('}').next().unwrap_or(b))
            .ok_or_else(|| format!("FBX '{}': Vertices tidak ada", name))?;
        let vf = parse_floats(verts);
        let mut mesh = Mesh::new(&name);
        for v in vf.chunks_exact(3) { mesh.push_vert([v[0], v[1], v[2]]); }
        let polys = chunk.split("PolygonVertexIndex:").nth(1)
            .and_then(|b| b.split("a:").nth(1))
            .map(|b| b.split('}').next().unwrap_or(b))
            .ok_or_else(|| format!(
                "FBX '{}': PolygonVertexIndex tidak ada", name))?;
        let g = mesh.group_id(&name);
        let mut poly: Vec<u32> = Vec::new();
        for tok in polys.split(',') {
            let t = tok.trim();
            if t.is_empty() { continue; }
            let idx: i64 = match t.parse() { Ok(v) => v, Err(_) => continue };
            if idx < 0 {
                poly.push((-idx - 1) as u32);
                for i in 1..poly.len().saturating_sub(1) {
                    mesh.push_face(poly[0], poly[i], poly[i + 1], g);
                }
                poly.clear();
            } else {
                poly.push(idx as u32);
            }
        }
        let mut obj = Object::new(&name, mesh);
        // Warna material sesudah geometry ini (urutan tulis kami).
        if let Some(p) = chunk.find("DiffuseColor") {
            let f = parse_floats(&chunk[p..].split('\n').next().unwrap_or(""));
            if f.len() >= 3 { obj.color = [f[0], f[1], f[2]]; }
        }
        objects.push(obj);
    }
    if objects.is_empty() {
        return Err("FBX ASCII: tidak ada mesh valid".into());
    }
    Ok(objects)
}

// --------------------------------------------------------- video sequencer

/// Satu klip sequencer: file video/GIF/PNG-sequence pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct SeqClip {
    pub path: String,
    pub trim_start: f64,
    pub duration: Option<f64>,
}

/// Jenis transisi antar klip sequencer (perbaikan4), dipetakan
/// ke transisi `xfade` FFmpeg. Durasi transisi memakai field
/// `crossfade` Sequencer (0 = potong langsung / concat).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SeqTransition {
    #[default]
    Fade,
    WipeLeft,
    WipeRight,
    WipeUp,
    WipeDown,
    SlideLeft,
    SlideRight,
    SlideUp,
    SlideDown,
}

impl SeqTransition {
    /// Nama transisi xfade FFmpeg.
    pub fn xfade_name(&self) -> &'static str {
        match self {
            SeqTransition::Fade => "fade",
            SeqTransition::WipeLeft => "wipeleft",
            SeqTransition::WipeRight => "wiperight",
            SeqTransition::WipeUp => "wipeup",
            SeqTransition::WipeDown => "wipedown",
            SeqTransition::SlideLeft => "slideleft",
            SeqTransition::SlideRight => "slideright",
            SeqTransition::SlideUp => "slideup",
            SeqTransition::SlideDown => "slidedown",
        }
    }
    /// Parse nama DSL: fade, wipe[eft|right|up|down],
    /// slide[left|right|up|down] (wipe/slide polos = ke kiri).
    pub fn parse(name: &str) -> Result<Self, String> {
        Ok(match name.to_ascii_lowercase().as_str() {
            "fade" | "crossfade" => SeqTransition::Fade,
            "wipe" | "wipeleft" => SeqTransition::WipeLeft,
            "wiperight" => SeqTransition::WipeRight,
            "wipeup" => SeqTransition::WipeUp,
            "wipedown" => SeqTransition::WipeDown,
            "slide" | "slideleft" => SeqTransition::SlideLeft,
            "slideright" => SeqTransition::SlideRight,
            "slideup" => SeqTransition::SlideUp,
            "slidedown" => SeqTransition::SlideDown,
            other => return Err(format!(
                "transisi sequencer '{}' tidak dikenal (fade/\
                 wipeleft/wiperight/wipeup/wipedown/slideleft/\
                 slideright/slideup/slidedown)", other)),
        })
    }
}

/// Kecepatan satu klip sequencer (perbaikan4): faktor konstan
/// bila `from == to`, atau ramp linear faktor `from` -> `to`
/// sepanjang durasi klip sumber. Faktor > 1 = lebih cepat
/// (durasi keluaran lebih pendek). Audio klip tidak ikut
/// (sequencer memang video saja + audio eksternal opsional);
/// perubahan kecepatan diwujudkan filter `setpts` + resample
/// `fps`, jadi frame diduplikasi/dibuang, bukan interpolasi gerak.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeqClipSpeed {
    pub clip: usize,
    pub from: f64,
    pub to: f64,
}

impl SeqClipSpeed {
    pub fn constant(clip: usize, factor: f64) -> Self {
        SeqClipSpeed { clip, from: factor, to: factor }
    }
    pub fn ramp(clip: usize, from: f64, to: f64) -> Self {
        SeqClipSpeed { clip, from, to }
    }
    fn validate(&self) -> Result<(), String> {
        for (nama, v) in [("from", self.from), ("to", self.to)] {
            if !v.is_finite() || !(0.05..=20.0).contains(&v) {
                return Err(format!(
                    "sequencer speed klip {}: faktor {}={} di luar \
                     0.05..=20", self.clip, nama, v));
            }
        }
        Ok(())
    }
    /// Durasi keluaran untuk durasi sumber `src` detik:
    /// konstan src/faktor; ramp integral dt/v(t) dengan v linear
    /// = src * ln(to/from) / (to - from).
    pub fn output_duration(&self, src: f64) -> f64 {
        if (self.to - self.from).abs() < 1e-12 {
            src / self.from
        } else {
            src * (self.to / self.from).ln() / (self.to - self.from)
        }
    }
    /// Fragmen filter FFmpeg (setpts) untuk kecepatan ini;
    /// `src_duration` = durasi klip sumber setelah trim.
    pub fn ffmpeg_filter(&self, src_duration: f64) -> String {
        if (self.to - self.from).abs() < 1e-12 {
            if (self.from - 1.0).abs() < 1e-12 {
                String::new()
            } else {
                format!(",setpts=PTS/{:.6}", self.from)
            }
        } else {
            // out(t) = D/(to-from) * ln(v(t)/from), v linear;
            // T = timestamp masukan detik, /TB -> satuan PTS.
            format!(",setpts='{:.6}/({:.6})*log(({:.6}+({:.6})*T/{:.6})/{:.6})/TB'",
                    src_duration, self.to - self.from, self.from,
                    self.to - self.from, src_duration, self.from)
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sequencer {
    pub clips: Vec<SeqClip>,
    pub text: Option<String>,
    /// Durasi transisi antar klip detik (0 = concat langsung).
    /// Namanya historis crossfade; berlaku untuk semua
    /// [`SeqTransition`].
    pub crossfade: f64,
    /// Jenis transisi antar klip (perbaikan4).
    pub transition: SeqTransition,
    /// Kecepatan/ramp per klip (perbaikan4); klip tanpa entri
    /// = kecepatan 1. Entri terakhir untuk klip yang sama menang.
    pub speeds: Vec<SeqClipSpeed>,
    /// File audio (WAV/MP3/...) digabung via FFmpeg.
    pub audio: Option<String>,
    pub audio_fade_in: f64,
    pub audio_fade_out: f64,
    pub audio_volume: f64,
}

impl Sequencer {
    /// Set transisi + durasinya sekaligus.
    pub fn set_transition(&mut self, kind: SeqTransition,
                          duration: f64) {
        self.transition = kind;
        self.crossfade = duration;
    }
    /// Set kecepatan konstan klip `clip` (faktor > 1 lebih cepat).
    pub fn set_speed(&mut self, clip: usize, factor: f64) {
        self.speeds.retain(|s| s.clip != clip);
        self.speeds.push(SeqClipSpeed::constant(clip, factor));
    }
    /// Set ramp kecepatan klip `clip` dari faktor `from` ke `to`.
    pub fn set_speed_ramp(&mut self, clip: usize, from: f64,
                          to: f64) {
        self.speeds.retain(|s| s.clip != clip);
        self.speeds.push(SeqClipSpeed::ramp(clip, from, to));
    }
    pub fn speed_of(&self, clip: usize) -> Option<SeqClipSpeed> {
        self.speeds.iter().rev().find(|s| s.clip == clip).copied()
    }
    /// Durasi keluaran klip `i` (sumber default 2 detik bila
    /// tidak diset, sama seperti perilaku lama) setelah speed.
    pub fn clip_output_duration(&self, i: usize) -> f64 {
        let src = self.clips.get(i)
            .and_then(|c| c.duration).unwrap_or(2.0);
        match self.speed_of(i) {
            Some(sp) => sp.output_duration(src),
            None => src,
        }
    }
    /// Total durasi keluaran termasuk tumpang tindih transisi.
    pub fn total_duration(&self) -> f64 {
        let sum: f64 = (0..self.clips.len())
            .map(|i| self.clip_output_duration(i)).sum();
        if self.clips.len() > 1 && self.crossfade > 0.0 {
            (sum - self.crossfade
                * (self.clips.len() - 1) as f64).max(0.0)
        } else { sum }
    }
}

/// Filter complex FFmpeg sequencer (tanpa menjalankan ffmpeg):
/// trim + speed/ramp (setpts) + scale/pad tiap klip, rantai
/// xfade transisi `seq.transition` selama `seq.crossfade`
/// detik (atau concat), teks overlay, audio eksternal.
/// Offset xfade memakai durasi keluaran setelah speed.
pub fn sequencer_filter_complex(seq: &Sequencer, fps: f64,
                                width: usize, height: usize)
    -> Result<String, String> {
    if seq.clips.is_empty() {
        return Err("sequencer: belum ada klip (seq clip <path>)".into());
    }
    for sp in &seq.speeds {
        sp.validate()?;
        if sp.clip >= seq.clips.len() {
            return Err(format!(
                "sequencer speed: klip {} tidak ada ({} klip)",
                sp.clip, seq.clips.len()));
        }
    }
    let mut filters: Vec<String> = Vec::new();
    for (i, c) in seq.clips.iter().enumerate() {
        let mut f = format!("[{}:v]trim=start={:.3}", i, c.trim_start);
        if let Some(d) = c.duration {
            f.push_str(&format!(":duration={:.3}", d));
        }
        f.push_str(",setpts=PTS-STARTPTS");
        if let Some(sp) = seq.speed_of(i) {
            f.push_str(&sp.ffmpeg_filter(c.duration.unwrap_or(2.0)));
        }
        f.push_str(&format!(
            ",fps={},scale={}:{}:\
             force_original_aspect_ratio=decrease,\
             pad={}:{}:(ow-iw)/2:(oh-ih)/2,setsar=1,format=yuv420p[v{}]",
            fps, width, height, width, height, i));
        filters.push(f);
    }
    // Rantai xfade; durasi keluaran tiap klip untuk offset.
    let mut cur = "v0".to_string();
    let mut offset = seq.clip_output_duration(0);
    if seq.clips.len() > 1 && seq.crossfade > 0.0 {
        for i in 1..seq.clips.len() {
            let out_label = format!("x{}", i);
            let off = (offset - seq.crossfade).max(0.0);
            filters.push(format!(
                "[{}][v{}]xfade=transition={}:duration={:.3}:\
                 offset={:.3}[{}]",
                cur, i, seq.transition.xfade_name(),
                seq.crossfade, off, out_label));
            offset += seq.clip_output_duration(i) - seq.crossfade;
            cur = out_label;
        }
    } else if seq.clips.len() > 1 {
        let labels: Vec<String> = (0..seq.clips.len())
            .map(|i| format!("[v{}]", i)).collect();
        filters.push(format!("{}concat=n={}:v=1:a=0[cat]",
                             labels.join(""), seq.clips.len()));
        cur = "cat".to_string();
    }
    if let Some(text) = &seq.text {
        let esc = text.replace('\\', "\\\\").replace(':', "\\:")
            .replace('\'', "\\'");
        let font = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf";
        let font_arg = if std::path::Path::new(font).exists() {
            format!("fontfile={}:", font)
        } else { String::new() };
        filters.push(format!(
            "[{}]drawtext={}text='{}':fontsize={}:fontcolor=white:\
             borderw=2:x=(w-text_w)/2:y=h-text_h-24[out]",
            cur, font_arg, esc, (height / 14).max(16)));
        cur = "out".to_string();
    }
    if seq.audio.is_some() {
        let audio_idx = seq.clips.len();
        let total = seq.total_duration();
        let vol = if seq.audio_volume > 0.0 { seq.audio_volume } else { 1.0 };
        let mut af = format!("[{}:a]atrim=0:{:.3},asetpts=PTS-STARTPTS,volume={:.3}",
                             audio_idx, total.max(0.1), vol);
        if seq.audio_fade_in > 0.0 {
            af.push_str(&format!(",afade=t=in:st=0:d={:.3}",
                                 seq.audio_fade_in));
        }
        if seq.audio_fade_out > 0.0 {
            af.push_str(&format!(",afade=t=out:st={:.3}:d={:.3}",
                                 (total - seq.audio_fade_out).max(0.0),
                                 seq.audio_fade_out));
        }
        af.push_str("[aout]");
        filters.push(af);
    }
    // Label keluaran video disimpan sebagai filter terakhir
    // yang menghasilkan [cur]; pemanggil memetakan label itu.
    let _ = cur;
    Ok(filters.join(";"))
}

/// Label filter keluaran video sequencer ("v0"/"xN"/"cat"/"out").
fn sequencer_out_label(seq: &Sequencer) -> String {
    if seq.text.is_some() {
        "out".to_string()
    } else if seq.clips.len() > 1 && seq.crossfade > 0.0 {
        format!("x{}", seq.clips.len() - 1)
    } else if seq.clips.len() > 1 {
        "cat".to_string()
    } else {
        "v0".to_string()
    }
}

/// Argumen FFmpeg lengkap render sequencer ke `out` (tanpa
/// menjalankan ffmpeg), untuk inspeksi/tes.
pub fn sequencer_ffmpeg_args(seq: &Sequencer, out: &str, fps: f64,
                             width: usize, height: usize)
    -> Result<Vec<String>, String> {
    let filter = sequencer_filter_complex(seq, fps, width, height)?;
    let mut args: Vec<String> = vec!["-y".into(), "-v".into(),
                                     "error".into()];
    for c in &seq.clips {
        if c.path.contains("%") {
            args.push("-framerate".into());
            args.push(format!("{}", fps));
        }
        args.push("-i".into());
        args.push(c.path.clone());
    }
    if let Some(audio) = &seq.audio {
        args.push("-i".into());
        args.push(audio.clone());
    }
    args.push("-filter_complex".into());
    args.push(filter);
    args.push("-map".into());
    args.push(format!("[{}]", sequencer_out_label(seq)));
    if seq.audio.is_some() {
        args.push("-map".into());
        args.push("[aout]".into());
        args.push("-c:a".into());
        args.push("aac".into());
        args.push("-shortest".into());
    }
    args.push("-c:v".into());
    args.push("libx264".into());
    args.push("-pix_fmt".into());
    args.push("yuv420p".into());
    args.push(out.to_string());
    Ok(args)
}

/// Render sequencer ke MP4 via FFmpeg eksternal: trim tiap klip,
/// speed/ramp per klip, scale/pad ke ukuran sama, transisi
/// xfade (fade/wipe/slide) antar klip, teks overlay drawtext
/// bila ada. Lihat [`sequencer_filter_complex`].
pub fn render_sequencer(seq: &Sequencer, out: &str, fps: f64,
                        width: usize, height: usize)
    -> Result<String, String> {
    let args = sequencer_ffmpeg_args(seq, out, fps, width, height)?;
    let ffmpeg = std::env::var("SCULPTA_FFMPEG")
        .unwrap_or_else(|_| "ffmpeg".to_string());
    let res = std::process::Command::new(&ffmpeg).args(&args).output()
        .map_err(|e| format!("ffmpeg tidak ditemukan ({}): {}",
                             ffmpeg, e))?;
    if !res.status.success() {
        return Err(format!("ffmpeg sequencer gagal: {}",
            String::from_utf8_lossy(&res.stderr).trim()));
    }
    let size = std::fs::metadata(out).map(|m| m.len()).unwrap_or(0);
    Ok(format!("sequencer {} klip transisi={} {:.2}s -> {} ({} byte)",
               seq.clips.len(), seq.transition.xfade_name(),
               seq.crossfade, out, size))
}

// ------------------------------------- grease: onion skin + tween
//
// Perbaikan putaran 4. Onion skin: frame sebelum/sesudah frame
// aktif digambar transparan berwarna (sebelum = merah, sesudah =
// hijau, konvensi Blender) di bawah frame aktif. Interpolasi
// antar keyframe stroke: titik di-resample menurut panjang busur
// ke jumlah titik sama lalu di-lerp (tween), termasuk lebar,
// warna, dan pressure.

/// Resample polyline ke `n` titik berjarak sama menurut panjang
/// busur (ujung dipertahankan). Polyline degenerat (satu titik /
/// panjang nol) menghasilkan salinan titik itu.
pub fn grease_resample(points: &[[f64; 2]], n: usize)
    -> Vec<[f64; 2]> {
    if points.is_empty() || n == 0 { return Vec::new(); }
    if n == 1 { return vec![points[0]]; }
    let mut seg_len = Vec::with_capacity(points.len() - 1);
    let mut total = 0.0;
    for w in points.windows(2) {
        let l = dist2(w[0], w[1]);
        seg_len.push(l);
        total += l;
    }
    if total <= 0.0 {
        return vec![points[0]; n];
    }
    let mut out = Vec::with_capacity(n);
    let mut seg = 0usize;
    let mut seg_start = 0.0; // panjang busur di awal segmen `seg`
    for i in 0..n {
        let target = total * i as f64 / (n - 1) as f64;
        while seg + 1 < seg_len.len()
            && seg_start + seg_len[seg] < target {
            seg_start += seg_len[seg];
            seg += 1;
        }
        let l = seg_len[seg];
        let t = if l <= 0.0 { 0.0 }
            else { ((target - seg_start) / l).clamp(0.0, 1.0) };
        let (a, b) = (points[seg], points[seg + 1]);
        out.push([a[0] + (b[0] - a[0]) * t,
                  a[1] + (b[1] - a[1]) * t]);
    }
    out
}

fn resample_scalars(vals: &[f64], n: usize, default: f64)
    -> Vec<f64> {
    if vals.is_empty() { return vec![default; n]; }
    if n == 0 { return Vec::new(); }
    (0..n).map(|i| {
        if n == 1 || vals.len() == 1 { return vals[0]; }
        let pos = i as f64 * (vals.len() - 1) as f64 / (n - 1) as f64;
        let j = (pos.floor() as usize).min(vals.len() - 2);
        let t = pos - j as f64;
        vals[j] + (vals[j + 1] - vals[j]) * t
    }).collect()
}

/// Tween dua stroke pada t 0..1: kedua polyline di-resample ke
/// max(jumlah titik) titik (minimal 2) menurut panjang busur lalu
/// posisi/lebar/warna/pressure di-lerp. `fill`/`layer`/`frame`
/// mengikuti stroke yang lebih dekat (a bila t<0,5). Pasangan
/// stroke diasumsikan stroke yang sama di dua keyframe; korespondensi
/// titik murni urutan busur (tanpa pencocokan bentuk), jadi stroke
/// yang berbalik arah akan menyusut di tengah — batas jujur.
pub fn grease_tween_stroke(a: &Stroke, b: &Stroke, t: f64) -> Stroke {
    let t = t.clamp(0.0, 1.0);
    let n = a.points.len().max(b.points.len()).max(2);
    let pa = grease_resample(&a.points, n);
    let pb = grease_resample(&b.points, n);
    let points: Vec<[f64; 2]> = pa.iter().zip(&pb).map(|(x, y)| {
        [x[0] + (y[0] - x[0]) * t, x[1] + (y[1] - x[1]) * t]
    }).collect();
    let pra = resample_scalars(&a.pressures, n, 1.0);
    let prb = resample_scalars(&b.pressures, n, 1.0);
    let pressures: Vec<f64> = if a.pressures.is_empty()
        && b.pressures.is_empty() {
        Vec::new()
    } else {
        pra.iter().zip(&prb)
            .map(|(x, y)| x + (y - x) * t).collect()
    };
    let base = if t < 0.5 { a } else { b };
    Stroke {
        points,
        width: a.width + (b.width - a.width) * t,
        color: [0, 1, 2].map(|i| {
            a.color[i] + (b.color[i] - a.color[i]) * t
        }),
        fill: base.fill,
        frame: None,
        layer: base.layer,
        pressures,
        layer_visible: base.layer_visible,
    }
}

/// Stroke yang tampil di `frame` dengan interpolasi antar
/// keyframe: stroke ber-`frame` dikelompokkan per frame keyframe,
/// pasangan keyframe terdekat sebelum/sesudah di-tween berpasangan
/// menurut urutan dalam frame (stroke tanpa pasangan muncul apa
/// adanya dari keyframe terdekat), stroke tanpa frame selalu
/// tampil. Di luar rentang keyframe dipakai keyframe terdekat.
pub fn grease_tween_frame(strokes: &[Stroke], frame: f64)
    -> Vec<Stroke> {
    let mut out: Vec<Stroke> = strokes.iter()
        .filter(|s| s.frame.is_none()).cloned().collect();
    let mut key_frames: Vec<f64> = strokes.iter()
        .filter_map(|s| s.frame).collect();
    key_frames.sort_by(|a, b| a.partial_cmp(b)
        .unwrap_or(std::cmp::Ordering::Equal));
    key_frames.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    if key_frames.is_empty() { return out; }
    let at = |f: f64| -> Vec<&Stroke> {
        strokes.iter()
            .filter(|s| s.frame.map_or(false, |sf| (sf - f).abs() < 1e-9))
            .collect()
    };
    if let Some(&exact) = key_frames.iter()
        .find(|&&f| (f - frame).abs() < 1e-9) {
        out.extend(at(exact).into_iter().cloned());
        return out;
    }
    let before = key_frames.iter().copied()
        .filter(|&f| f < frame).last();
    let after = key_frames.iter().copied().find(|&f| f > frame);
    match (before, after) {
        (Some(f0), Some(f1)) => {
            let t = (frame - f0) / (f1 - f0);
            let (sa, sb) = (at(f0), at(f1));
            for i in 0..sa.len().max(sb.len()) {
                match (sa.get(i), sb.get(i)) {
                    (Some(a), Some(b)) =>
                        out.push(grease_tween_stroke(a, b, t)),
                    (Some(a), None) => out.push((*a).clone()),
                    (None, Some(b)) => out.push((*b).clone()),
                    (None, None) => {}
                }
            }
        }
        (Some(f), None) | (None, Some(f)) => {
            out.extend(at(f).into_iter().cloned());
        }
        (None, None) => {}
    }
    out
}

/// Gambar grease pencil dengan onion skin ke `ci`: stroke frame
/// `frame-1 ..= frame-before` digambar merah transparan dan
/// `frame+1 ..= frame+after` hijau transparan (alpha dasar
/// `alpha`, memudar menurut jarak frame), lalu frame aktif
/// (hasil tween bila di antara keyframe) digambar opak di atasnya.
/// Stroke tanpa frame dianggap bagian frame aktif.
pub fn draw_grease_onion(ci: &mut CompImage, strokes: &[Stroke],
                         frame: f64, before: usize, after: usize,
                         alpha: f64) {
    let (w, h) = (ci.img.width, ci.img.height);
    let ghost = |ci: &mut CompImage, f: f64, tint: [f64; 3],
                 a: f64| {
        if a <= 0.0 { return; }
        let mut layer = CompImage::solid(w, h, [0.0; 3], 0.0);
        let tinted: Vec<Stroke> = strokes.iter()
            .filter(|s| s.frame
                .map_or(false, |sf| (sf - f).abs() < 0.5))
            .map(|s| {
                let mut g = s.clone();
                g.color = tint;
                g.frame = None;
                g
            }).collect();
        if tinted.is_empty() { return; }
        draw_strokes(&mut layer, &tinted, None);
        for i in 0..w * h {
            let cov = layer.alpha[i] * a;
            if cov > 0.0 {
                for k in 0..3 {
                    ci.img.pixels[i][k] = ci.img.pixels[i][k]
                        * (1.0 - cov) + tint[k] * cov;
                }
                ci.alpha[i] = (ci.alpha[i] + cov).min(1.0);
            }
        }
    };
    // Jauh dulu supaya yang dekat menimpa di atasnya.
    for d in (1..=before).rev() {
        ghost(ci, frame - d as f64, [1.0, 0.25, 0.25],
              alpha / d as f64);
    }
    for d in (1..=after).rev() {
        ghost(ci, frame + d as f64, [0.25, 0.85, 0.35],
              alpha / d as f64);
    }
    let current = grease_tween_frame(strokes, frame);
    draw_strokes(ci, &current, None);
}

// --------------------------------- USDA references + variant set
//
// Perbaikan putaran 4 (pengganti USDC biner, lihat analisis
// replica/usdc-analysis.md): USDA diperkuat komposisi USD nyata —
// references ke layer .usda lain dan variant set sederhana —
// yang ditulis sesuai sintaks USD (bisa dibuka Blender/USD) dan
// dibaca kembali parser sendiri.

/// Referensi eksternal satu prim ke layer USDA lain.
#[derive(Clone, Debug, PartialEq)]
pub struct UsdReference {
    pub prim_name: String,
    /// Path asset, mis. "./kursi.usda" (relatif layer ini).
    pub asset_path: String,
    /// Prim di dalam asset, mis. "/World/Kursi"; None = defaultPrim.
    pub prim_path: Option<String>,
    pub translate: V3,
    pub rotate_deg: V3,
    pub scale: V3,
}

impl UsdReference {
    pub fn new(prim_name: &str, asset_path: &str) -> Self {
        UsdReference {
            prim_name: prim_name.to_string(),
            asset_path: asset_path.to_string(),
            prim_path: None,
            translate: [0.0; 3],
            rotate_deg: [0.0; 3],
            scale: [1.0; 3],
        }
    }
}

fn usda_reference_prim(r: &UsdReference, indent: &str) -> String {
    let target = match &r.prim_path {
        Some(p) => format!("@{}@<{}>", r.asset_path, p),
        None => format!("@{}@", r.asset_path),
    };
    // def tanpa tipe: tipe + isi prim terkomposisi dari reference
    // (def Xform lokal akan menimpa typeName Mesh hasil reference
    // dan mesh-nya hilang di Blender/USD — terverifikasi pxr).
    format!(
        "{i}def \"{name}\" (\n\
         {i}    prepend references = {target}\n\
         {i})\n\
         {i}{{\n\
         {i}    double3 xformOp:translate = ({tx:.6}, {ty:.6}, {tz:.6})\n\
         {i}    float3 xformOp:rotateXYZ = ({rx:.4}, {ry:.4}, {rz:.4})\n\
         {i}    float3 xformOp:scale = ({sx:.6}, {sy:.6}, {sz:.6})\n\
         {i}    uniform token[] xformOpOrder = [\"xformOp:translate\", \"xformOp:rotateXYZ\", \"xformOp:scale\"]\n\
         {i}}}\n",
        i = indent, name = usd_name(&r.prim_name), target = target,
        tx = r.translate[0], ty = r.translate[1], tz = r.translate[2],
        rx = r.rotate_deg[0], ry = r.rotate_deg[1],
        rz = r.rotate_deg[2],
        sx = r.scale[0], sy = r.scale[1], sz = r.scale[2])
}

/// Layer USDA yang mengkomposisikan scene lokal (boleh kosong)
/// dengan prim-prim references eksternal di bawah /World.
pub fn to_usda_with_references(scene: &Scene,
                               refs: &[UsdReference]) -> String {
    // Pakai to_usda untuk isi lokal, sisipkan prim references
    // sebelum kurung tutup /World terakhir.
    let mut s = to_usda(scene);
    if refs.is_empty() { return s; }
    let mut block = String::new();
    for r in refs {
        block.push_str(&usda_reference_prim(r, "    "));
    }
    if let Some(pos) = s.rfind("\n}\n") {
        s.insert_str(pos + 1, &block);
    } else {
        s.push_str(&block);
    }
    s
}

/// Baca references dari teks USDA (subset yang ditulis
/// [`to_usda_with_references`] + bentuk `references = @path@</Prim>`
/// sederhana): nama prim, asset, prim path, translate.
pub fn parse_usda_references(text: &str) -> Vec<UsdReference> {
    let mut out = Vec::new();
    // Pindai tiap `def [Tipe] "Nama"` satu lintasan.
    let mut chunks: Vec<&str> = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = text[from..].find("def ") {
        let at = from + rel + 4;
        let rest = &text[at..];
        // Lewati tipe prim opsional sebelum tanda kutip nama.
        if let Some(q) = rest.find('"') {
            if q <= 32 && !rest[..q].contains('{') {
                chunks.push(&rest[q + 1..]);
            }
        }
        from = at;
    }
    for chunk in chunks {
        let name = chunk.split('"').next().unwrap_or("").to_string();
        // Hanya references di metadata prim ini: sebelum '{'
        // pembuka badan prim (references prim lain yang muncul
        // belakangan di file tidak ikut terhitung).
        let meta = chunk.split('{').next().unwrap_or("");
        let Some(at) = meta.find("references") else { continue };
        let head = &meta[at..];
        let Some(a0) = head.find('@') else { continue };
        let Some(a1) = head[a0 + 1..].find('@') else { continue };
        let asset = head[a0 + 1..a0 + 1 + a1].to_string();
        let after = &head[a0 + 1 + a1 + 1..];
        let prim_path = after.trim_start().strip_prefix('<')
            .and_then(|t| t.split('>').next())
            .map(|p| p.to_string());
        let mut r = UsdReference::new(&name, &asset);
        r.prim_path = prim_path;
        // Transform dari badan prim (sampai def berikutnya).
        let body = chunk.split("def ").next().unwrap_or(chunk);
        let get3 = |key: &str| -> Option<V3> {
            let p = body.find(key)?;
            let f = parse_floats(
                body[p + key.len()..].split(')').next().unwrap_or(""));
            if f.len() >= 3 { Some([f[0], f[1], f[2]]) } else { None }
        };
        if let Some(v) = get3("xformOp:translate") { r.translate = v; }
        if let Some(v) = get3("xformOp:rotateXYZ") { r.rotate_deg = v; }
        if let Some(v) = get3("xformOp:scale") { r.scale = v; }
        out.push(r);
    }
    out
}

fn usda_mesh_prim(o: &Object, indent: &str) -> String {
    let name = usd_name(&o.name);
    let mut s = format!("{i}def Mesh \"{name}\"\n{i}{{\n", i = indent);
    let (lo, hi) = o.mesh.bbox();
    s.push_str(&format!(
        "{i}    float3[] extent = [({:.4}, {:.4}, {:.4}), ({:.4}, {:.4}, {:.4})]\n",
        lo[0], lo[1], lo[2], hi[0], hi[1], hi[2], i = indent));
    s.push_str(&format!("{}    int[] faceVertexCounts = [", indent));
    s.push_str(&vec!["3"; o.mesh.faces.len()].join(", "));
    s.push_str(&format!("]\n{}    int[] faceVertexIndices = [", indent));
    s.push_str(&o.mesh.faces.iter()
        .flat_map(|f| f.iter().map(|i| i.to_string()))
        .collect::<Vec<_>>().join(", "));
    s.push_str(&format!("]\n{}    point3f[] points = [", indent));
    s.push_str(&o.mesh.vertices.iter()
        .map(|v| format!("({:.6}, {:.6}, {:.6})", v[0], v[1], v[2]))
        .collect::<Vec<_>>().join(", "));
    s.push_str(&format!(
        "]\n{i}    uniform token subdivisionScheme = \"none\"\n\
         {i}    color3f[] primvars:displayColor = [({:.4}, {:.4}, {:.4})] (\n\
         {i}        interpolation = \"constant\"\n{i}    )\n{i}}}\n",
        o.color[0], o.color[1], o.color[2], i = indent));
    s
}

/// Layer USDA dengan satu prim bervariant-set: tiap variant berisi
/// mesh-mesh scene-nya, `selection` variant terpilih. Sintaks USD
/// standar (variantSets/variants/variantSet) sehingga Blender/USD
/// bisa mengganti variant; parser sendiri membaca lewat
/// [`from_usda_variant`].
pub fn to_usda_variant_set(prim_name: &str, set_name: &str,
                           variants: &[(String, Scene)],
                           selection: &str) -> String {
    let prim = usd_name(prim_name);
    let set = usd_name(set_name);
    let mut s = format!(
        "#usda 1.0\n(\n    defaultPrim = \"World\"\n    upAxis = \"Z\"\n)\n\n\
         def Xform \"World\"\n{{\n    def Xform \"{prim}\" (\n        \
         prepend variantSets = [\"{set}\"]\n        \
         variants = {{\n            string {set} = \"{selection}\"\n        }}\n    )\n    {{\n        \
         variantSet \"{set}\" = {{\n");
    for (vname, scene) in variants {
        s.push_str(&format!("            \"{}\" {{\n", usd_name(vname)));
        for o in &scene.objects {
            s.push_str(&usda_mesh_prim(o, "                "));
        }
        s.push_str("            }\n");
    }
    s.push_str("        }\n    }\n}\n");
    s
}

/// Info variant set dari teks USDA: (nama set, variant terpilih,
/// daftar nama variant). None bila tidak ada variant set.
pub fn parse_usda_variant_set(text: &str)
    -> Option<(String, String, Vec<String>)> {
    let p = text.find("variantSet \"")?;
    let rest = &text[p + "variantSet \"".len()..];
    let set = rest.split('"').next()?.to_string();
    // Pilihan: string <set> = "<pilihan>" di metadata variants.
    let sel_key = format!("string {} = \"", set);
    let selection = text.find(&sel_key)
        .and_then(|q| text[q + sel_key.len()..].split('"').next())
        .unwrap_or("")
        .to_string();
    // Nama variant: baris `"nama" {` di dalam blok variantSet.
    let block_start = rest.find('{')?;
    let block = &rest[block_start..];
    let mut names = Vec::new();
    let mut depth = 0i32;
    for line in block.lines() {
        let trimmed = line.trim();
        if depth == 1 && trimmed.starts_with('"')
            && trimmed.ends_with('{') {
            if let Some(name) = trimmed[1..].split('"').next() {
                names.push(name.to_string());
            }
        }
        depth += line.matches('{').count() as i32;
        depth -= line.matches('}').count() as i32;
        if depth <= 0 { break; }
    }
    Some((set, selection, names))
}

/// Ambil mesh variant tertentu dari teks USDA variant-set
/// (parser sendiri; variant lain diabaikan).
pub fn from_usda_variant(text: &str, variant: &str)
    -> Result<Vec<Object>, String> {
    let p = text.find("variantSet \"")
        .ok_or("USD: tidak ada variantSet")?;
    let rest = &text[p..];
    // Cari `"variant" {` lalu ambil blok seimbang kurungnya.
    let key = format!("\"{}\"", usd_name(variant));
    let mut search_from = 0usize;
    loop {
        let Some(rel) = rest[search_from..].find(&key) else {
            return Err(format!("USD: variant '{}' tidak ada", variant));
        };
        let at = search_from + rel;
        let after = &rest[at + key.len()..];
        if after.trim_start().starts_with('{') {
            let open = at + key.len()
                + (after.len() - after.trim_start().len());
            let bytes = rest.as_bytes();
            let mut depth = 0i32;
            let mut end = None;
            for i in open..bytes.len() {
                match bytes[i] {
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 { end = Some(i); break; }
                    }
                    _ => {}
                }
            }
            let end = end.ok_or("USD: blok variant tidak tertutup")?;
            let block = &rest[open + 1..end];
            let wrapped = format!(
                "#usda 1.0\ndef Xform \"World\"\n{{\n{}\n}}\n", block);
            let (objects, _) = from_usda(&wrapped)?;
            return Ok(objects);
        }
        search_from = at + key.len();
    }
}
