//! Bahasa perintah teks (.sculpt). Satu perintah per baris, `#` komentar.
//!
//! Tahap 1: box/cylinder/sphere/cone/plane/torus [at x y z],
//! move/rotate/scale/color, duplicate, union|difference|intersect,
//! delete, check.
//!
//! Tahap 2 (modeling):
//! ```text
//! extrude  <nama> <jarak> [x|y|z|face 0,1,2|group <nama>]
//! inset    <nama> <amount> [x|y|z|face 0,1,2|group <nama>]
//! bevel    <nama> <width> [segments]  segments>=2 profil busur
//! subdivide <nama> [levels]           manual/linear, bentuk tetap
//! subdivision <nama> [levels] [cc|loop]  halus (default Catmull-Clark)
//! loopcut  <nama> <x|y|z> <posisi>
//! knife    <nama> <nx> <ny> <nz> <px> <py> <pz>
//! mirror   <nama> <x|y|z> [posisi]
//! array    <nama> <count> <dx> <dy> <dz>
//! solidify <nama> <ketebalan>
//! screw    <nama> <sudut> <steps> <naik>
//! displace <nama> <amplitudo> <frekuensi>
//! curve    <nama> x1 y1 z1 x2 y2 z2 x3 y3 z3 x4 y4 z4 [seg] [radius] [sisi]
//! text     <nama> <tinggi> <tebal> <teks...>   font piksel
//! textstroke <nama> <tinggi> <tebal> <teks...> font garis halus
//! import   <nama> <path.obj|.stl|.glb>
//! uv       <nama> box|planar [skala]
//! undo | redo
//! distance <a> <b>     angle <a> <b> <c>
//! snap <nama> <grid>   grid <ukuran|off>   unit mm|cm|m|<faktor>
//! collection <objek> <koleksi>   hide|show <nama>   list
//! ```
//!
//! Tahap 3 (material & render):
//! ```text
//! camera <x> <y> <z> [look x y z] [fov derajat]
//! light point <x> <y> <z> [color r g b] [energy e]
//! light sun <dx> <dy> <dz> [color r g b] [energy e]   arah cahaya berjalan
//! light spot <x> <y> <z> [dir dx dy dz] [angle derajat] [color r g b] [energy e]
//! light clear
//! background <r> <g> <b>
//! material <nama> [roughness v] [metallic v] [emission r g b] [color r g b]
//! texture <nama> checker|noise|none [skala] [r g b]
//! texture <nama> image <path.ppm> [skala]   tekstur gambar PPM
//! paint <nama> face|vertex all|top|bottom|side <r> <g> <b>
//! uvtransform <nama> [scale su sv] [offset ou ov] [rotate derajat]
//! uvcheck <nama>
//! render <path.png> [raster|pathtrace] [lebar tinggi] [samples n]
//!        [aa n] [shadow on|off] [ao on|off] [exposure e] [smooth|flat]
//!        [denoise [kekuatan]] [shadow-size n] [ao-radius r]
//! ```
//! Tahap 4 (animasi + kamera bergerak):
//! ```text
//! anim [range f0 f1] [fps n] [loop|pingpong|once]
//! keyframe <objek> <frame> [loc x y z] [rot x y z] [scale x y z]
//!          [ease linear|ease-in|ease-out|ease-in-out|constant]
//!          [bezier x1 y1 x2 y2]
//! keyframe camera <frame> [loc x y z] [look x y z] [fov derajat] [ease ..]
//! keyframe bone <tulang> <frame> [rot x y z] [loc x y z] [ease ..]
//! ik <tulang-root> <tulang-mid> x y z [frame n] [pole x y z]
//! keyframe <objek> <frame> shapekey <nama> <nilai> [ease ..]
//! cameraorbit <f0> <f1> [center x y z] [radius r] [radius2 r]
//!             [height h] [height2 h] [from derajat] [to derajat]
//!             [look x y z] [ease ..]
//! cameradolly <f0> <f1> <jarak> [ease ..]     + mendekat, - menjauh
//! cameradolly <f0> <f1> to x y z [ease ..]
//! camerapan <f0> <f1> dx dy dz [ease ..]
//! camerazoom <f0> <f1> <fov0> <fov1> [ease ..]
//! fcurve <target>                       dump keyframe (F-curve teks)
//! fcurve <target> delete <frame> [kanal]
//! fcurve <target> ease <frame> <easing> [kanal]
//! parent <anak> <induk|none>
//! bone <nama> hx hy hz tx ty tz [parent <tulang>]
//! weight <objek> <tulang> all|top|bottom|left|right|front|back <bobot>
//!        [smooth lebar]
//! shapekey <objek> <nama>       simpan bentuk saat ini sebagai key
//! shapekeyvalue <objek> <nama> <nilai>
//! evaluate <frame>              log kamera + centroid hasil animasi
//! renderanim <prefix> <f0> <f1> [step n] [lebar tinggi] [aa n]
//!            [fps n] [gif path.gif] [mp4 path.mp4]
//!            [shadow on|off] [ao on|off]
//! `mp4` di-encode H.264 (yuv420p) memakai FFmpeg eksternal dari
//! PNG sequence; bila ffmpeg tidak ditemukan, error jelas dan
//! PNG/GIF yang sudah ditulis tetap ada. Path ffmpeg bisa
//! diganti lewat env `SCULPTA_FFMPEG`.
//! ```
//! Tahap 6 (node graph, sequencer, grease, tracking, USD/FBX):
//! ```text
//! shader <objek> node <id> principled|diffuse|glossy|emission|
//!        mix a b [fac v|facnode id]|fresnel [ior v]|
//!        noise|checker [scale v] [color r g b] [color2 r g b]|
//!        ramp <input> [color..] [color2..]|bump <input> [strength v]
//! shader <objek> output <id> | clear | list
//! geonodes <hasil> node <id> input <objek>|
//!        distribute <input> [count n] [seed n]|grid nx ny [spacing v]|
//!        instance <titik> <objek> [scale v] [random v]|
//!        transform <input> [move..] [rotate..] [scale..]|
//!        join a b|boolean a b union|difference|intersect|
//!        extrude <input> [dist v]
//! geonodes <hasil> output <id>
//! comp node <id> render [pathtrace] [width w] [height h]|
//!        grease [width w] [height h] [frame n]|blur <in> [radius n]|
//!        glare <in> [threshold v] [strength v]|
//!        colorbalance <in> [lift v] [gamma v] [gain v]|
//!        vignette <in> [strength v]|alphaover <bg> <fg> [opacity v]
//! comp output <id> <path.png>
//! grease stroke [frame n] [color r g b] [width w] [fill] points x y ..
//! grease render <path.png> [width w] [height h] [frame n] [over]
//! grease anim <prefix> <f0> <f1> [gif path] [mp4 path] [over]
//! seq clip <path> [trim s] [duration s] ; seq text <kata..>
//! seq crossfade <detik> ; seq render <out.mp4> [fps n]
//! trackpoint <nama> <x> <y>
//! track <prefix> <f0> <f1> [ext png|ppm] [template r] [search r] [apply]
//! exportusd <path.usda> ; exportfbx <path.fbx>
//! import <nama> <path.obj|.stl|.glb|.usda|.fbx>
//! ```
//! Perbaikan kekurangan 2:
//! ```text
//! volume <densitas> [color r g b] [min x y z] [max x y z] | volume off
//! render <path.png> ... [alpha]     PNG RGBA alpha cakupan sejati
//! paintbrush <obj> <u> <v> <radius> <r> <g> <b> [strength]
//! fcurve <target> insert <frame> <kanal> <nilai...>
//! grease stroke [layer n] [pressure p1 p2 ..] ... points ..
//! grease layer <n> hide|show
//! seq audio <path> [fadein s] [fadeout s] [volume v]
//! pnp_point <x> <y> <z> <u> <v> ; pnp_solve <focal> <cx> <cy> [apply]
//! exportusd <path.usda>             USDA + timeSamples animasi
//! exportfbx <path.fbx> [binary]     ASCII+animasi/kamera atau binary
//! ```
//! Perbaikan kekurangan 3:
//! ```text
//! volume <densitas> ... [noise <skala> <amp>]  volumetrik heterogen
//! render <path.png> pathtrace ... [denoise-aov [kekuatan]]
//!        [caustics <jumlah-photon-per-lampu>]
//! thicken <obj> <tebal>        ketebalan cloth/soft bake -> manifold
//! cloth/softbody ... [sciter <n>]  iterasi self-collision
//! fluid <nama> count <n> ... [fast] [surface [smooth <n>] [cell <x>]]
//!        fast = spatial hash, count sampai 12000
//! uvpack <obj> [margin]        pack UV island ke 0..1
//! paint3d <obj> x y z <radius> <r> <g> <b> [strength]
//! fcurve <src> copy <dst> [kanal] [offset <frame>]
//! fcurve <target> mirror <f0> <f1> [kanal]
//! shadergroup save <nama> <obj> | apply <nama> <obj> | list
//! keyframe <obj> <frame> [color r g b] [emission r g b]
//!          [roughness v] [metallic v]   animasi material
//! bundle_point <id> x y z ; bundle_cam <frame> x y z [look x y z]
//! bundle_obs <frame> <id> <u> <v>
//! bundle_solve <focal> <cx> <cy> [rounds <n>] [apply] ; bundle_clear
//! textttfkern <nama> <font.ttf> <tinggi> <tebal> <teks...>
//!        kerning tabel kern + ligature ff/fi/fl/ffi/ffl
//! exportusd <path.usda>        USDA animasi material+kamera penuh
//! ```
//! Langkah yang merusak mesh yang tadinya manifold tertutup
//! di-rollback dan dilaporkan sebagai error (ciri khas Sculpta).
use crate::anim::{self, Bone, Ease, LoopMode, ShapeKeySet};
use crate::csg::BoolOp;
use crate::import;
use crate::mesh::*;
use crate::ops::{self, Axis};
use crate::prim;
use crate::render::{self, RenderSettings};
use crate::sim;
use crate::stage6::{self, CompGraph, CompNodeKind, GeoGraph,
    GeoNodeKind, SeqClip, Sequencer, ShaderGraph, ShaderNodeKind, Stroke};

/// Hasil menjalankan script: scene akhir + log tiap langkah.
pub struct RunResult {
    pub scene: Scene,
    pub log: Vec<String>,
    /// Path PNG hasil perintah `render`.
    pub renders: Vec<String>,
}

fn num(tok: &[&str], i: usize, line: usize) -> Result<f64, String> {
    let v = tok.get(i)
        .ok_or_else(|| format!("baris {}: argumen kurang", line))?
        .parse::<f64>()
        .map_err(|_| format!("baris {}: '{}' bukan angka", line, tok[i]))?;
    // nan/inf/infinity lolos parse f64 Rust tapi merusak mesh,
    // render, dan audit secara diam-diam: tolak di semua tempat.
    if !v.is_finite() {
        return Err(format!(
            "baris {}: '{}' bukan angka berhingga (nan/inf tidak diterima)",
            line, tok[i]));
    }
    Ok(v)
}

/// Dimensi/radius/skala yang secara fisik harus > 0. Koordinat
/// posisi negatif TIDAK lewat sini (itu sah).
fn positif(v: f64, line: usize, apa: &str) -> Result<f64, String> {
    if !v.is_finite() {
        return Err(format!(
            "baris {}: {} '{}' bukan angka berhingga (nan/inf tidak \
             diterima)",
            line, apa, v));
    }
    if v > 0.0 { Ok(v) } else {
        Err(format!(
            "baris {}: {} harus > 0 (dapat {}); ukuran/radius/skala \
             nol atau negatif merusak manifold (untuk cermin pakai \
             perintah mirror)",
            line, apa, v))
    }
}

/// Dimensi primitif: > 0 dan tidak absurd (<= 1e9 satuan scene,
/// sesudah faktor unit) supaya koordinat vertex tetap berhingga.
fn dimensi(v: f64, line: usize, apa: &str) -> Result<f64, String> {
    let v = positif(v, line, apa)?;
    if v > 1e9 {
        return Err(format!(
            "baris {}: {} terlalu besar ({} > 1000000000 satuan scene)",
            line, apa, v));
    }
    Ok(v)
}

fn nonnegatif(v: f64, line: usize, apa: &str) -> Result<f64, String> {
    if v >= 0.0 && v.is_finite() { Ok(v) } else {
        Err(format!("baris {}: {} harus >= 0 (dapat {})", line, apa, v))
    }
}

/// Exposure = pengali kecerahan: 1.0 normal, >1 lebih terang,
/// 0<e<1 lebih gelap. Negatif/nol membuat gambar hitam total.
fn cek_exposure(v: f64, line: usize) -> Result<f64, String> {
    if v > 0.0 && v.is_finite() { Ok(v) } else {
        Err(format!(
            "baris {}: exposure harus > 0 (dapat {}); exposure adalah \
             pengali kecerahan, 1.0 = normal, 1.5 = lebih terang, \
             0.5 = lebih gelap",
            line, v))
    }
}

fn cek_fps(v: f64, line: usize) -> Result<f64, String> {
    if v > 0.0 && v <= 1000.0 && v.is_finite() { Ok(v) } else {
        Err(format!(
            "baris {}: fps harus > 0 dan <= 1000 (dapat {})", line, v))
    }
}

/// Resolusi render: minimum 16x16 (0x0 dulu diam-diam jadi 1x1),
/// maksimum 8192 per sisi dan 32 megapiksel total.
fn cek_resolusi(w: usize, h: usize, line: usize, konteks: &str)
    -> Result<(usize, usize), String> {
    if w < 16 || h < 16 || w > 8192 || h > 8192
        || (w as u128) * (h as u128) > 33_554_432 {
        return Err(format!(
            "baris {}: resolusi {} {}x{} tidak valid; harus antara \
             16x16 dan 8192x8192 dengan total <= 33554432 piksel \
             (32 megapiksel)",
            line, konteks, w, h));
    }
    Ok((w, h))
}

/// Jumlah bulat positif berbatas (samples, aa, shadow-size, ...).
/// Nilai pecahan/negatif ditolak, bukan dipotong diam-diam.
fn cek_jumlah(v: f64, line: usize, apa: &str, maks: usize)
    -> Result<usize, String> {
    if v >= 1.0 && v <= maks as f64 && v.fract() == 0.0 && v.is_finite() {
        Ok(v as usize)
    } else {
        Err(format!(
            "baris {}: {} harus bilangan bulat 1..={} (dapat {})",
            line, apa, maks, v))
    }
}

/// Parameter segmen opsional primitif: token bukan "at" harus
/// bilangan bulat >= minimum, bukan diam-diam diganti default.
fn seg_arg(tok: &[&str], i: usize, default: usize, min: usize,
           line: usize, apa: &str) -> Result<usize, String> {
    // Segmen opsional hanya sebelum `at x y z`; token sesudah
    // `at` adalah koordinat, bukan segmen (mis. sphere b 1 at
    // 2.6 0 1 -> segmen/rings default).
    if tok[..i.min(tok.len())].contains(&"at") {
        return Ok(default);
    }
    match tok.get(i) {
        None => Ok(default),
        Some(t) if *t == "at" => Ok(default),
        Some(t) => {
            let v: usize = t.parse().map_err(|_| format!(
                "baris {}: {} '{}' harus bilangan bulat >= {}",
                line, apa, t, min))?;
            if v < min {
                return Err(format!(
                    "baris {}: {} harus >= {} (dapat {})",
                    line, apa, min, v));
            }
            Ok(v)
        }
    }
}

fn total_scene(st: &State) -> (u128, u128) {
    st.scene.objects.iter().fold((0u128, 0u128), |(v, f), o| {
        (v + o.mesh.vertices.len() as u128,
         f + o.mesh.faces.len() as u128)
    })
}

/// Cek estimasi vertex/face SEBELUM alokasi mesh: per primitif/
/// objek <= 2 juta vertex & 2 juta face, total scene <= 8 juta
/// vertex & 8 juta face. `ganti` = (vertex, face) objek lama yang
/// akan digantikan hasil operasi (0 bila objek baru).
fn cek_ukuran_mesh(st: &State, line: usize, apa: &str,
                   est_vertex: u128, est_face: u128,
                   ganti: (u128, u128)) -> Result<(), String> {
    if est_vertex > prim::MAX_VERTEX_PER_PRIMITIF as u128
        || est_face > prim::MAX_FACE_PER_PRIMITIF as u128 {
        return Err(format!(
            "baris {}: {} terlalu besar: estimasi {} vertex / {} face \
             melebihi batas per primitif/objek {} vertex / {} face; \
             kecilkan jumlah segmen/level/count",
            line, apa, est_vertex, est_face,
            prim::MAX_VERTEX_PER_PRIMITIF, prim::MAX_FACE_PER_PRIMITIF));
    }
    let (tv, tf) = total_scene(st);
    let (nv, nf) = (tv - ganti.0.min(tv) + est_vertex,
                    tf - ganti.1.min(tf) + est_face);
    if nv > prim::MAX_VERTEX_SCENE as u128
        || nf > prim::MAX_FACE_SCENE as u128 {
        return Err(format!(
            "baris {}: {} membuat total scene terlalu besar: estimasi \
             {} vertex / {} face melebihi batas total scene {} vertex \
             / {} face",
            line, apa, nv, nf,
            prim::MAX_VERTEX_SCENE, prim::MAX_FACE_SCENE));
    }
    Ok(())
}

/// Estimasi hasil operasi yang mengubah objek `name` di tempat
/// (subdivide/array/mirror/dll): objek lama digantikan hasilnya
/// dalam hitungan total scene.
fn cek_operasi(st: &State, line: usize, apa: &str, name: &str,
               est_vertex: u128, est_face: u128) -> Result<(), String> {
    let ganti = st.scene.get(name)
        .map(|o| (o.mesh.vertices.len() as u128,
                  o.mesh.faces.len() as u128))
        .unwrap_or((0, 0));
    cek_ukuran_mesh(st, line, apa, est_vertex, est_face, ganti)
}

fn ukuran_objek(st: &State, name: &str) -> (u128, u128) {
    st.scene.get(name)
        .map(|o| (o.mesh.vertices.len() as u128,
                  o.mesh.faces.len() as u128))
        .unwrap_or((0, 0))
}

fn at_offset(tok: &[&str], line: usize) -> Result<Option<V3>, String> {
    if let Some(p) = tok.iter().position(|t| *t == "at") {
        Ok(Some([num(tok, p + 1, line)?, num(tok, p + 2, line)?,
                 num(tok, p + 3, line)?]))
    } else { Ok(None) }
}

fn axis_arg(tok: &[&str], i: usize, line: usize) -> Result<Axis, String> {
    match tok.get(i) {
        None => Ok(Axis::Z),
        Some(s) => Axis::parse(s).ok_or_else(||
            format!("baris {}: sumbu '{}' tidak dikenal (x|y|z)", line, s)),
    }
}

/// Cari opsi `ease <nama>` / `bezier x1 y1 x2 y2` di token.
fn ease_arg(tok: &[&str], line: usize) -> Result<Ease, String> {
    let mut ease = Ease::Linear;
    let mut i = 0;
    while i < tok.len() {
        match tok[i] {
            "ease" => {
                let n = tok.get(i + 1).copied().unwrap_or("");
                ease = Ease::parse(n).ok_or_else(|| format!(
                    "baris {}: easing '{}' tidak dikenal (linear|ease-in|ease-out|ease-in-out|constant)",
                    line, n))?;
                i += 2;
            }
            "bezier" => {
                ease = Ease::Bezier(num(tok, i + 1, line)?,
                    num(tok, i + 2, line)?, num(tok, i + 3, line)?,
                    num(tok, i + 4, line)?);
                i += 5;
            }
            _ => i += 1,
        }
    }
    Ok(ease)
}

/// Cari grup `<kunci> x y z` di token mulai indeks `from`.
fn vec_arg(tok: &[&str], key: &str, line: usize)
    -> Result<Option<V3>, String> {
    match tok.iter().position(|t| *t == key) {
        Some(p) => Ok(Some([num(tok, p + 1, line)?,
                             num(tok, p + 2, line)?,
                             num(tok, p + 3, line)?])),
        None => Ok(None),
    }
}

struct State {
    scene: Scene,
    log: Vec<String>,
    undo_stack: Vec<Scene>,
    redo_stack: Vec<Scene>,
    grid: Option<f64>,
    unit: f64,
    comp: CompGraph,
    grease: Vec<Stroke>,
    seq: Sequencer,
    geo: std::collections::HashMap<String, GeoGraph>,
    trackpoints: Vec<(String, [f64; 2])>,
    pnp_points: Vec<(V3, [f64; 2])>,
    /// Volumetrik heterogen perbaikan3: (skala noise, amplitudo).
    volume_noise: (f64, f64),
    /// Node group shader tersimpan (shadergroup save/apply).
    shader_groups: std::collections::HashMap<String, ShaderGraph>,
    /// Bundle adjustment: titik id -> tebakan awal XYZ.
    bundle_points: Vec<(String, V3)>,
    /// Bundle adjustment: frame -> pose kamera awal.
    bundle_cams: Vec<(f64, crate::perbaikan3::BundleCamera)>,
    /// Bundle adjustment: (frame, id titik, piksel u v).
    bundle_obs: Vec<(f64, String, [f64; 2])>,
}

impl State {
    fn snap_vec(&self, v: V3) -> V3 {
        match self.grid {
            Some(g) if g > 0.0 => {
                let s = |x: f64| (x / g).round() * g;
                [s(v[0]), s(v[1]), s(v[2])]
            }
            _ => v,
        }
    }
}

/// Jalankan script .sculpt dari string.
pub fn run_script(src: &str) -> Result<RunResult, String> {
    let mut st = State { scene: Scene::default(), log: Vec::new(),
        undo_stack: Vec::new(), redo_stack: Vec::new(),
        grid: None, unit: 1.0, comp: CompGraph::default(),
        grease: Vec::new(), seq: Sequencer::default(),
        geo: std::collections::HashMap::new(), trackpoints: Vec::new(),
        pnp_points: Vec::new(), volume_noise: (1.5, 0.0),
        shader_groups: std::collections::HashMap::new(),
        bundle_points: Vec::new(), bundle_cams: Vec::new(),
        bundle_obs: Vec::new() };
    let mut renders: Vec<String> = Vec::new();

    // Variabel + loop (let/for/repeat) diekspansi dulu.
    let expanded = crate::script_expand::expand_script(src)?;
    for (line, raw) in &expanded {
        let line = *line;
        let text = raw.split('#').next().unwrap_or("").trim();
        if text.is_empty() { continue; }
        let tok: Vec<&str> = text.split_whitespace().collect();
        let cmd = tok[0];
        let name = tok.get(1).copied().unwrap_or("");

        match cmd {
            "check" => {
                if name.is_empty() {
                    for o in &st.scene.objects {
                        st.log.push(format!("check {} [{}]{}: {}", o.name,
                            o.collection,
                            if o.visible { "" } else { " (tersembunyi)" },
                            audit(&o.mesh).summary()));
                    }
                } else {
                    let o = st.scene.get(name).ok_or_else(||
                        format!("baris {}: objek '{}' tidak ada", line, name))?;
                    st.log.push(format!("check {}: {}", name,
                                        audit(&o.mesh).summary()));
                }
                continue;
            }
            "list" => {
                if st.scene.objects.is_empty() {
                    st.log.push("list: scene kosong".into());
                }
                for o in &st.scene.objects {
                    st.log.push(format!("list {} [koleksi {}]{} face={}",
                        o.name, o.collection,
                        if o.visible { "" } else { " tersembunyi" },
                        o.mesh.faces.len()));
                }
                continue;
            }
            "distance" => {
                let b = tok.get(2).copied().unwrap_or("");
                let get = |n: &str| st.scene.get(n).ok_or_else(||
                    format!("baris {}: objek '{}' tidak ada", line, n));
                let (oa, ob) = (get(name)?, get(b)?);
                st.log.push(format!("distance {} {} = {:.4}",
                                    name, b, ops::distance(&oa.mesh, &ob.mesh)));
                continue;
            }
            "angle" => {
                let b = tok.get(2).copied().unwrap_or("");
                let c = tok.get(3).copied().unwrap_or("");
                let get = |n: &str| st.scene.get(n).ok_or_else(||
                    format!("baris {}: objek '{}' tidak ada", line, n));
                let (oa, ob, oc) = (get(name)?, get(b)?, get(c)?);
                st.log.push(format!("angle {} {} {} = {:.2} derajat",
                    name, b, c, ops::angle_deg(&oa.mesh, &ob.mesh, &oc.mesh)));
                continue;
            }
            "undo" => {
                match st.undo_stack.pop() {
                    Some(prev) => {
                        st.redo_stack.push(st.scene.clone());
                        st.scene = prev;
                        st.log.push("undo ok".into());
                    }
                    None => st.log.push("undo: tidak ada riwayat".into()),
                }
                continue;
            }
            "redo" => {
                match st.redo_stack.pop() {
                    Some(next) => {
                        st.undo_stack.push(st.scene.clone());
                        st.scene = next;
                        st.log.push("redo ok".into());
                    }
                    None => st.log.push("redo: tidak ada riwayat".into()),
                }
                continue;
            }
            "grid" => {
                match tok.get(1).copied() {
                    Some("off") | None => {
                        st.grid = None;
                        st.log.push("grid off".into());
                    }
                    Some(_) => {
                        let g = positif(num(&tok, 1, line)?, line,
                                        "grid")?;
                        st.grid = Some(g);
                        st.log.push(format!("grid {} (posisi & move di-snap)", g));
                    }
                }
                continue;
            }
            "unit" => {
                let arg = tok.get(1).copied().unwrap_or("");
                st.unit = match arg {
                    "mm" => 0.001,
                    "cm" => 0.01,
                    "m" => 1.0,
                    other => positif(other.parse::<f64>().map_err(|_|
                        format!("baris {}: unit '{}' tidak dikenal (mm|cm|m|faktor)",
                                line, other))?, line, "faktor unit")?,
                };
                st.log.push(format!(
                    "unit {} (skala ukuran primitif baru = {})", arg, st.unit));
                continue;
            }
            "uvcheck" => {
                let o = st.scene.get(name).ok_or_else(||
                    format!("baris {}: objek '{}' tidak ada", line, name))?;
                st.log.push(format!("uvcheck {}: {}", name,
                                    ops::uv_check(&o.mesh)));
                continue;
            }
            "render" => {
                let path = tok.get(1).copied().ok_or_else(||
                    format!("baris {}: render butuh path .png", line))?;
                let mut settings = RenderSettings::default();
                let mut mode = "raster";
                let mut alpha_out = false;
                let (mut bloom, mut bloom_threshold,
                     mut bloom_strength, mut bloom_radius) =
                    (false, 0.6f64, 0.8f64, 6usize);
                let mut i = 2;
                while i < tok.len() {
                    match tok[i] {
                        "raster" | "pathtrace" => { mode = tok[i]; i += 1; }
                        "samples" => {
                            settings.samples = cek_jumlah(
                                num(&tok, i + 1, line)?, line,
                                "samples", 100_000)?;
                            i += 2;
                        }
                        "aa" => {
                            settings.supersample = cek_jumlah(
                                num(&tok, i + 1, line)?, line, "aa", 8)?;
                            i += 2;
                        }
                        "exposure" => {
                            settings.exposure = cek_exposure(
                                num(&tok, i + 1, line)?, line)?;
                            i += 2;
                        }
                        "shadow" => {
                            settings.shadows = tok.get(i + 1)
                                .map(|v| *v != "off").unwrap_or(true);
                            i += 2;
                        }
                        "ao" => {
                            settings.ao = tok.get(i + 1)
                                .map(|v| *v != "off").unwrap_or(true);
                            i += 2;
                        }
                        "denoise-aov" => {
                            settings.denoise_aov = true;
                            if let Some(v) = tok.get(i + 1)
                                .and_then(|t| t.parse::<f64>().ok()) {
                                settings.denoise_strength = nonnegatif(
                                    v, line, "kekuatan denoise")?;
                                i += 1;
                            }
                            i += 1;
                        }
                        "mis" => {
                            settings.mis = tok.get(i + 1)
                                .map(|v| *v != "off").unwrap_or(true);
                            i += 2;
                        }
                        "caustic-bounces" => {
                            settings.caustic_bounces = cek_jumlah(
                                num(&tok, i + 1, line)?, line,
                                "caustic-bounces", 64)?;
                            i += 2;
                        }
                        "caustics" => {
                            settings.caustic_photons = cek_jumlah(
                                num(&tok, i + 1, line)?, line,
                                "caustics (photon per lampu)",
                                10_000_000)?;
                            i += 2;
                        }
                        "denoise" => {
                            settings.denoise = true;
                            if let Some(v) = tok.get(i + 1)
                                .and_then(|t| t.parse::<f64>().ok()) {
                                settings.denoise_strength = nonnegatif(
                                    v, line, "kekuatan denoise")?;
                                i += 1;
                            }
                            i += 1;
                        }
                        "shadow-size" => {
                            settings.shadow_size = cek_jumlah(
                                num(&tok, i + 1, line)?, line,
                                "shadow-size", 8192)?;
                            i += 2;
                        }
                        "ao-radius" => {
                            settings.ao_radius = nonnegatif(
                                num(&tok, i + 1, line)?, line,
                                "ao-radius")?;
                            i += 2;
                        }
                        "bloom" => {
                            bloom = tok.get(i + 1)
                                .map(|v| *v != "off").unwrap_or(true);
                            i += 2;
                        }
                        "bloom-threshold" => {
                            bloom_threshold = nonnegatif(
                                num(&tok, i + 1, line)?, line,
                                "bloom-threshold")?;
                            i += 2;
                        }
                        "bloom-strength" => {
                            bloom_strength = nonnegatif(
                                num(&tok, i + 1, line)?, line,
                                "bloom-strength")?;
                            i += 2;
                        }
                        "bloom-radius" => {
                            bloom_radius = cek_jumlah(
                                num(&tok, i + 1, line)?, line,
                                "bloom-radius", 128)?;
                            i += 2;
                        }
                        "alpha" => { alpha_out = true; i += 1; }
                        "smooth" => { settings.smooth = true; i += 1; }
                        "flat" => { settings.smooth = false; i += 1; }
                        other => {
                            // Dua angka berurutan = lebar tinggi.
                            if let (Ok(w), Ok(h)) = (other.parse::<usize>(),
                                tok.get(i + 1).unwrap_or(&"")
                                    .parse::<usize>()) {
                                let (w, h) = cek_resolusi(
                                    w, h, line, "render")?;
                                settings.width = w;
                                settings.height = h;
                                i += 2;
                            } else {
                                return Err(format!(
                                    "baris {}: opsi render '{}' tidak dikenal",
                                    line, other));
                            }
                        }
                    }
                }
                cek_resolusi(settings.width, settings.height, line,
                             "render")?;
                cek_exposure(settings.exposure, line)?;
                if (settings.width as u128) * (settings.height as u128)
                    * (settings.supersample as u128).pow(2)
                    > 134_217_728 {
                    return Err(format!(
                        "baris {}: render {}x{} aa {} terlalu besar \
                         (piksel x aa^2 > 134217728); kecilkan resolusi \
                         atau aa",
                        line, settings.width, settings.height,
                        settings.supersample));
                }
                settings.volume_noise_scale = st.volume_noise.0;
                settings.volume_noise_amp = st.volume_noise.1;
                let mut scene = st.scene.clone();
                if scene.lights.is_empty() {
                    scene.lights.push(Light::sun([-0.45, 0.35, -1.0]));
                }
                let img = if mode == "pathtrace" {
                    render::render_pathtrace(&scene, &settings)
                } else {
                    render::render_raster(&scene, &settings)
                };
                let img = if bloom {
                    stage6::apply_glare(&img, bloom_threshold,
                                        bloom_strength, bloom_radius)
                } else { img };
                if let Some(parent) = std::path::Path::new(path).parent() {
                    if !parent.as_os_str().is_empty() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                }
                if alpha_out {
                    img.save_png_rgba(path, settings.exposure)
                } else {
                    img.save_png(path, settings.exposure)
                }.map_err(|e| format!("baris {}: {}", line, e))?;
                st.log.push(format!(
                    "render {} {}x{} {} -> {}",
                    mode, settings.width, settings.height,
                    if mode == "pathtrace" {
                        format!("{} samples", settings.samples)
                    } else {
                        format!("aa{} shadow={} ao={}",
                                settings.supersample,
                                settings.shadows, settings.ao)
                    }, path));
                renders.push(path.to_string());
                continue;
            }

            "fcurve" if tok.len() == 2 => {
                for l in anim::fcurve_dump(&st.scene.anim, name) {
                    st.log.push(l);
                }
                continue;
            }
            "evaluate" => {
                let frame = num(&tok, 1, line)?;
                let ev = anim::evaluate(&st.scene, frame);
                st.log.push(format!(
                    "evaluate frame {:.1}: kamera pos=[{:.3},{:.3},{:.3}] look=[{:.3},{:.3},{:.3}] fov={:.1}",
                    frame,
                    ev.camera.position[0], ev.camera.position[1],
                    ev.camera.position[2], ev.camera.target[0],
                    ev.camera.target[1], ev.camera.target[2],
                    ev.camera.fov_deg));
                for o in &ev.objects {
                    let c = o.mesh.centroid();
                    st.log.push(format!(
                        "evaluate {} centroid=[{:.3},{:.3},{:.3}]",
                        o.name, c[0], c[1], c[2]));
                }
                continue;
            }
            "renderanim" => {
                let prefix = tok.get(1).copied().ok_or_else(||
                    format!("baris {}: renderanim butuh prefix path", line))?;
                let f0 = num(&tok, 2, line)?;
                let f1 = num(&tok, 3, line)?;
                let mut settings = RenderSettings::default();
                settings.width = 640;
                settings.height = 480;
                let mut step = 1.0f64;
                let mut fps = st.scene.anim.fps;
                let mut gif_path: Option<String> = None;
                let mut mp4_path: Option<String> = None;
                // Bloom compositor glare di pipeline animasi +
                // cache frame tidak berubah (default aktif).
                let (mut bloom, mut bloom_threshold,
                     mut bloom_strength, mut bloom_radius) =
                    (false, 0.6f64, 0.8f64, 6usize);
                let mut cache = true;
                let mut i = 4;
                while i < tok.len() {
                    match tok[i] {
                        "step" => { step = num(&tok, i + 1, line)?; i += 2; }
                        "aa" => {
                            settings.supersample = cek_jumlah(
                                num(&tok, i + 1, line)?, line, "aa", 8)?;
                            i += 2;
                        }
                        "fps" => {
                            fps = cek_fps(num(&tok, i + 1, line)?, line)?;
                            i += 2;
                        }
                        "exposure" => {
                            settings.exposure = cek_exposure(
                                num(&tok, i + 1, line)?, line)?;
                            i += 2;
                        }
                        "gif" => {
                            gif_path = tok.get(i + 1).map(|s| s.to_string());
                            i += 2;
                        }
                        "mp4" => {
                            mp4_path = tok.get(i + 1).map(|s| s.to_string());
                            i += 2;
                        }
                        "shadow" => {
                            settings.shadows = tok.get(i + 1)
                                .map(|v| *v != "off").unwrap_or(true);
                            i += 2;
                        }
                        "ao" => {
                            settings.ao = tok.get(i + 1)
                                .map(|v| *v != "off").unwrap_or(true);
                            i += 2;
                        }
                        "shadow-size" => {
                            settings.shadow_size = cek_jumlah(
                                num(&tok, i + 1, line)?, line,
                                "shadow-size", 8192)?;
                            i += 2;
                        }
                        "ao-radius" => {
                            settings.ao_radius = nonnegatif(
                                num(&tok, i + 1, line)?, line,
                                "ao-radius")?;
                            i += 2;
                        }
                        "bloom" => {
                            bloom = tok.get(i + 1)
                                .map(|v| *v != "off").unwrap_or(true);
                            i += 2;
                        }
                        "bloom-threshold" => {
                            bloom_threshold = nonnegatif(
                                num(&tok, i + 1, line)?, line,
                                "bloom-threshold")?;
                            i += 2;
                        }
                        "bloom-strength" => {
                            bloom_strength = nonnegatif(
                                num(&tok, i + 1, line)?, line,
                                "bloom-strength")?;
                            i += 2;
                        }
                        "bloom-radius" => {
                            bloom_radius = cek_jumlah(
                                num(&tok, i + 1, line)?, line,
                                "bloom-radius", 128)?;
                            i += 2;
                        }
                        "cache" => {
                            cache = tok.get(i + 1)
                                .map(|v| *v != "off").unwrap_or(true);
                            i += 2;
                        }
                        other => {
                            if let (Ok(w), Ok(h)) = (other.parse::<usize>(),
                                tok.get(i + 1).unwrap_or(&"")
                                    .parse::<usize>()) {
                                let (w, h) = cek_resolusi(
                                    w, h, line, "renderanim")?;
                                settings.width = w;
                                settings.height = h;
                                i += 2;
                            } else {
                                return Err(format!(
                                    "baris {}: opsi renderanim '{}' tidak dikenal",
                                    line, other));
                            }
                        }
                    }
                }
                if step <= 0.0 {
                    return Err(format!("baris {}: step harus > 0", line));
                }
                cek_fps(fps, line)?;
                cek_exposure(settings.exposure, line)?;
                cek_resolusi(settings.width, settings.height, line,
                             "renderanim")?;
                if f1 < f0 || (f1 - f0) / step > 10_000.0 {
                    return Err(format!(
                        "baris {}: renderanim rentang frame {}..{} step \
                         {} tidak valid (f1 >= f0 dan jumlah frame \
                         <= 10001)",
                        line, f0, f1, step));
                }
                if let Some(parent) = std::path::Path::new(prefix).parent() {
                    if !parent.as_os_str().is_empty() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                }
                settings.volume_noise_scale = st.volume_noise.0;
                settings.volume_noise_amp = st.volume_noise.1;
                let mut frames_img = Vec::new();
                let mut frame = f0;
                let mut count = 0usize;
                let mut reused = 0usize;
                let t_start = std::time::Instant::now();
                let mut prev_sig: Option<u64> = None;
                let mut prev_img: Option<render::Image> = None;
                while frame <= f1 + 1e-9 {
                    let mut scene = anim::evaluate(&st.scene, frame);
                    crate::perbaikan3::apply_material_anim(
                        &mut scene, &st.scene, frame);
                    if scene.lights.is_empty() {
                        scene.lights.push(Light::sun([-0.45, 0.35, -1.0]));
                    }
                    // Cache: scene terevaluasi tidak berubah dari
                    // frame sebelumnya -> pakai ulang hasil render
                    // (bloom/subtitle tetap diterapkan per frame).
                    let sig = crate::karakter2d::scene_signature(
                        &scene);
                    let base_img = if cache
                        && prev_sig == Some(sig)
                        && prev_img.is_some() {
                        reused += 1;
                        prev_img.clone().unwrap()
                    } else {
                        let img = render::render_raster(
                            &scene, &settings);
                        prev_sig = Some(sig);
                        prev_img = Some(img.clone());
                        img
                    };
                    let mut img = if bloom {
                        stage6::apply_glare(&base_img,
                            bloom_threshold, bloom_strength,
                            bloom_radius)
                    } else { base_img };
                    // Subtitle berwaktu: waktu = frame / fps.
                    crate::karakter2d::draw_subtitle(
                        &mut img, &st.scene, frame / fps);
                    let path = format!("{}-{:04}.png", prefix,
                                       frame.round() as i64);
                    img.save_png(&path, settings.exposure)
                        .map_err(|e| format!("baris {}: {}", line, e))?;
                    if gif_path.is_some() { frames_img.push(img); }
                    count += 1;
                    frame += step;
                }
                st.log.push(format!(
                    "renderanim {} frame ({}..{} step {}) {}x{} raster -> {}-NNNN.png (cache dipakai ulang {} frame, bloom={}, {:.2} detik)",
                    count, f0, f1, step,
                    settings.width, settings.height, prefix,
                    reused, bloom,
                    t_start.elapsed().as_secs_f64()));
                let ada_gif = gif_path.is_some();
                if let Some(gp) = gif_path {
                    if let Some(parent) =
                        std::path::Path::new(&gp).parent() {
                        if !parent.as_os_str().is_empty() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                    }
                    let bytes = anim::encode_gif(&frames_img, fps,
                                                 settings.exposure);
                    std::fs::write(&gp, &bytes).map_err(|e| format!(
                        "baris {}: gagal tulis GIF {}: {}", line, gp, e))?;
                    st.log.push(format!(
                        "renderanim gif {} frame fps={} -> {} ({} byte)",
                        frames_img.len(), fps, gp, bytes.len()));
                    renders.push(gp);
                }
                if let Some(mp) = mp4_path {
                    // MP4 H.264 via FFmpeg eksternal (keputusan Black),
                    // dari PNG sequence yang baru ditulis.
                    if let Some(parent) =
                        std::path::Path::new(&mp).parent() {
                        if !parent.as_os_str().is_empty() {
                            let _ = std::fs::create_dir_all(parent);
                        }
                    }
                    let ffmpeg = std::env::var("SCULPTA_FFMPEG")
                        .unwrap_or_else(|_| "ffmpeg".to_string());
                    let eff_fps = fps / step;
                    let pattern = format!("{}-%04d.png", prefix);
                    let out = std::process::Command::new(&ffmpeg)
                        .args(["-y",
                               "-framerate", &format!("{}", eff_fps),
                               "-start_number",
                               &format!("{}", f0.round() as i64),
                               "-i", &pattern,
                               "-frames:v", &format!("{}", count),
                               "-vf", "pad=ceil(iw/2)*2:ceil(ih/2)*2",
                               "-c:v", "libx264",
                               "-pix_fmt", "yuv420p",
                               "-movflags", "+faststart",
                               &mp])
                        .output();
                    match out {
                        Err(e) if e.kind()
                            == std::io::ErrorKind::NotFound => {
                            return Err(format!(
                                "baris {}: MP4 gagal: ffmpeg tidak ditemukan ({}). Pasang FFmpeg atau set env SCULPTA_FFMPEG. PNG sequence{} tetap dihasilkan.",
                                line, ffmpeg,
                                if ada_gif { " dan GIF" }
                                else { "" }));
                        }
                        Err(e) => {
                            return Err(format!(
                                "baris {}: MP4 gagal menjalankan ffmpeg ({}): {}. PNG sequence tetap dihasilkan.",
                                line, ffmpeg, e));
                        }
                        Ok(o) if !o.status.success() => {
                            let tail: String = String::from_utf8_lossy(
                                &o.stderr).lines().rev().take(5)
                                .collect::<Vec<_>>().into_iter().rev()
                                .collect::<Vec<_>>().join(" | ");
                            return Err(format!(
                                "baris {}: ffmpeg gagal encode MP4 {}: {}. PNG sequence tetap dihasilkan.",
                                line, mp, tail));
                        }
                        Ok(_) => {
                            let bytes = std::fs::metadata(&mp)
                                .map(|m| m.len()).unwrap_or(0);
                            st.log.push(format!(
                                "renderanim mp4 {} frame fps={} H.264 yuv420p via ffmpeg -> {} ({} byte)",
                                count, eff_fps, mp, bytes));
                            renders.push(mp);
                        }
                    }
                }
                continue;
            }
            _ => {}
        }

        let before = st.scene.clone();
        let before_audit: Vec<(String, Audit)> = st.scene.objects.iter()
            .map(|o| (o.name.clone(), audit(&o.mesh))).collect();

        match exec_mutating(&mut st, cmd, name, &tok, text, line) {
            Ok(()) => {
                let mut rusak: Option<String> = None;
                for o in &st.scene.objects {
                    if let Some((_, prev)) = before_audit.iter()
                        .find(|(n, _)| n == &o.name) {
                        let now = audit(&o.mesh);
                        if (prev.is_closed_manifold()
                                && !now.is_closed_manifold())
                            || now.bad_edges > prev.bad_edges {
                            rusak = Some(format!(
                                "objek '{}' jadi bukan manifold tertutup ({} edge terbuka, {} edge rusak)",
                                o.name, now.open_edges, now.bad_edges));
                            break;
                        }
                    }
                }
                if let Some(msg) = rusak {
                    st.scene = before;
                    return Err(format!(
                        "baris {}: langkah '{}' DITOLAK & di-rollback: {}",
                        line, cmd, msg));
                }
                st.undo_stack.push(before);
                if st.undo_stack.len() > 100 { st.undo_stack.remove(0); }
                st.redo_stack.clear();
            }
            Err(e) => {
                st.scene = before;
                return Err(e);
            }
        }
    }
    Ok(RunResult { scene: st.scene, log: st.log, renders })
}

/// Opsi `<kunci> <angka>` di token.
fn opt_num(tok: &[&str], key: &str, line: usize)
    -> Result<Option<f64>, String> {
    match tok.iter().position(|t| *t == key) {
        Some(p) => Ok(Some(num(tok, p + 1, line)?)),
        None => Ok(None),
    }
}
/// Resolusi dari opsi `width w height h` (default 640x480),
/// divalidasi sama seperti render biasa.
fn opt_resolusi(tok: &[&str], line: usize, konteks: &str)
    -> Result<(usize, usize), String> {
    let w = opt_num(tok, "width", line)?.unwrap_or(640.0);
    let h = opt_num(tok, "height", line)?.unwrap_or(480.0);
    if w.fract() != 0.0 || h.fract() != 0.0 {
        return Err(format!(
            "baris {}: resolusi {} harus bilangan bulat (dapat {}x{})",
            line, konteks, w, h));
    }
    let w = if w < 0.0 { 0 } else { w.min(1e9) as usize };
    let h = if h < 0.0 { 0 } else { h.min(1e9) as usize };
    cek_resolusi(w, h, line, konteks)
}

fn opt_exposure(tok: &[&str], line: usize) -> Result<f64, String> {
    cek_exposure(opt_num(tok, "exposure", line)?.unwrap_or(1.0), line)
}

/// Rentang frame simulasi: opsi `frames f0 f1`, default range anim.
fn frames_arg(st: &State, tok: &[&str], line: usize)
    -> Result<(f64, usize), String> {
    match tok.iter().position(|t| *t == "frames") {
        Some(p) => {
            let f0 = num(tok, p + 1, line)?;
            let f1 = num(tok, p + 2, line)?;
            if f1 < f0 || f1 - f0 > 10_000.0 {
                return Err(format!(
                    "baris {}: frames {}..{} tidak valid (f1 >= f0 dan \
                     jumlah frame <= 10001)",
                    line, f0, f1));
            }
            Ok((f0, (f1 - f0) as usize + 1))
        }
        None => {
            let (f0, f1) = (st.scene.anim.frame_start,
                            st.scene.anim.frame_end);
            if f1 < f0 || f1 - f0 > 10_000.0 {
                return Err(format!(
                    "baris {}: rentang anim {}..{} tidak valid untuk \
                     simulasi (jumlah frame <= 10001)",
                    line, f0, f1));
            }
            Ok((f0, (f1 - f0) as usize + 1))
        }
    }
}

/// Muat file tekstur gambar: PNG ber-alpha menjadi
/// `Texture::ImageAlpha` (karakter 2D transparan), PNG pekat
/// dan PPM menjadi `Texture::Image`.
fn load_texture_file(path: &str, line: usize)
    -> Result<Texture, String> {
    if path.to_lowercase().ends_with(".png") {
        let data = std::fs::read(path).map_err(|e| format!(
            "baris {}: gagal baca {}: {}", line, path, e))?;
        let (w, h, pixels) =
            crate::perbaikan2_media::decode_png(&data)
                .map_err(|e| format!("baris {}: {}", line, e))?;
        if pixels.iter().any(|p| p[3] < 0.999) {
            Ok(Texture::ImageAlpha { width: w, height: h, pixels,
                                     scale: 1.0 })
        } else {
            Ok(Texture::Image { width: w, height: h,
                pixels: pixels.iter()
                    .map(|p| [p[0], p[1], p[2]]).collect(),
                scale: 1.0 })
        }
    } else {
        render::load_ppm(path)
            .map_err(|e| format!("baris {}: {}", line, e))
    }
}

fn exec_mutating(st: &mut State, cmd: &str, name: &str, tok: &[&str],
                 text: &str, line: usize) -> Result<(), String> {
    let unit = st.unit;
    macro_rules! add_object {
        ($mesh:expr) => {{
            let mut mesh = $mesh;
            if st.scene.get(name).is_some() {
                return Err(format!("baris {}: nama '{}' sudah dipakai", line, name));
            }
            cek_ukuran_mesh(st, line, cmd,
                mesh.vertices.len() as u128,
                mesh.faces.len() as u128, (0, 0))?;
            if let Some(off) = at_offset(tok, line)? {
                mesh.translate(st.snap_vec(off));
            }
            st.log.push(format!("{} {}: {}", cmd, name, audit(&mesh).summary()));
            st.scene.objects.push(Object::new(name, mesh));
            Ok(())
        }};
    }
    macro_rules! with_obj {
        ($body:expr) => {{
            let o = st.scene.get_mut(name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, name))?;
            let r: Result<(), String> = $body(o);
            r?;
            if let Some(o) = st.scene.get(name) {
                st.log.push(format!("{} {}: {}", cmd, name,
                                    audit(&o.mesh).summary()));
            }
            Ok(())
        }};
    }

    match cmd {
        // Primitif: dimensi > 0 dan estimasi vertex/face dicek
        // SEBELUM alokasi (sphere seg/rings raksasa = error cepat,
        // bukan OOM).
        "box" => {
            let (w, d, h) = (
                dimensi(num(tok, 2, line)? * unit, line, "lebar box")?,
                dimensi(num(tok, 3, line)? * unit, line, "kedalaman box")?,
                dimensi(num(tok, 4, line)? * unit, line, "tinggi box")?);
            cek_ukuran_mesh(st, line, "box", 8, 12, (0, 0))?;
            add_object!(prim::box_mesh(name, w, d, h))
        }
        "cylinder" => {
            let r = dimensi(num(tok, 2, line)? * unit, line,
                            "radius cylinder")?;
            let h = dimensi(num(tok, 3, line)? * unit, line,
                            "tinggi cylinder")?;
            let seg = seg_arg(tok, 4, 32, 3, line,
                              "segmen cylinder")? as u128;
            cek_ukuran_mesh(st, line, "cylinder",
                            2 * seg + 2, 4 * seg, (0, 0))?;
            add_object!(prim::cylinder(name, r, h, seg as usize))
        }
        "sphere" => {
            let r = dimensi(num(tok, 2, line)? * unit, line,
                            "radius sphere")?;
            let seg = seg_arg(tok, 3, 32, 3, line,
                              "segmen sphere")? as u128;
            let rings = seg_arg(tok, 4, 16, 2, line,
                                "rings sphere")? as u128;
            cek_ukuran_mesh(st, line, "sphere",
                            seg * (rings - 1) + 2,
                            2 * seg * (rings - 1), (0, 0))?;
            add_object!(prim::sphere(name, r, seg as usize,
                                     rings as usize))
        }
        "cone" => {
            let r = dimensi(num(tok, 2, line)? * unit, line,
                            "radius cone")?;
            let h = dimensi(num(tok, 3, line)? * unit, line,
                            "tinggi cone")?;
            let seg = seg_arg(tok, 4, 32, 3, line,
                              "segmen cone")? as u128;
            cek_ukuran_mesh(st, line, "cone", seg + 2, 2 * seg, (0, 0))?;
            add_object!(prim::cone(name, r, h, seg as usize))
        }
        "plane" => {
            let w = dimensi(num(tok, 2, line)? * unit, line,
                            "lebar plane")?;
            let d = dimensi(num(tok, 3, line)? * unit, line,
                            "kedalaman plane")?;
            cek_ukuran_mesh(st, line, "plane", 4, 2, (0, 0))?;
            add_object!(prim::plane(name, w, d))
        }
        "torus" => {
            let major = dimensi(num(tok, 2, line)? * unit, line,
                                "radius mayor torus")?;
            let minor = dimensi(num(tok, 3, line)? * unit, line,
                                "radius minor torus")?;
            let seg = seg_arg(tok, 4, 48, 3, line,
                              "segmen torus")? as u128;
            let sides = seg_arg(tok, 5, 24, 3, line,
                                "sisi torus")? as u128;
            cek_ukuran_mesh(st, line, "torus",
                            seg * sides, 2 * seg * sides, (0, 0))?;
            add_object!(prim::torus(name, major, minor,
                                    seg as usize, sides as usize))
        }
        "move" | "rotate" | "scale" | "color" => {
            let v = [num(tok, 2, line)?, num(tok, 3, line)?, num(tok, 4, line)?];
            if cmd == "scale" {
                for (i, sumbu) in ["x", "y", "z"].iter().enumerate() {
                    // Skala 0 meratakan objek (volume 0, manifold
                    // rusak), negatif membalik winding; cermin
                    // punya perintah mirror tersendiri.
                    positif(v[i], line,
                            &format!("skala {} (langkah di-rollback)",
                                     sumbu))?;
                }
                if let Some(o) = st.scene.get(name) {
                    let (mn, mx) = o.mesh.bbox();
                    let terjauh = mn.iter().chain(mx.iter())
                        .fold(0.0f64, |a, c| a.max(c.abs()));
                    let terbesar = v.iter()
                        .fold(0.0f64, |a, c| a.max(c.abs()));
                    if !(terjauh * terbesar).is_finite()
                        || terjauh * terbesar > 1e12 {
                        return Err(format!(
                            "baris {}: skala {:?} terlalu besar untuk \
                             objek '{}' (koordinat hasil melebihi 1e12); \
                             langkah di-rollback",
                            line, v, name));
                    }
                }
            }
            let snapped = st.snap_vec(v);
            let o = st.scene.get_mut(name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, name))?;
            match cmd {
                "move" => o.mesh.translate(snapped),
                "rotate" => o.mesh.rotate_deg(v),
                "scale" => o.mesh.scale_xyz(v),
                _ => o.color = v,
            }
            st.log.push(format!("{} {} ok", cmd, name));
            Ok(())
        }
        "duplicate" => {
            let new_name = tok.get(2).copied().ok_or_else(||
                format!("baris {}: duplicate butuh nama baru", line))?;
            if st.scene.get(new_name).is_some() {
                return Err(format!("baris {}: nama '{}' sudah dipakai",
                                   line, new_name));
            }
            let mut o = st.scene.get(name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, name))?.clone();
            cek_ukuran_mesh(st, line, "duplicate",
                o.mesh.vertices.len() as u128,
                o.mesh.faces.len() as u128, (0, 0))?;
            o.name = new_name.to_string();
            st.scene.objects.push(o);
            st.log.push(format!("duplicate {} -> {}", name, new_name));
            Ok(())
        }
        "union" | "difference" | "intersect" => {
            let (a_name, b_name) = (tok.get(2).copied().unwrap_or(""),
                                    tok.get(3).copied().unwrap_or(""));
            let a_obj = st.scene.get(a_name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, a_name))?.clone();
            let b_mesh = st.scene.get(b_name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, b_name))?
                .mesh.clone();
            let op = match cmd {
                "union" => BoolOp::Union,
                "difference" => BoolOp::Difference,
                _ => BoolOp::Intersect,
            };
            let mesh = if tok.contains(&"exact") {
                let (m, rep) = crate::csg::boolean_exact(
                    &a_obj.mesh, &b_mesh, op, name);
                st.log.push(format!(
                    "boolean exact: fallback={} volume={:.6e} audit_bersih={}",
                    rep.exact_fallbacks, rep.volume, rep.audit_clean));
                m
            } else {
                crate::perbaikan3::boolean_thin(
                    &a_obj.mesh, &b_mesh, op, name)
            };
            let aud = audit(&mesh);
            st.log.push(format!("{} {} = {} {} {}: {}",
                                cmd, name, a_name, cmd, b_name, aud.summary()));
            if !aud.is_closed_manifold() {
                return Err(format!(
                    "baris {}: hasil {} '{}' BUKAN manifold tertutup ({} edge terbuka, {} edge rusak) - langkah ditolak",
                    line, cmd, name, aud.open_edges, aud.bad_edges));
            }
            cek_ukuran_mesh(st, line, cmd,
                mesh.vertices.len() as u128,
                mesh.faces.len() as u128,
                (a_obj.mesh.vertices.len() as u128
                 + st.scene.get(b_name)
                     .map(|o| o.mesh.vertices.len() as u128)
                     .unwrap_or(0),
                 a_obj.mesh.faces.len() as u128
                 + st.scene.get(b_name)
                     .map(|o| o.mesh.faces.len() as u128)
                     .unwrap_or(0)))?;
            st.scene.remove(a_name);
            st.scene.remove(b_name);
            let mut obj = Object::new(name, mesh);
            obj.color = a_obj.color;
            obj.roughness = a_obj.roughness;
            obj.metallic = a_obj.metallic;
            obj.emission = a_obj.emission;
            obj.texture = a_obj.texture.clone();
            obj.collection = a_obj.collection;
            st.scene.objects.push(obj);
            Ok(())
        }
        "delete" => {
            if st.scene.remove(name).is_none() {
                return Err(format!("baris {}: objek '{}' tidak ada", line, name));
            }
            st.log.push(format!("delete {} ok", name));
            Ok(())
        }
        "extrude" | "inset" => {
            let amount = num(tok, 2, line)?;
            if amount == 0.0 {
                return Err(format!(
                    "baris {}: {} amount tidak boleh 0", line, cmd));
            }
            // Seleksi bebas: `face 0,1,2` atau `group <nama>`;
            // tanpa itu region menghadap sumbu [x|y|z] (default z).
            let sel: Option<Vec<usize>> = match tok.get(3).copied() {
                Some("face") => {
                    let list = tok.get(4).copied().ok_or_else(|| format!(
                        "baris {}: {} face butuh daftar indeks (mis. 0,1,2)",
                        line, cmd))?;
                    let mut v = Vec::new();
                    for part in list.split(',') {
                        v.push(part.parse::<usize>().map_err(|_| format!(
                            "baris {}: indeks face '{}' bukan angka",
                            line, part))?);
                    }
                    Some(v)
                }
                Some("group") => {
                    let gname = tok.get(4).copied().ok_or_else(|| format!(
                        "baris {}: {} group butuh nama grup", line, cmd))?;
                    let o = st.scene.get(name).ok_or_else(|| format!(
                        "baris {}: objek '{}' tidak ada", line, name))?;
                    let v = ops::faces_of_group(&o.mesh, gname);
                    if v.is_empty() {
                        return Err(format!(
                            "baris {}: grup '{}' tidak ada/kosong di '{}'",
                            line, gname, name));
                    }
                    Some(v)
                }
                _ => None,
            };
            match sel {
                Some(faces) => with_obj!(|o: &mut Object| {
                    let r = if cmd == "extrude" {
                        ops::extrude_faces(&mut o.mesh, &faces, amount)
                    } else {
                        ops::inset_faces(&mut o.mesh, &faces, amount)
                    };
                    r.map_err(|e| format!("baris {}: {}", line, e))
                }),
                None => {
                    let axis = axis_arg(tok, 3, line)?;
                    with_obj!(|o: &mut Object| {
                        let r = if cmd == "extrude" {
                            ops::extrude(&mut o.mesh, amount, axis)
                        } else {
                            ops::inset(&mut o.mesh, amount, axis)
                        };
                        r.map_err(|e| format!("baris {}: {}", line, e))
                    })
                }
            }
        }
        "bevel" => {
            let width = positif(num(tok, 2, line)?, line,
                                "lebar bevel")?;
            let segments = seg_arg(tok, 3, 1, 1, line,
                                   "segmen bevel")?;
            if segments > 64 {
                return Err(format!(
                    "baris {}: segmen bevel harus <= 64 (dapat {})",
                    line, segments));
            }
            let (v, f) = ukuran_objek(st, name);
            cek_operasi(st, line, "bevel", name,
                        v * (segments as u128 + 2),
                        f * (2 * segments as u128 + 2))?;
            with_obj!(|o: &mut Object| {
                // segments >= 2 = profil busur sejati; 1 = chamfer.
                let r = if segments >= 2 {
                    ops::bevel_arc(&mut o.mesh, width, segments)
                } else {
                    ops::bevel(&mut o.mesh, width, segments)
                };
                r.map_err(|e| format!("baris {}: {}", line, e))
            })
        }
        "subdivide" => {
            let levels = seg_arg(tok, 2, 1, 1, line,
                                 "level subdivide")?;
            // Tiap level: face x4. Cek sebelum alokasi supaya
            // subdivide berulang/level raksasa error, bukan OOM.
            let (v, f) = ukuran_objek(st, name);
            let kali = 4u128.saturating_pow(levels.min(64) as u32);
            cek_operasi(st, line, "subdivide", name,
                        v + f.saturating_mul(kali) / 2,
                        f.saturating_mul(kali))?;
            with_obj!(|o: &mut Object| { ops::subdivide_linear(&mut o.mesh, levels); Ok(()) })
        }
        "subdivision" | "smooth" => {
            // Default Catmull-Clark (quad direkonstruksi dari
            // segitiga koplanar); `loop` = skema Loop lama.
            let mut levels = 1usize;
            let mut cc = true;
            for t in &tok[2..] {
                match *t {
                    "cc" | "catmull-clark" => cc = true,
                    "loop" => cc = false,
                    other => levels = other.parse::<usize>()
                        .map_err(|_| format!(
                            "baris {}: opsi subdivision '{}' tidak dikenal (levels|cc|loop)",
                            line, other))?,
                }
            }
            if levels == 0 {
                return Err(format!(
                    "baris {}: level subdivision harus >= 1", line));
            }
            let (v, f) = ukuran_objek(st, name);
            let kali = 4u128.saturating_pow(levels.min(64) as u32);
            cek_operasi(st, line, "subdivision", name,
                        v + f.saturating_mul(kali) / 2,
                        f.saturating_mul(kali))?;
            with_obj!(|o: &mut Object| {
                if cc { ops::subdivision_cc(&mut o.mesh, levels); }
                else { ops::subdivision_smooth(&mut o.mesh, levels); }
                Ok(())
            })
        }
        "loopcut" => {
            let axis = axis_arg(tok, 2, line)?;
            let pos = num(tok, 3, line)?;
            let mut point = [0.0; 3];
            point[axis.index()] = pos;
            with_obj!(|o: &mut Object| ops::knife(&mut o.mesh, axis.vec(), point)
                .map_err(|e| format!("baris {}: {}", line, e)))
        }
        "knife" => {
            let n = [num(tok, 2, line)?, num(tok, 3, line)?, num(tok, 4, line)?];
            let p = [num(tok, 5, line)?, num(tok, 6, line)?, num(tok, 7, line)?];
            with_obj!(|o: &mut Object| ops::knife(&mut o.mesh, n, p)
                .map_err(|e| format!("baris {}: {}", line, e)))
        }
        "mirror" => {
            let axis = axis_arg(tok, 2, line)?;
            let pos = tok.get(3).map(|_| num(tok, 3, line)).transpose()?
                .unwrap_or(0.0);
            let (v, f) = ukuran_objek(st, name);
            cek_operasi(st, line, "mirror", name, 2 * v, 2 * f)?;
            with_obj!(|o: &mut Object| { ops::mirror(&mut o.mesh, axis, pos); Ok(()) })
        }
        "array" => {
            let count = tok.get(2).and_then(|t| t.parse::<usize>().ok())
                .filter(|c| *c >= 1)
                .ok_or_else(|| format!(
                    "baris {}: array butuh count bilangan bulat >= 1",
                    line))?;
            let offset = [num(tok, 3, line)?, num(tok, 4, line)?,
                          num(tok, 5, line)?];
            let (v, f) = ukuran_objek(st, name);
            cek_operasi(st, line, "array", name,
                        v * count as u128, f * count as u128)?;
            with_obj!(|o: &mut Object| { ops::array(&mut o.mesh, count, offset); Ok(()) })
        }
        "solidify" => {
            let thickness = num(tok, 2, line)?;
            if thickness == 0.0 {
                return Err(format!(
                    "baris {}: solidify ketebalan tidak boleh 0", line));
            }
            let (v, f) = ukuran_objek(st, name);
            cek_operasi(st, line, "solidify", name, 2 * v, 3 * f)?;
            with_obj!(|o: &mut Object| { ops::solidify(&mut o.mesh, thickness); Ok(()) })
        }
        "screw" => {
            let angle = num(tok, 2, line)?;
            let steps = tok.get(3).and_then(|t| t.parse::<usize>().ok())
                .filter(|c| *c >= 1)
                .ok_or_else(|| format!(
                    "baris {}: screw butuh steps bilangan bulat >= 1",
                    line))?;
            let height = num(tok, 4, line)?;
            let (v, f) = ukuran_objek(st, name);
            cek_operasi(st, line, "screw", name,
                        v * (steps as u128 + 1),
                        f + 2 * v * steps as u128)?;
            with_obj!(|o: &mut Object| ops::screw(&mut o.mesh, angle, steps, height)
                .map_err(|e| format!("baris {}: {}", line, e)))
        }
        "displace" => {
            let amp = num(tok, 2, line)?;
            let freq = num(tok, 3, line)?;
            with_obj!(|o: &mut Object| { ops::displace(&mut o.mesh, amp, freq); Ok(()) })
        }
        "curve" | "bezier" => {
            let mut p = [[0.0; 3]; 4];
            for i in 0..4 {
                for k in 0..3 { p[i][k] = num(tok, 2 + i * 3 + k, line)? * unit; }
            }
            for titik in p.iter().flatten() {
                if !titik.is_finite() || titik.abs() > 1e12 {
                    return Err(format!(
                        "baris {}: titik kontrol curve terlalu besar \
                         ({})",
                        line, titik));
                }
            }
            let seg = seg_arg(tok, 14, 32, 2, line,
                              "segmen curve")? as u128;
            let radius = dimensi(
                tok.get(15).filter(|t| **t != "at")
                    .map(|_| num(tok, 15, line)).transpose()?
                    .unwrap_or(0.1) * unit,
                line, "radius curve")?;
            let sides = seg_arg(tok, 16, 12, 3, line,
                                "sisi curve")? as u128;
            cek_ukuran_mesh(st, line, "curve",
                            (seg + 1) * sides + 2,
                            2 * seg * sides + 2 * sides, (0, 0))?;
            add_object!(ops::bezier_tube(name, p, seg as usize,
                                         radius, sides as usize))
        }
        "text" | "textstroke" => {
            let size = dimensi(num(tok, 2, line)? * unit, line,
                               "tinggi teks")?;
            let depth = dimensi(num(tok, 3, line)? * unit, line,
                                "tebal teks")?;
            let mut rest = text;
            for _ in 0..4 {
                rest = rest.trim_start();
                match rest.find(char::is_whitespace) {
                    Some(i) => rest = &rest[i..],
                    None => { rest = ""; break; }
                }
            }
            let content = rest.trim();
            if content.is_empty() {
                return Err(format!("baris {}: text butuh isi teks", line));
            }
            let nchar = content.chars().count() as u128;
            cek_ukuran_mesh(st, line, cmd,
                            nchar * 300, nchar * 450, (0, 0))?;
            let mesh = if cmd == "textstroke" {
                ops::text3d_stroke(name, content, size, depth)
            } else {
                ops::text3d(name, content, size, depth)
            }.map_err(|e| format!("baris {}: {}", line, e))?;
            add_object!(mesh)
        }
        "textttf" => {
            let font_path = tok.get(2).copied().ok_or_else(|| format!(
                "baris {}: textttf butuh path font .ttf", line))?;
            let size = dimensi(num(tok, 3, line)? * unit, line,
                               "tinggi teks")?;
            let depth = dimensi(num(tok, 4, line)? * unit, line,
                                "tebal teks")?;
            let mut rest = text;
            for _ in 0..5 {
                rest = rest.trim_start();
                match rest.find(char::is_whitespace) {
                    Some(i) => rest = &rest[i..],
                    None => { rest = ""; break; }
                }
            }
            let content = rest.trim();
            if content.is_empty() {
                return Err(format!("baris {}: textttf butuh isi teks", line));
            }
            let nchar = content.chars().count() as u128;
            cek_ukuran_mesh(st, line, "textttf",
                            nchar * 2000, nchar * 3000, (0, 0))?;
            let font = std::fs::read(font_path).map_err(|e| format!(
                "baris {}: gagal baca font {}: {}", line, font_path, e))?;
            let mesh = crate::perbaikan2_media::text_ttf_mesh(
                name, &font, content, size, depth)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            add_object!(mesh)
        }
        "import" => {
            let path = tok.get(2).copied().ok_or_else(||
                format!("baris {}: import butuh path", line))?;
            let objects = import::from_file(path)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            for (i, mut obj) in objects.into_iter().enumerate() {
                let new_name = if i == 0 { name.to_string() }
                    else if obj.name != name { obj.name.clone() }
                    else { format!("{}_{}", name, i + 1) };
                if st.scene.get(&new_name).is_some() {
                    return Err(format!("baris {}: nama '{}' sudah dipakai",
                                       line, new_name));
                }
                cek_ukuran_mesh(st, line, "import",
                    obj.mesh.vertices.len() as u128,
                    obj.mesh.faces.len() as u128, (0, 0))?;
                obj.name = new_name;
                st.log.push(format!("import {} (dari {}): {}",
                                    obj.name, path, audit(&obj.mesh).summary()));
                st.scene.objects.push(obj);
            }
            Ok(())
        }
        "uv" => {
            let mode = tok.get(2).copied().unwrap_or("box");
            let scale_uv = tok.get(3)
                .map(|_| num(tok, 3, line)).transpose()?.unwrap_or(1.0);
            let o = st.scene.get_mut(name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, name))?;
            o.mesh.uv_unwrap_corners(mode, scale_uv)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            st.log.push(format!(
                "uv {} {} ok (UV per-corner, {} corner seam)",
                name, mode, o.mesh.uv_seam_corner_count()));
            Ok(())
        }
        "snap" => {
            let grid = positif(num(tok, 2, line)?, line, "grid snap")?;
            with_obj!(|o: &mut Object| { ops::snap(&mut o.mesh, grid); Ok(()) })
        }
        "collection" | "layer" => {
            let coll = tok.get(2).copied().ok_or_else(||
                format!("baris {}: collection butuh nama", line))?;
            let o = st.scene.get_mut(name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, name))?;
            o.collection = coll.to_string();
            st.log.push(format!("collection {} -> {}", name, coll));
            Ok(())
        }
        "hide" | "show" => {
            let o = st.scene.get_mut(name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, name))?;
            o.visible = cmd == "show";
            st.log.push(format!("{} {} ok", cmd, name));
            Ok(())
        }

        "camera" => {
            let pos = [num(tok, 1, line)?, num(tok, 2, line)?,
                       num(tok, 3, line)?];
            st.scene.camera.position = pos;
            let mut i = 4;
            while i < tok.len() {
                match tok[i] {
                    "look" => {
                        st.scene.camera.target = [num(tok, i + 1, line)?,
                            num(tok, i + 2, line)?, num(tok, i + 3, line)?];
                        i += 4;
                    }
                    "fov" => {
                        let fov = num(tok, i + 1, line)?;
                        if !(fov > 0.0 && fov < 180.0) {
                            return Err(format!(
                                "baris {}: fov kamera harus 0 < fov \
                                 < 180 derajat (dapat {})",
                                line, fov));
                        }
                        st.scene.camera.fov_deg = fov;
                        i += 2;
                    }
                    "focus" => {
                        // Jarak fokus DOF; 0 = otomatis ke target.
                        st.scene.camera.focus_distance = nonnegatif(
                            num(tok, i + 1, line)?, line,
                            "focus kamera")?;
                        i += 2;
                    }
                    "aperture" => {
                        // Radius bukaan lensa DOF; 0 = pinhole.
                        st.scene.camera.aperture = nonnegatif(
                            num(tok, i + 1, line)?, line,
                            "aperture kamera")?;
                        i += 2;
                    }
                    "fstop" => {
                        let f = num(tok, i + 1, line)?;
                        if !(f > 0.0) {
                            return Err(format!(
                                "baris {}: fstop harus > 0 (dapat {})",
                                line, f));
                        }
                        st.scene.camera.aperture =
                            crate::mesh::Camera::aperture_from_fstop(f);
                        i += 2;
                    }
                    other => return Err(format!(
                        "baris {}: opsi camera '{}' tidak dikenal (look|fov|focus|aperture|fstop)",
                        line, other)),
                }
            }
            st.log.push(format!(
                "camera pos=[{:.2},{:.2},{:.2}] look=[{:.2},{:.2},{:.2}] fov={:.0} focus={:.2} aperture={:.3}",
                pos[0], pos[1], pos[2],
                st.scene.camera.target[0], st.scene.camera.target[1],
                st.scene.camera.target[2], st.scene.camera.fov_deg,
                st.scene.camera.focus_distance_eff(),
                st.scene.camera.aperture));
            Ok(())
        }
        "light" => {
            let kind = tok.get(1).copied().unwrap_or("");
            if kind == "clear" {
                st.scene.lights.clear();
                st.log.push("light clear ok".into());
                return Ok(());
            }
            let v = [num(tok, 2, line)?, num(tok, 3, line)?,
                     num(tok, 4, line)?];
            let mut light = match kind {
                "point" => Light::point(v),
                "sun" => Light::sun(v),
                "spot" => Light::spot(v, norm(scale(v, -1.0)), 40.0),
                other => return Err(format!(
                    "baris {}: jenis light '{}' tidak dikenal (point|sun|spot|clear)",
                    line, other)),
            };
            let mut i = 5;
            while i < tok.len() {
                match tok[i] {
                    "color" => {
                        light.color = [num(tok, i + 1, line)?,
                            num(tok, i + 2, line)?, num(tok, i + 3, line)?];
                        i += 4;
                    }
                    "energy" => {
                        light.energy = nonnegatif(
                            num(tok, i + 1, line)?, line,
                            "energy lampu")?;
                        i += 2;
                    }
                    "dir" => {
                        light.direction = norm([num(tok, i + 1, line)?,
                            num(tok, i + 2, line)?, num(tok, i + 3, line)?]);
                        i += 4;
                    }
                    "angle" => {
                        let a = num(tok, i + 1, line)?;
                        if !(a > 0.0 && a <= 180.0) {
                            return Err(format!(
                                "baris {}: angle spot harus 0 < angle \
                                 <= 180 derajat (dapat {})",
                                line, a));
                        }
                        light.angle_deg = a;
                        i += 2;
                    }
                    other => return Err(format!(
                        "baris {}: opsi light '{}' tidak dikenal", line, other)),
                }
            }
            st.log.push(format!("light {} energy={} (total {} lampu)",
                                kind, light.energy,
                                st.scene.lights.len() + 1));
            st.scene.lights.push(light);
            Ok(())
        }
        "background" => {
            st.scene.background = [num(tok, 1, line)?, num(tok, 2, line)?,
                                   num(tok, 3, line)?];
            st.log.push("background ok".into());
            Ok(())
        }
        "material" => {
            let o = st.scene.get_mut(name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, name))?;
            let mut i = 2;
            while i < tok.len() {
                match tok[i] {
                    "roughness" => {
                        o.roughness = num(tok, i + 1, line)?.clamp(0.0, 1.0);
                        i += 2;
                    }
                    "metallic" => {
                        o.metallic = num(tok, i + 1, line)?.clamp(0.0, 1.0);
                        i += 2;
                    }
                    "emission" => {
                        o.emission = [num(tok, i + 1, line)?,
                            num(tok, i + 2, line)?, num(tok, i + 3, line)?];
                        i += 4;
                    }
                    "color" => {
                        o.color = [num(tok, i + 1, line)?,
                            num(tok, i + 2, line)?, num(tok, i + 3, line)?];
                        i += 4;
                    }
                    "sss" => {
                        // Kekuatan subsurface scattering 0..1.
                        o.sss_strength = num(tok, i + 1, line)?
                            .clamp(0.0, 1.0);
                        i += 2;
                    }
                    "ssscolor" => {
                        o.sss_color = [num(tok, i + 1, line)?,
                            num(tok, i + 2, line)?, num(tok, i + 3, line)?];
                        i += 4;
                    }
                    "sssradius" => {
                        o.sss_radius = [
                            nonnegatif(num(tok, i + 1, line)?, line,
                                       "sssradius")?,
                            nonnegatif(num(tok, i + 2, line)?, line,
                                       "sssradius")?,
                            nonnegatif(num(tok, i + 3, line)?, line,
                                       "sssradius")?];
                        i += 4;
                    }
                    "sssscale" => {
                        o.sss_scale = nonnegatif(
                            num(tok, i + 1, line)?, line, "sssscale")?;
                        i += 2;
                    }
                    "unlit" => {
                        o.unlit = tok.get(i + 1)
                            .map(|v| *v != "off").unwrap_or(true);
                        i += 2;
                    }
                    "billboard" => {
                        o.billboard = tok.get(i + 1)
                            .map(|v| *v != "off").unwrap_or(true);
                        i += 2;
                    }
                    "alphacutoff" => {
                        o.alpha_cutoff = num(tok, i + 1, line)?
                            .clamp(0.0, 1.0);
                        i += 2;
                    }
                    other => return Err(format!(
                        "baris {}: opsi material '{}' tidak dikenal (roughness|metallic|emission|color|sss|ssscolor|sssradius|sssscale|unlit|billboard|alphacutoff)",
                        line, other)),
                }
            }
            st.log.push(format!(
                "material {} roughness={:.2} metallic={:.2} emission=[{:.2},{:.2},{:.2}] sss={:.2}",
                name, o.roughness, o.metallic,
                o.emission[0], o.emission[1], o.emission[2],
                o.sss_strength));
            Ok(())
        }
        "texture" => {
            let mode = tok.get(2).copied().unwrap_or("none");
            if mode == "image" {
                let path = tok.get(3).copied().ok_or_else(|| format!(
                    "baris {}: texture image butuh path .ppm", line))?;
                let scale_tex = tok.get(4)
                    .map(|_| num(tok, 4, line)).transpose()?.unwrap_or(1.0);
                let mut tex = load_texture_file(path, line)?;
                match &mut tex {
                    Texture::Image { scale, .. }
                    | Texture::ImageAlpha { scale, .. } => {
                        *scale = scale_tex;
                    }
                    _ => {}
                }
                let o = st.scene.get_mut(name).ok_or_else(|| format!(
                    "baris {}: objek '{}' tidak ada", line, name))?;
                o.texture = tex;
                st.log.push(format!(
                    "texture {} image {} skala={}", name, path, scale_tex));
                return Ok(());
            }
            let scale_tex = tok.get(3)
                .map(|_| num(tok, 3, line)).transpose()?.unwrap_or(4.0);
            let color2 = if tok.len() >= 7 {
                [num(tok, 4, line)?, num(tok, 5, line)?, num(tok, 6, line)?]
            } else { [0.1, 0.1, 0.1] };
            let o = st.scene.get_mut(name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, name))?;
            o.texture = match mode {
                "checker" => Texture::Checker { scale: scale_tex, color2 },
                "noise" => Texture::Noise { scale: scale_tex, color2 },
                "none" => Texture::None,
                other => return Err(format!(
                    "baris {}: texture '{}' tidak dikenal (checker|noise|image|none)",
                    line, other)),
            };
            st.log.push(format!("texture {} {} skala={}", name, mode, scale_tex));
            Ok(())
        }
        "paint" => {
            let mode = tok.get(2).copied().unwrap_or("");
            let region = tok.get(3).copied().unwrap_or("");
            let color = [num(tok, 4, line)?, num(tok, 5, line)?,
                         num(tok, 6, line)?];
            let o = st.scene.get_mut(name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, name))?;
            let base = o.color;
            let count = ops::paint(&mut o.mesh, mode, region, color, base)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            st.log.push(format!("paint {} {} {}: {} {} dicat",
                                name, mode, region, count, mode));
            Ok(())
        }
        "uvtransform" => {
            let (mut scale_uv, mut offset, mut rotate) =
                ([1.0, 1.0], [0.0, 0.0], 0.0);
            let mut i = 2;
            while i < tok.len() {
                match tok[i] {
                    "scale" => {
                        scale_uv = [num(tok, i + 1, line)?,
                                    num(tok, i + 2, line)?];
                        i += 3;
                    }
                    "offset" => {
                        offset = [num(tok, i + 1, line)?,
                                  num(tok, i + 2, line)?];
                        i += 3;
                    }
                    "rotate" => {
                        rotate = num(tok, i + 1, line)?;
                        i += 2;
                    }
                    other => return Err(format!(
                        "baris {}: opsi uvtransform '{}' tidak dikenal",
                        line, other)),
                }
            }
            let o = st.scene.get_mut(name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, name))?;
            o.mesh.uv_transform_corners(scale_uv, offset, rotate)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            st.log.push(format!("uvtransform {} ok: {}", name,
                                ops::uv_check(&o.mesh)));
            Ok(())
        }

        "paintbrush" => {
            // paintbrush <obj> <u> <v> <radius> <r> <g> <b> [strength]
            let uv = [num(tok, 2, line)?, num(tok, 3, line)?];
            let radius = num(tok, 4, line)?;
            let color = [num(tok, 5, line)?, num(tok, 6, line)?,
                         num(tok, 7, line)?];
            let strength = tok.get(8).map(|_| num(tok, 8, line))
                .transpose()?.unwrap_or(1.0);
            let o = st.scene.get_mut(name).ok_or_else(|| format!(
                "baris {}: objek '{}' tidak ada", line, name))?;
            let base = o.color;
            let count = crate::perbaikan3::paint_brush_uv_corners(
                &mut o.mesh, uv, radius, color, base, strength)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            st.log.push(format!("paintbrush {} uv=({:.2},{:.2}) r={}: {} vertex",
                                name, uv[0], uv[1], radius, count));
            Ok(())
        }
        "sprite" => {
            // sprite <nama> <path.png> [lebar tinggi] [at x y z]
            //        [unlit] [billboard]
            // Bidang tegak XZ menghadap -Y, alas di z=0 (sebelum
            // at), UV 0..1, tekstur alpha PNG = karakter 2D.
            let path = tok.get(2).copied().ok_or_else(|| format!(
                "baris {}: sprite butuh path gambar", line))?;
            let tex = load_texture_file(path, line)?;
            let (iw, ih) = match &tex {
                Texture::Image { width, height, .. }
                | Texture::ImageAlpha { width, height, .. } =>
                    (*width as f64, *height as f64),
                _ => (1.0, 1.0),
            };
            let mut i = 3;
            let (mut w, mut h) = (1.0, ih / iw.max(1.0));
            if tok.get(i).and_then(|t| t.parse::<f64>().ok())
                .is_some() {
                w = dimensi(num(tok, i, line)? * unit, line,
                            "lebar sprite")?;
                h = dimensi(num(tok, i + 1, line)? * unit, line,
                            "tinggi sprite")?;
                i += 2;
            }
            if st.scene.get(name).is_some() {
                return Err(format!(
                    "baris {}: nama '{}' sudah dipakai", line, name));
            }
            let mut mesh = Mesh::new(name);
            for p in [[-w / 2.0, 0.0, 0.0], [w / 2.0, 0.0, 0.0],
                      [w / 2.0, 0.0, h], [-w / 2.0, 0.0, h]] {
                mesh.push_vert(p);
            }
            mesh.push_quad(0, 1, 2, 3, 0);
            mesh.uvs = vec![[0.0, 0.0], [1.0, 0.0],
                            [1.0, 1.0], [0.0, 1.0]];
            if let Some(off) = at_offset(tok, line)? {
                mesh.translate(st.snap_vec(off));
            }
            let mut obj = Object::new(name, mesh);
            obj.texture = tex;
            obj.unlit = tok[i..].contains(&"unlit");
            obj.billboard = tok[i..].contains(&"billboard");
            st.log.push(format!(
                "sprite {} {} {:.2}x{:.2} unlit={} billboard={}",
                name, path, w, h, obj.unlit, obj.billboard));
            st.scene.objects.push(obj);
            Ok(())
        }
        "unlit" | "billboard" => {
            let on = tok.get(2).map(|v| *v != "off").unwrap_or(true);
            let o = st.scene.get_mut(name).ok_or_else(|| format!(
                "baris {}: objek '{}' tidak ada", line, name))?;
            if cmd == "unlit" { o.unlit = on; }
            else { o.billboard = on; }
            st.log.push(format!("{} {} {}", cmd, name,
                                if on { "on" } else { "off" }));
            Ok(())
        }
        "fog" => {
            // fog <r> <g> <b> [start v] [end v] | fog off
            if name == "off" {
                st.scene.fog_end = 0.0;
                st.log.push("fog mati".into());
                return Ok(());
            }
            st.scene.fog_color = [num(tok, 1, line)?,
                num(tok, 2, line)?, num(tok, 3, line)?];
            let mut i = 4;
            while i < tok.len() {
                match tok[i] {
                    "start" => {
                        st.scene.fog_start = nonnegatif(
                            num(tok, i + 1, line)?, line,
                            "fog start")?;
                        i += 2;
                    }
                    "end" => {
                        st.scene.fog_end = positif(
                            num(tok, i + 1, line)?, line, "fog end")?;
                        i += 2;
                    }
                    other => return Err(format!(
                        "baris {}: opsi fog '{}' tidak dikenal \
                         (start|end)", line, other)),
                }
            }
            if st.scene.fog_end <= 0.0 {
                st.scene.fog_end = st.scene.fog_start + 10.0;
            }
            if st.scene.fog_end <= st.scene.fog_start {
                return Err(format!(
                    "baris {}: fog end ({}) harus > start ({})",
                    line, st.scene.fog_end, st.scene.fog_start));
            }
            st.log.push(format!(
                "fog warna={:?} start={} end={}",
                st.scene.fog_color, st.scene.fog_start,
                st.scene.fog_end));
            Ok(())
        }
        "subtitle" => {
            // subtitle <path.srt> [font <path.ttf>] [size px]
            let path = name;
            let src = std::fs::read_to_string(path).map_err(|e|
                format!("baris {}: gagal baca srt {}: {}",
                        line, path, e))?;
            let subs = crate::karakter2d::parse_srt(&src)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            let mut font_path: Option<String> = None;
            let mut i = 2;
            while i < tok.len() {
                match tok[i] {
                    "font" => {
                        font_path = tok.get(i + 1)
                            .map(|s| s.to_string());
                        i += 2;
                    }
                    "size" => {
                        st.scene.subtitle_size = positif(
                            num(tok, i + 1, line)?, line,
                            "subtitle size")?;
                        i += 2;
                    }
                    other => return Err(format!(
                        "baris {}: opsi subtitle '{}' tidak dikenal \
                         (font|size)", line, other)),
                }
            }
            let candidates: Vec<String> = match font_path {
                Some(p) => vec![p],
                None => [
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
                    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
                ].iter().map(|s| s.to_string()).collect(),
            };
            let mut font_bytes = None;
            for c in &candidates {
                if let Ok(b) = std::fs::read(c) {
                    // Validasi font bisa dirasterisasi.
                    crate::perbaikan2_media::rasterize_text_ttf(
                        &b, "Ag", 16.0).map_err(|e| format!(
                        "baris {}: font {}: {}", line, c, e))?;
                    font_bytes = Some(b);
                    break;
                }
            }
            let font_bytes = font_bytes.ok_or_else(|| format!(
                "baris {}: font TTF subtitle tidak ditemukan; \
                 beri opsi font <path.ttf>", line))?;
            st.scene.subtitles = subs;
            st.scene.subtitle_font = Some(font_bytes);
            st.log.push(format!(
                "subtitle {} ({} entri) font ok size={}",
                path, st.scene.subtitles.len(),
                st.scene.subtitle_size));
            Ok(())
        }
        "texturekey" => {
            // texturekey <objek> <frame> <path gambar>
            if st.scene.get(name).is_none() {
                return Err(format!(
                    "baris {}: objek '{}' tidak ada", line, name));
            }
            let frame = num(tok, 2, line)?;
            let path = tok.get(3).copied().ok_or_else(|| format!(
                "baris {}: texturekey butuh path gambar", line))?;
            let tex = load_texture_file(path, line)?;
            st.scene.anim.set_texture_key(name, frame, tex);
            st.log.push(format!(
                "texturekey {} frame {} {}", name, frame, path));
            Ok(())
        }
        "volume" => {
            // volume <densitas> [color r g b] [min x y z] [max x y z]
            // volume off
            if name == "off" {
                st.scene.volume_density = 0.0;
                st.volume_noise.1 = 0.0;
                st.log.push("volume mati".into());
                return Ok(());
            }
            let density: f64 = name.parse().map_err(|_| format!(
                "baris {}: volume butuh densitas angka atau off", line))?;
            st.scene.volume_density = density.max(0.0);
            if let Some(c) = vec_arg(tok, "color", line)? {
                st.scene.volume_color = c;
            }
            if let Some(v) = vec_arg(tok, "min", line)? {
                st.scene.volume_min = v;
            }
            if let Some(v) = vec_arg(tok, "max", line)? {
                st.scene.volume_max = v;
            }
            if let Some(p) = tok.iter().position(|t| *t == "noise") {
                st.volume_noise = (num(tok, p + 1, line)?,
                                   num(tok, p + 2, line)?);
            }
            st.log.push(format!(
                "volume densitas={} kotak {:?}..{:?} noise skala={} amp={}",
                density, st.scene.volume_min, st.scene.volume_max,
                st.volume_noise.0, st.volume_noise.1));
            Ok(())
        }
        "anim" => {
            let mut i = 1;
            while i < tok.len() {
                match tok[i] {
                    "range" => {
                        let (f0, f1) = (num(tok, i + 1, line)?,
                                        num(tok, i + 2, line)?);
                        if f1 < f0 || f1 - f0 > 100_000.0 {
                            return Err(format!(
                                "baris {}: anim range {}..{} tidak \
                                 valid (f1 >= f0, rentang <= 100000 \
                                 frame)",
                                line, f0, f1));
                        }
                        st.scene.anim.frame_start = f0;
                        st.scene.anim.frame_end = f1;
                        i += 3;
                    }
                    "fps" => {
                        st.scene.anim.fps =
                            cek_fps(num(tok, i + 1, line)?, line)?;
                        i += 2;
                    }
                    "loop" => {
                        st.scene.anim.loop_mode = LoopMode::Loop; i += 1;
                    }
                    "pingpong" => {
                        st.scene.anim.loop_mode = LoopMode::PingPong; i += 1;
                    }
                    "once" => {
                        st.scene.anim.loop_mode = LoopMode::Once; i += 1;
                    }
                    other => return Err(format!(
                        "baris {}: opsi anim '{}' tidak dikenal (range|fps|loop|pingpong|once)",
                        line, other)),
                }
            }
            let a = &st.scene.anim;
            st.log.push(format!(
                "anim range {}..{} fps={} mode={:?}",
                a.frame_start, a.frame_end, a.fps, a.loop_mode));
            Ok(())
        }
        "keyframe" | "key" => {
            let ease = ease_arg(tok, line)?;
            if name == "camera" {
                let frame = num(tok, 2, line)?;
                let mut set = Vec::new();
                if let Some(v) = vec_arg(tok, "loc", line)? {
                    st.scene.anim.set_key("camera", "loc", frame,
                                          v.to_vec(), ease);
                    set.push("loc");
                }
                if let Some(v) = vec_arg(tok, "look", line)? {
                    st.scene.anim.set_key("camera", "look", frame,
                                          v.to_vec(), ease);
                    set.push("look");
                }
                if let Some(p) = tok.iter().position(|t| *t == "fov") {
                    let fov = num(tok, p + 1, line)?;
                    st.scene.anim.set_key("camera", "fov", frame,
                                          vec![fov], ease);
                    set.push("fov");
                }
                if set.is_empty() {
                    return Err(format!(
                        "baris {}: keyframe camera butuh loc|look|fov", line));
                }
                st.log.push(format!(
                    "keyframe camera frame {} [{}] ease={}",
                    frame, set.join(","), ease.name()));
                return Ok(());
            }
            if name == "bone" {
                let bname = tok.get(2).copied().unwrap_or("");
                if !st.scene.anim.bones.iter().any(|b| b.name == bname) {
                    return Err(format!(
                        "baris {}: tulang '{}' tidak ada", line, bname));
                }
                let frame = num(tok, 3, line)?;
                let mut set = Vec::new();
                if let Some(rot) = vec_arg(tok, "rot", line)? {
                    st.scene.anim.set_key(&format!("bone:{}", bname),
                        "rot", frame, rot.to_vec(), ease);
                    set.push("rot");
                }
                if let Some(loc) = vec_arg(tok, "loc", line)? {
                    st.scene.anim.set_key(&format!("bone:{}", bname),
                        "boneloc", frame, loc.to_vec(), ease);
                    set.push("loc");
                }
                if set.is_empty() {
                    return Err(format!(
                        "baris {}: keyframe bone butuh rot dan/atau loc x y z",
                        line));
                }
                st.log.push(format!(
                    "keyframe bone {} frame {} [{}] ease={}",
                    bname, frame, set.join(","), ease.name()));
                return Ok(());
            }
            if st.scene.get(name).is_none() {
                return Err(format!(
                    "baris {}: objek '{}' tidak ada", line, name));
            }
            let frame = num(tok, 2, line)?;
            let mut set = Vec::new();
            for ch in ["loc", "rot", "scale"] {
                if let Some(v) = vec_arg(tok, ch, line)? {
                    if ch == "scale" {
                        for (i, sumbu) in ["x", "y", "z"].iter().enumerate() {
                            positif(v[i], line, &format!(
                                "skala keyframe {}", sumbu))?;
                        }
                    }
                    st.scene.anim.set_key(name, ch, frame, v.to_vec(), ease);
                    set.push(ch.to_string());
                }
            }
            if let Some(p) = tok.iter().position(|t| *t == "shapekey") {
                let kname = tok.get(p + 1).copied().unwrap_or("");
                let val = num(tok, p + 2, line)?;
                st.scene.anim.set_key(name,
                    &format!("shapekey:{}", kname), frame, vec![val], ease);
                set.push(format!("shapekey:{}", kname));
            }
            // Animasi material perbaikan3 (renderanim + USD).
            for (key, ch) in [("color", "matcolor"),
                              ("emission", "matemission")] {
                if let Some(v) = vec_arg(tok, key, line)? {
                    st.scene.anim.set_key(name, ch, frame,
                                          v.to_vec(), ease);
                    set.push(key.to_string());
                }
            }
            for (key, ch) in [("roughness", "matroughness"),
                              ("metallic", "matmetallic")] {
                if let Some(v) = opt_num(tok, key, line)? {
                    st.scene.anim.set_key(name, ch, frame,
                                          vec![v], ease);
                    set.push(key.to_string());
                }
            }
            // Keyframe ganti tekstur (ekspresi karakter 2D):
            // keyframe <obj> <frame> texture <path gambar>
            if let Some(p) = tok.iter().position(|t| *t == "texture") {
                let path = tok.get(p + 1).copied().ok_or_else(||
                    format!("baris {}: keyframe texture butuh path",
                            line))?;
                let tex = load_texture_file(path, line)?;
                st.scene.anim.set_texture_key(name, frame, tex);
                set.push("texture".to_string());
            }
            if set.is_empty() {
                return Err(format!(
                    "baris {}: keyframe butuh loc|rot|scale|shapekey|color|emission|roughness|metallic|texture", line));
            }
            st.log.push(format!(
                "keyframe {} frame {} [{}] ease={}",
                name, frame, set.join(","), ease.name()));
            Ok(())
        }
        "cameraorbit" => {
            let f0 = num(tok, 1, line)?;
            let f1 = num(tok, 2, line)?;
            let ease = ease_arg(tok, line)?;
            let cam = st.scene.camera.clone();
            let look = vec_arg(tok, "look", line)?.unwrap_or(cam.target);
            let center = vec_arg(tok, "center", line)?.unwrap_or(look);
            let dx = cam.position[0] - center[0];
            let dy = cam.position[1] - center[1];
            let cur_r = (dx * dx + dy * dy).sqrt();
            let cur_ang = dy.atan2(dx).to_degrees();
            let opt = |key: &str| -> Result<Option<f64>, String> {
                match tok.iter().position(|t| *t == key) {
                    Some(p) => Ok(Some(num(tok, p + 1, line)?)),
                    None => Ok(None),
                }
            };
            let radius = opt("radius")?.unwrap_or(cur_r);
            let radius2 = opt("radius2")?.unwrap_or(radius);
            let height = opt("height")?
                .unwrap_or(cam.position[2] - center[2]);
            let height2 = opt("height2")?.unwrap_or(height);
            let from = opt("from")?.unwrap_or(cur_ang);
            let to = opt("to")?.unwrap_or(from + 360.0);
            anim::camera_orbit(&mut st.scene.anim, f0, f1, center,
                radius, radius2, height, height2, from, to, look, ease);
            st.log.push(format!(
                "cameraorbit frame {}..{} sudut {:.0}->{:.0} radius {:.2}->{:.2} tinggi {:.2}->{:.2} ease={}",
                f0, f1, from, to, radius, radius2, height, height2,
                ease.name()));
            Ok(())
        }
        "cameradolly" => {
            let f0 = num(tok, 1, line)?;
            let f1 = num(tok, 2, line)?;
            let ease = ease_arg(tok, line)?;
            let cam = st.scene.camera.clone();
            // Titik awal: keyframe loc terakhir sebelum f0, atau kamera.
            let from = st.scene.anim.sample3("camera", "loc", f0)
                .unwrap_or(cam.position);
            let look = st.scene.anim.sample3("camera", "look", f0)
                .unwrap_or(cam.target);
            let to = if tok.get(3).copied() == Some("to") {
                [num(tok, 4, line)?, num(tok, 5, line)?, num(tok, 6, line)?]
            } else {
                let jarak = num(tok, 3, line)?;
                let dir = norm(sub(look, from));
                add(from, scale(dir, jarak))
            };
            anim::camera_dolly(&mut st.scene.anim, f0, f1, from, to,
                               look, ease);
            st.log.push(format!(
                "cameradolly frame {}..{} [{:.2},{:.2},{:.2}]->[{:.2},{:.2},{:.2}] ease={}",
                f0, f1, from[0], from[1], from[2], to[0], to[1], to[2],
                ease.name()));
            Ok(())
        }
        "camerapan" => {
            let f0 = num(tok, 1, line)?;
            let f1 = num(tok, 2, line)?;
            let delta = [num(tok, 3, line)?, num(tok, 4, line)?,
                         num(tok, 5, line)?];
            let ease = ease_arg(tok, line)?;
            let cam = st.scene.camera.clone();
            let pos = st.scene.anim.sample3("camera", "loc", f0)
                .unwrap_or(cam.position);
            let look = st.scene.anim.sample3("camera", "look", f0)
                .unwrap_or(cam.target);
            anim::camera_pan(&mut st.scene.anim, f0, f1, pos, look,
                             delta, ease);
            st.log.push(format!(
                "camerapan frame {}..{} delta=[{:.2},{:.2},{:.2}] ease={}",
                f0, f1, delta[0], delta[1], delta[2], ease.name()));
            Ok(())
        }
        "camerazoom" => {
            let f0 = num(tok, 1, line)?;
            let f1 = num(tok, 2, line)?;
            let ease = ease_arg(tok, line)?;
            let (fov0, fov1) = if tok.get(3).copied() == Some("to") {
                let cur = st.scene.anim.sample("camera", "fov", f0)
                    .and_then(|v| v.first().copied())
                    .unwrap_or(st.scene.camera.fov_deg);
                (cur, num(tok, 4, line)?)
            } else {
                (num(tok, 3, line)?, num(tok, 4, line)?)
            };
            anim::camera_zoom(&mut st.scene.anim, f0, f1, fov0, fov1, ease);
            st.log.push(format!(
                "camerazoom frame {}..{} fov {:.0}->{:.0} ease={}",
                f0, f1, fov0, fov1, ease.name()));
            Ok(())
        }
        "fcurve" => {
            // Bentuk mutasi: fcurve <target> delete|ease ...
            let action = tok.get(2).copied().unwrap_or("");
            match action {
                "delete" => {
                    let frame = num(tok, 3, line)?;
                    let channel = tok.get(4).copied();
                    let mut removed = 0;
                    for t in &mut st.scene.anim.tracks {
                        if t.target == name
                            && channel.map(|c| c == t.channel).unwrap_or(true)
                            && t.remove_key(frame) {
                            removed += 1;
                        }
                    }
                    st.log.push(format!(
                        "fcurve {} delete frame {}: {} keyframe dihapus",
                        name, frame, removed));
                    Ok(())
                }
                "ease" => {
                    let frame = num(tok, 3, line)?;
                    let ename = tok.get(4).copied().unwrap_or("");
                    let ease = Ease::parse(ename).ok_or_else(|| format!(
                        "baris {}: easing '{}' tidak dikenal", line, ename))?;
                    let channel = tok.get(5).copied();
                    let mut changed = 0;
                    for t in &mut st.scene.anim.tracks {
                        if t.target != name { continue; }
                        if let Some(c) = channel {
                            if c != t.channel { continue; }
                        }
                        for k in &mut t.keys {
                            if (k.frame - frame).abs() < 1e-9 {
                                k.ease = ease;
                                changed += 1;
                            }
                        }
                    }
                    st.log.push(format!(
                        "fcurve {} ease frame {} -> {} ({} keyframe)",
                        name, frame, ease.name(), changed));
                    Ok(())
                }
                "copy" => {
                    // fcurve <src> copy <dst> [kanal] [offset <frame>]
                    let dst = tok.get(3).copied().ok_or_else(|| format!(
                        "baris {}: fcurve copy butuh target tujuan",
                        line))?;
                    let channel = tok.get(4).copied()
                        .filter(|t| *t != "offset");
                    let offset = opt_num(tok, "offset", line)?
                        .unwrap_or(0.0);
                    let n = crate::perbaikan3::fcurve_copy(
                        &mut st.scene.anim, name, dst, channel, offset)
                        .map_err(|e| format!("baris {}: {}", line, e))?;
                    st.log.push(format!(
                        "fcurve {} copy -> {} offset {}: {} keyframe",
                        name, dst, offset, n));
                    Ok(())
                }
                "mirror" => {
                    // fcurve <target> mirror <f0> <f1> [kanal]
                    let f0 = num(tok, 3, line)?;
                    let f1 = num(tok, 4, line)?;
                    let channel = tok.get(5).copied();
                    let n = crate::perbaikan3::fcurve_mirror(
                        &mut st.scene.anim, name, channel, f0, f1)
                        .map_err(|e| format!("baris {}: {}", line, e))?;
                    st.log.push(format!(
                        "fcurve {} mirror {}..{}: {} keyframe",
                        name, f0, f1, n));
                    Ok(())
                }
                "insert" => {
                    // fcurve <target> insert <frame> <kanal> <nilai...>
                    let frame = num(tok, 3, line)?;
                    let channel = tok.get(4).copied().ok_or_else(|| format!(
                        "baris {}: fcurve insert butuh kanal", line))?;
                    let mut values = Vec::new();
                    for t in &tok[5..] {
                        let v = t.parse::<f64>().map_err(|_| format!(
                            "baris {}: '{}' bukan angka", line, t))?;
                        if !v.is_finite() {
                            return Err(format!(
                                "baris {}: '{}' bukan angka berhingga \
                                 (nan/inf tidak diterima)",
                                line, t));
                        }
                        values.push(v);
                    }
                    if values.is_empty() {
                        return Err(format!(
                            "baris {}: fcurve insert butuh nilai", line));
                    }
                    st.scene.anim.set_key(name, channel, frame, values,
                                          Ease::Linear);
                    st.log.push(format!(
                        "fcurve {} insert frame {} kanal {}",
                        name, frame, channel));
                    Ok(())
                }
                other => Err(format!(
                    "baris {}: aksi fcurve '{}' tidak dikenal (delete|ease|insert|copy|mirror, atau tanpa aksi untuk dump)",
                    line, other)),
            }
        }
        "parent" => {
            let induk = tok.get(2).copied().unwrap_or("");
            if st.scene.get(name).is_none() {
                return Err(format!(
                    "baris {}: objek '{}' tidak ada", line, name));
            }
            if induk == "none" || induk.is_empty() {
                st.scene.anim.set_parent(name, None);
                st.log.push(format!("parent {} -> none", name));
                return Ok(());
            }
            if st.scene.get(induk).is_none() {
                return Err(format!(
                    "baris {}: objek induk '{}' tidak ada", line, induk));
            }
            // Cegah siklus.
            let mut cur = Some(induk);
            while let Some(c) = cur {
                if c == name {
                    return Err(format!(
                        "baris {}: parent {} -> {} membuat siklus",
                        line, name, induk));
                }
                cur = st.scene.anim.parent_of(c);
            }
            st.scene.anim.set_parent(name, Some(induk));
            st.log.push(format!("parent {} -> {}", name, induk));
            Ok(())
        }
        "bone" => {
            let head = [num(tok, 2, line)?, num(tok, 3, line)?,
                        num(tok, 4, line)?];
            let tail = [num(tok, 5, line)?, num(tok, 6, line)?,
                        num(tok, 7, line)?];
            let parent = match tok.iter().position(|t| *t == "parent") {
                Some(p) => {
                    let pn = tok.get(p + 1).copied().unwrap_or("");
                    if !st.scene.anim.bones.iter().any(|b| b.name == pn) {
                        return Err(format!(
                            "baris {}: tulang induk '{}' tidak ada",
                            line, pn));
                    }
                    Some(pn.to_string())
                }
                None => None,
            };
            if st.scene.anim.bones.iter().any(|b| b.name == name) {
                return Err(format!(
                    "baris {}: tulang '{}' sudah ada", line, name));
            }
            st.scene.anim.bones.push(Bone {
                name: name.to_string(), head, tail, parent });
            st.log.push(format!(
                "bone {} head=[{:.2},{:.2},{:.2}] tail=[{:.2},{:.2},{:.2}]",
                name, head[0], head[1], head[2],
                tail[0], tail[1], tail[2]));
            Ok(())
        }
        "weight" => {
            let bname = tok.get(2).copied().unwrap_or("");
            let region = tok.get(3).copied().unwrap_or("");
            let w = num(tok, 4, line)?;
            let smooth_w = match tok.iter().position(|t| *t == "smooth") {
                Some(p) => num(tok, p + 1, line)?,
                None => 0.0,
            };
            if !st.scene.anim.bones.iter().any(|b| b.name == bname) {
                return Err(format!(
                    "baris {}: tulang '{}' tidak ada", line, bname));
            }
            let obj = st.scene.get(name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, name))?;
            let (lo, hi) = obj.mesh.bbox();
            let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0,
                       (lo[2] + hi[2]) / 2.0];
            // (sumbu, arah): top = z di atas tengah, dst.
            let axis_dir: Option<(usize, f64)> = match region {
                "all" => None,
                "top" => Some((2, 1.0)),
                "bottom" => Some((2, -1.0)),
                "right" => Some((0, 1.0)),
                "left" => Some((0, -1.0)),
                "back" => Some((1, 1.0)),
                "front" => Some((1, -1.0)),
                other => return Err(format!(
                    "baris {}: region weight '{}' tidak dikenal (all|top|bottom|left|right|front|back)",
                    line, other)),
            };
            let weights: Vec<f64> = obj.mesh.vertices.iter().map(|v| {
                match axis_dir {
                    None => w,
                    Some((ax, dir)) => {
                        let d = (v[ax] - mid[ax]) * dir;
                        if smooth_w > 0.0 {
                            w * ((d + smooth_w) / (2.0 * smooth_w))
                                .clamp(0.0, 1.0)
                        } else if d >= 0.0 { w } else { 0.0 }
                    }
                }
            }).collect();
            let nonzero = weights.iter().filter(|x| **x > 0.0).count();
            st.scene.anim.weights.retain(
                |(o, b, _)| !(o == name && b == bname));
            st.scene.anim.weights.push(
                (name.to_string(), bname.to_string(), weights));
            st.log.push(format!(
                "weight {} {} {} bobot={} ({} vertex berbobot)",
                name, bname, region, w, nonzero));
            Ok(())
        }
        "shapekey" => {
            let kname = tok.get(2).copied().ok_or_else(||
                format!("baris {}: shapekey butuh nama key", line))?;
            let obj = st.scene.get(name).ok_or_else(||
                format!("baris {}: objek '{}' tidak ada", line, name))?;
            let verts = obj.mesh.vertices.clone();
            let anim = &mut st.scene.anim;
            let idx = match anim.shape_keys.iter()
                .position(|s| s.object == name) {
                Some(i) => i,
                None => {
                    anim.shape_keys.push(ShapeKeySet {
                        object: name.to_string(),
                        basis: verts.clone(), keys: vec![], values: vec![],
                    });
                    anim.shape_keys.len() - 1
                }
            };
            let set = &mut anim.shape_keys[idx];
            if set.basis.len() != verts.len() {
                return Err(format!(
                    "baris {}: topologi '{}' berubah sejak basis shape key ({} vs {} vertex)",
                    line, name, set.basis.len(), verts.len()));
            }
            if let Some(e) = set.keys.iter_mut().find(|(n, _)| n == kname) {
                e.1 = verts;
            } else {
                set.keys.push((kname.to_string(), verts));
            }
            st.log.push(format!(
                "shapekey {} '{}' disimpan ({} key total)",
                name, kname, set.keys.len()));
            Ok(())
        }
        "ik" => {
            // ik <tulang-root> <tulang-mid> <x> <y> <z>
            //    [frame n] [pole x y z] [ease ..]
            let root = name;
            let mid = tok.get(2).copied().unwrap_or("");
            let target = [num(tok, 3, line)?, num(tok, 4, line)?,
                          num(tok, 5, line)?];
            let ease = ease_arg(tok, line)?;
            let frame = match tok.iter().position(|t| *t == "frame") {
                Some(p) => num(tok, p + 1, line)?,
                None => st.scene.anim.frame_start,
            };
            let pole = vec_arg(tok, "pole", line)?;
            let rots = anim::solve_two_bone_ik(
                &st.scene.anim, root, mid, target, pole)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            for (bname, rot) in &rots {
                st.scene.anim.set_key(&format!("bone:{}", bname),
                    "rot", frame, rot.to_vec(), ease);
            }
            st.log.push(format!(
                "ik {}+{} -> target [{:.2},{:.2},{:.2}] keyframe rot frame {}",
                root, mid, target[0], target[1], target[2], frame));
            Ok(())
        }
        "shapekeyvalue" => {
            let kname = tok.get(2).copied().unwrap_or("");
            let val = num(tok, 3, line)?;
            let set = st.scene.anim.shape_keys.iter_mut()
                .find(|s| s.object == name).ok_or_else(|| format!(
                    "baris {}: objek '{}' belum punya shape key",
                    line, name))?;
            if !set.keys.iter().any(|(n, _)| n == kname) {
                return Err(format!(
                    "baris {}: shape key '{}' tidak ada di '{}'",
                    line, kname, name));
            }
            set.set_value(kname, val);
            st.log.push(format!(
                "shapekeyvalue {} {} = {}", name, kname, val));
            Ok(())
        }
        "sculpt" => {
            let brush = tok.get(2).copied().unwrap_or("");
            let center = vec_arg(tok, "at", line)?.ok_or_else(|| format!(
                "baris {}: sculpt butuh at x y z (titik sikat)", line))?;
            let radius = opt_num(tok, "radius", line)?.unwrap_or(0.8);
            let strength = opt_num(tok, "strength", line)?.unwrap_or(0.2);
            let repeat = opt_num(tok, "repeat", line)?.unwrap_or(1.0)
                as usize;
            let dir = vec_arg(tok, "dir", line)?;
            let o = st.scene.get_mut(name).ok_or_else(|| format!(
                "baris {}: objek '{}' tidak ada", line, name))?;
            let vol0 = o.mesh.volume();
            let mut touched = 0;
            if tok.contains(&"dyntopo") {
                let detail = opt_num(tok, "dyntopo", line)?
                    .unwrap_or(0.0);
                let params = sim::DyntopoParams {
                    detail,
                    max_vertices: opt_num(tok, "dyntopo-max", line)?
                        .unwrap_or(0.0) as usize,
                };
                for _ in 0..repeat.max(1) {
                    let rep = sim::sculpt_dyntopo(
                        &mut o.mesh, brush, center, radius, strength,
                        dir, &params)
                        .map_err(|e| format!("baris {}: {}", line, e))?;
                    touched = rep.touched;
                    st.log.push(format!(
                        "dyntopo {}: {} belahan, {} vertex, cap={}",
                        name, rep.splits, o.mesh.vertices.len(),
                        rep.hit_cap));
                }
            } else {
                for _ in 0..repeat.max(1) {
                    touched = sim::sculpt(&mut o.mesh, brush, center,
                                          radius, strength, dir)
                        .map_err(|e| format!("baris {}: {}", line, e))?;
                }
            }
            let aud = audit(&o.mesh);
            st.log.push(format!(
                "sculpt {} {} at=[{:.2},{:.2},{:.2}] radius={} strength={} repeat={} ({} vertex tersentuh, volume {:.4}->{:.4}): {}",
                name, brush, center[0], center[1], center[2], radius,
                strength, repeat.max(1), touched, vol0, aud.volume,
                aud.summary()));
            Ok(())
        }
        "remesh" => {
            let size = if tok.get(2).copied() == Some("voxel") {
                num(tok, 3, line)?
            } else {
                num(tok, 2, line)?
            };
            let o = st.scene.get_mut(name).ok_or_else(|| format!(
                "baris {}: objek '{}' tidak ada", line, name))?;
            let vol0 = o.mesh.volume();
            let mut mesh = sim::remesh_voxel(&o.mesh, size)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            // Pertahankan nama grup objek.
            mesh.groups = vec![name.to_string()];
            o.mesh = mesh;
            let aud = audit(&o.mesh);
            st.log.push(format!(
                "remesh {} voxel={} volume {:.4}->{:.4}: {}",
                name, size, vol0, aud.volume, aud.summary()));
            Ok(())
        }
        "rigidbody" | "rigid" => {
            // Nama objek sampai kata kunci opsi pertama.
            let keys = ["frames", "gravity", "floor", "bounce",
                        "friction", "vel"];
            let mut names: Vec<&str> = Vec::new();
            for t in &tok[1..] {
                if keys.contains(t) { break; }
                names.push(t);
            }
            if names.is_empty() {
                return Err(format!(
                    "baris {}: rigidbody butuh minimal satu objek", line));
            }
            let (f0, count) = frames_arg(st, tok, line)?;
            let mut bodies: Vec<(V3, f64, V3)> = Vec::new();
            let mut rests: Vec<V3> = Vec::new();
            for n in &names {
                let o = st.scene.get(n).ok_or_else(|| format!(
                    "baris {}: objek '{}' tidak ada", line, n))?;
                let (lo, hi) = o.mesh.bbox();
                let center = scale(add(lo, hi), 0.5);
                let radius = (0..3).map(|i| (hi[i] - lo[i]) / 2.0)
                    .fold(f64::INFINITY, f64::min);
                // vel <obj> vx vy vz
                let mut vel = [0.0; 3];
                let mut i = 0;
                while i + 4 < tok.len() {
                    if tok[i] == "vel" && tok[i + 1] == *n {
                        vel = [num(tok, i + 2, line)?,
                               num(tok, i + 3, line)?,
                               num(tok, i + 4, line)?];
                    }
                    i += 1;
                }
                bodies.push((center, radius, vel));
                rests.push(center);
            }
            let params = sim::RigidParams {
                gravity: opt_num(tok, "gravity", line)?.unwrap_or(-9.8),
                floor: opt_num(tok, "floor", line)?.unwrap_or(0.0),
                bounce: opt_num(tok, "bounce", line)?.unwrap_or(0.45),
                friction: opt_num(tok, "friction", line)?.unwrap_or(0.3),
                fps: st.scene.anim.fps,
            };
            let frames = sim::simulate_rigid(&bodies, count, &params);
            for (bi, n) in names.iter().enumerate() {
                for (fi, fr) in frames.iter().enumerate() {
                    let delta = sub(fr[bi], rests[bi]);
                    st.scene.anim.set_key(n, "loc", f0 + fi as f64,
                                          delta.to_vec(), Ease::Linear);
                }
            }
            st.scene.anim.frame_start =
                st.scene.anim.frame_start.min(f0);
            st.scene.anim.frame_end = st.scene.anim.frame_end
                .max(f0 + (count - 1) as f64);
            let last = frames.last().unwrap();
            for (bi, n) in names.iter().enumerate() {
                st.log.push(format!(
                    "rigidbody {} frame {}..{} gravity={} floor={} bounce={} posisi akhir=[{:.3},{:.3},{:.3}] (bake keyframe loc)",
                    n, f0, f0 + (count - 1) as f64, params.gravity,
                    params.floor, params.bounce,
                    last[bi][0], last[bi][1], last[bi][2]));
            }
            Ok(())
        }
        "cloth" => {
            if st.scene.get(name).is_some() {
                return Err(format!(
                    "baris {}: nama '{}' sudah dipakai", line, name));
            }
            let (w, h) = (dimensi(num(tok, 2, line)?, line,
                                  "lebar cloth")?,
                          dimensi(num(tok, 3, line)?, line,
                                  "tinggi cloth")?);
            let nx = cek_jumlah(num(tok, 4, line)?, line,
                                "cloth nx", 80)?;
            let ny = cek_jumlah(num(tok, 5, line)?, line,
                                "cloth ny", 80)?;
            if nx == 0 || ny == 0 || nx > 80 || ny > 80 {
                return Err(format!(
                    "baris {}: cloth nx/ny harus 1..80", line));
            }
            let top = vec_arg(tok, "at", line)?.unwrap_or([0.0, 0.0, 3.0]);
            let vertical = !tok.contains(&"horizontal");
            let mesh = sim::cloth_mesh(name, w, h, nx, ny, top, vertical);
            let pin_mode = match tok.iter().position(|t| *t == "pin") {
                Some(p) => tok.get(p + 1).copied().unwrap_or("top"),
                None => "top",
            };
            let pinned: Vec<usize> = match pin_mode {
                "none" => vec![],
                "corners" => vec![0, nx],
                _ => (0..=nx).collect(),
            };
            let (f0, count) = frames_arg(st, tok, line)?;
            let sphere = match tok.iter().position(|t| *t == "sphere") {
                Some(p) => Some(([num(tok, p + 1, line)?,
                                  num(tok, p + 2, line)?,
                                  num(tok, p + 3, line)?],
                                 num(tok, p + 4, line)?)),
                None => None,
            };
            let params = sim::ClothParams {
                gravity: opt_num(tok, "gravity", line)?.unwrap_or(-9.8),
                wind: vec_arg(tok, "wind", line)?.unwrap_or([0.0; 3]),
                floor: opt_num(tok, "floor", line)?,
                sphere,
                damping: opt_num(tok, "damping", line)?.unwrap_or(0.01),
                fps: st.scene.anim.fps,
                pinned,
            };
            let sc_iter = opt_num(tok, "sciter", line)?
                .unwrap_or(1.0) as usize;
            let thickness = opt_num(tok, "thickness", line)?
                .unwrap_or(0.0);
            let frames = if thickness > 0.0 {
                let sc = if tok.contains(&"no-self-collision") {
                    None
                } else {
                    Some(sim::SelfCollisionParams {
                        min_dist: opt_num(tok, "self-collision", line)?
                            .unwrap_or(0.0),
                        iterations: sc_iter.max(1) })
                };
                sim::simulate_cloth_opts(&mesh, count, &params,
                    &sim::ClothSimOptions {
                        self_collision: sc, thickness })
            } else if tok.contains(&"no-self-collision") {
                sim::simulate_cloth_ex(&mesh, count, &params, None)
            } else if let Some(d) = opt_num(tok, "self-collision", line)? {
                sim::simulate_cloth_ex(&mesh, count, &params,
                    Some(sim::SelfCollisionParams {
                        min_dist: d, iterations: sc_iter.max(1) }))
            } else if sc_iter > 1 {
                sim::simulate_cloth_ex(&mesh, count, &params,
                    Some(sim::SelfCollisionParams {
                        min_dist: 0.0, iterations: sc_iter }))
            } else {
                sim::simulate_cloth(&mesh, count, &params)
            };
            st.scene.objects.push(Object::new(name, mesh));
            sim::bake_vertex_frames(&mut st.scene, name, &frames, f0);
            let last = frames.last().unwrap();
            let min_z = last.iter().map(|v| v[2])
                .fold(f64::INFINITY, f64::min);
            st.log.push(format!(
                "cloth {} {}x{} grid {}x{} pin={} frame {}..{} z terendah akhir={:.3} (bake shape key; kain terbuka, bukan manifold tertutup)",
                name, w, h, nx, ny, pin_mode, f0,
                f0 + (count - 1) as f64, min_z));
            Ok(())
        }
        "softbody" | "soft" => {
            let mesh = st.scene.get(name).ok_or_else(|| format!(
                "baris {}: objek '{}' tidak ada", line, name))?
                .mesh.clone();
            let (f0, count) = frames_arg(st, tok, line)?;
            let params = sim::SoftParams {
                gravity: opt_num(tok, "gravity", line)?.unwrap_or(-9.8),
                floor: opt_num(tok, "floor", line)?.unwrap_or(0.0),
                bounce: opt_num(tok, "bounce", line)?.unwrap_or(0.3),
                stiffness: opt_num(tok, "stiffness", line)?.unwrap_or(0.9),
                pressure: opt_num(tok, "pressure", line)?.unwrap_or(150.0),
                fps: st.scene.anim.fps,
            };
            let sc_iter = opt_num(tok, "sciter", line)?
                .unwrap_or(1.0) as usize;
            let frames = if tok.contains(&"no-self-collision") {
                sim::simulate_soft_ex(&mesh, count, &params, None)
            } else if let Some(d) = opt_num(tok, "self-collision", line)? {
                sim::simulate_soft_ex(&mesh, count, &params,
                    Some(sim::SelfCollisionParams {
                        min_dist: d, iterations: sc_iter.max(1) }))
            } else if sc_iter > 1 {
                sim::simulate_soft_ex(&mesh, count, &params,
                    Some(sim::SelfCollisionParams {
                        min_dist: 0.0, iterations: sc_iter }))
            } else {
                sim::simulate_soft(&mesh, count, &params)
            };
            sim::bake_vertex_frames(&mut st.scene, name, &frames, f0);
            let last = frames.last().unwrap();
            let min_z = last.iter().map(|v| v[2])
                .fold(f64::INFINITY, f64::min);
            let max_z = last.iter().map(|v| v[2])
                .fold(f64::NEG_INFINITY, f64::max);
            st.log.push(format!(
                "softbody {} frame {}..{} gravity={} floor={} z akhir {:.3}..{:.3} (bake shape key)",
                name, f0, f0 + (count - 1) as f64, params.gravity,
                params.floor, min_z, max_z));
            Ok(())
        }
        "particles" | "particle" => {
            if st.scene.get(name).is_some() {
                return Err(format!(
                    "baris {}: nama '{}' sudah dipakai", line, name));
            }
            let count_p = opt_num(tok, "count", line)?.unwrap_or(100.0)
                as usize;
            if count_p == 0 || count_p > 5000 {
                return Err(format!(
                    "baris {}: particles count harus 1..5000", line));
            }
            let origin = vec_arg(tok, "at", line)?.unwrap_or([0.0, 0.0, 3.0]);
            let size = opt_num(tok, "size", line)?.unwrap_or(0.05);
            let (f0, count) = frames_arg(st, tok, line)?;
            let params = sim::ParticleParams {
                count: count_p,
                origin,
                velocity: vec_arg(tok, "vel", line)?
                    .unwrap_or([0.0, 0.0, 2.0]),
                spread: opt_num(tok, "spread", line)?.unwrap_or(0.8),
                gravity: opt_num(tok, "gravity", line)?.unwrap_or(-9.8),
                life: opt_num(tok, "life", line)?.unwrap_or(3.0),
                floor: opt_num(tok, "floor", line)?,
                bounce: opt_num(tok, "bounce", line)?.unwrap_or(0.4),
                fps: st.scene.anim.fps,
                seed: opt_num(tok, "seed", line)?.unwrap_or(12345.0) as u64,
                emit_span: opt_num(tok, "emit", line)?.unwrap_or(0.0),
            };
            let (centers, alive) = sim::simulate_particles(count, &params);
            let mesh = sim::particle_mesh(name, &centers[0], size);
            st.scene.objects.push(Object::new(name, mesh));
            let frames: Vec<Vec<V3>> = centers.iter().zip(alive.iter())
                .map(|(c, a)| sim::particle_frame(c, a, size)).collect();
            sim::bake_vertex_frames(&mut st.scene, name, &frames, f0);
            let alive_last = alive.last()
                .map(|a| a.iter().filter(|x| **x).count()).unwrap_or(0);
            st.log.push(format!(
                "particles {} count={} frame {}..{} gravity={} life={} hidup di frame akhir={} (bake shape key, render bola kecil)",
                name, count_p, f0, f0 + (count - 1) as f64,
                params.gravity, params.life, alive_last));
            Ok(())
        }
        "fluid" => {
            if st.scene.get(name).is_some() {
                return Err(format!(
                    "baris {}: nama '{}' sudah dipakai", line, name));
            }
            let count_p = opt_num(tok, "count", line)?.unwrap_or(300.0)
                as usize;
            let fast = tok.contains(&"fast");
            let max_count = if fast { 12000 } else { 3000 };
            if count_p == 0 || count_p > max_count {
                return Err(format!(
                    "baris {}: fluid count harus 1..{} ({})",
                    line, max_count,
                    if fast { "SPH spatial-hash skala besar" }
                    else { "SPH skala kecil; tambah `fast` untuk                             sampai 12000" }));
            }
            let origin = vec_arg(tok, "at", line)?.unwrap_or([0.0, 0.0, 1.5]);
            let size = vec_arg(tok, "size", line)?.unwrap_or([1.6, 1.6, 1.6]);
            let (f0, count) = frames_arg(st, tok, line)?;
            let bounds = match tok.iter().position(|t| *t == "bounds") {
                Some(p) => [num(tok, p + 1, line)?, num(tok, p + 2, line)?],
                None => [2.5, 2.5],
            };
            let params = sim::FluidParams {
                count: count_p,
                origin,
                size,
                gravity: opt_num(tok, "gravity", line)?.unwrap_or(-9.8),
                floor: opt_num(tok, "floor", line)?.unwrap_or(0.0),
                bounds,
                viscosity: opt_num(tok, "viscosity", line)?.unwrap_or(0.5),
                fps: st.scene.anim.fps,
                seed: opt_num(tok, "seed", line)?.unwrap_or(777.0) as u64,
            };
            let fluid_mode = if tok.contains(&"flip") {
                sim::FluidMode::Flip
            } else if tok.contains(&"pic") {
                sim::FluidMode::Pic
            } else {
                sim::FluidMode::Sph
            };
            let flip_params = sim::FlipParams {
                cell: opt_num(tok, "flip-cell", line)?.unwrap_or(0.0),
                flip_ratio: opt_num(tok, "flip-ratio", line)?
                    .unwrap_or(0.95),
                ..Default::default()
            };
            if tok.contains(&"surface") {
                let vol = size[0] * size[1] * size[2];
                let spacing = (vol / count_p.max(1) as f64).cbrt();
                let mut surf = sim::FluidSurfaceParams::auto(spacing);
                if let Some(v) = opt_num(tok, "smooth", line)? {
                    surf.smooth = v as usize;
                }
                if let Some(v) = opt_num(tok, "cell", line)? {
                    surf.cell = v;
                }
                let (mesh, frames) = if fluid_mode != sim::FluidMode::Sph {
                    sim::simulate_fluid_surface_mode(
                        count, &params, &surf, fluid_mode, &flip_params)
                } else if fast {
                    let centers = crate::perbaikan3::
                        simulate_fluid_fast(count, &params);
                    sim::fluid_surface_frames(name, &centers,
                                              spacing, &surf)
                } else {
                    sim::simulate_fluid_surface(count, &params, &surf)
                }.map_err(|e| format!("baris {}: {}", line, e))?;
                let nv = mesh.vertices.len();
                st.scene.objects.push(Object::new(name, mesh));
                sim::bake_vertex_frames(&mut st.scene, name, &frames, f0);
                st.log.push(format!(
                    "fluid {} surface frame {}..{} permukaan halus marching tetrahedra vertex={} (bake shape key)",
                    name, f0, f0 + (count - 1) as f64, nv));
                return Ok(());
            }
            let centers = if fluid_mode != sim::FluidMode::Sph {
                sim::simulate_fluid_mode(count, &params, fluid_mode,
                                         &flip_params)
                    .map_err(|e| format!("baris {}: {}", line, e))?
            } else if fast {
                crate::perbaikan3::simulate_fluid_fast(count, &params)
            } else {
                sim::simulate_fluid(count, &params)
            };
            let actual = centers.first().map(|c| c.len()).unwrap_or(0);
            let psize = opt_num(tok, "particle-size", line)?
                .unwrap_or_else(|| {
                    let vol = size[0] * size[1] * size[2];
                    (vol / actual.max(1) as f64).cbrt() * 0.55
                });
            let mesh = sim::particle_mesh(name, &centers[0], psize);
            st.scene.objects.push(Object::new(name, mesh));
            let alive = vec![true; actual];
            let frames: Vec<Vec<V3>> = centers.iter()
                .map(|c| sim::particle_frame(c, &alive, psize)).collect();
            sim::bake_vertex_frames(&mut st.scene, name, &frames, f0);
            let last = centers.last().unwrap();
            let (mut lo, mut hi) = ([f64::INFINITY; 3],
                                    [f64::NEG_INFINITY; 3]);
            for c in last {
                for i in 0..3 {
                    lo[i] = lo[i].min(c[i]);
                    hi[i] = hi[i].max(c[i]);
                }
            }
            st.log.push(format!(
                "fluid {} partikel={} frame {}..{} SPH {}, sebaran akhir x[{:.2},{:.2}] y[{:.2},{:.2}] z[{:.2},{:.2}] (bake shape key, render bola kecil)",
                name, actual, f0, f0 + (count - 1) as f64,
                if fast { "spatial-hash skala besar" }
                else { "skala kecil" },
                lo[0], hi[0], lo[1], hi[1], lo[2], hi[2]));
            Ok(())
        }
        // -------------------------------------------- tahap 6
        "shader" => {
            // shader <objek> node <id> <jenis> [opsi]
            // shader <objek> output <id> | clear | list
            let sub = tok.get(2).copied().unwrap_or("");
            let o = st.scene.get_mut(name).ok_or_else(|| format!(
                "baris {}: objek '{}' tidak ada", line, name))?;
            match sub {
                "clear" => {
                    o.shader = None;
                    st.log.push(format!("shader {} dibersihkan", name));
                }
                "list" => {
                    let d = o.shader.as_ref()
                        .map(|g| g.describe())
                        .unwrap_or_else(|| "tidak ada graph".into());
                    st.log.push(format!("shader {}: {}", name, d));
                }
                "output" => {
                    let id = tok.get(3).copied().ok_or_else(|| format!(
                        "baris {}: shader output butuh id node", line))?;
                    let g = o.shader.get_or_insert_with(ShaderGraph::default);
                    if !g.nodes.iter().any(|n| n.id == id) {
                        return Err(format!(
                            "baris {}: node shader '{}' belum dibuat",
                            line, id));
                    }
                    g.output = Some(id.to_string());
                    st.log.push(format!("shader {} output={}", name, id));
                }
                "node" => {
                    let id = tok.get(3).copied().ok_or_else(|| format!(
                        "baris {}: shader node butuh id", line))?;
                    let kind_name = tok.get(4).copied().unwrap_or("");
                    let col = |key: &str, d: [f64; 3]| -> Result<[f64; 3], String> {
                        Ok(vec_arg(tok, key, line)?.unwrap_or(d))
                    };
                    let kind = match kind_name {
                        "principled" => ShaderNodeKind::Principled {
                            color: col("color", o.color)?,
                            roughness: opt_num(tok, "roughness", line)?
                                .unwrap_or(o.roughness),
                            metallic: opt_num(tok, "metallic", line)?
                                .unwrap_or(o.metallic),
                            emission: col("emission", o.emission)?,
                        },
                        "diffuse" => ShaderNodeKind::Diffuse {
                            color: col("color", o.color)?,
                            roughness: opt_num(tok, "roughness", line)?
                                .unwrap_or(0.9),
                        },
                        "glossy" => ShaderNodeKind::Glossy {
                            color: col("color", [1.0; 3])?,
                            roughness: opt_num(tok, "roughness", line)?
                                .unwrap_or(0.15),
                        },
                        "emission" => ShaderNodeKind::Emission {
                            color: col("color", [1.0; 3])?,
                            strength: opt_num(tok, "strength", line)?
                                .unwrap_or(1.0),
                        },
                        "color" => ShaderNodeKind::Color {
                            color: col("color", o.color)? },
                        "fresnel" => ShaderNodeKind::Fresnel {
                            ior: opt_num(tok, "ior", line)?.unwrap_or(1.45) },
                        "noise" => ShaderNodeKind::Noise {
                            scale: opt_num(tok, "scale", line)?
                                .unwrap_or(4.0),
                            color: col("color", [0.1; 3])?,
                            color2: col("color2", [0.9; 3])?,
                        },
                        "checker" => ShaderNodeKind::Checker {
                            scale: opt_num(tok, "scale", line)?
                                .unwrap_or(4.0),
                            color: col("color", [0.1; 3])?,
                            color2: col("color2", [0.9; 3])?,
                        },
                        "mix" => ShaderNodeKind::Mix {
                            a: tok.get(5).copied().ok_or_else(|| format!(
                                "baris {}: mix butuh node a b", line))?
                                .to_string(),
                            b: tok.get(6).copied().ok_or_else(|| format!(
                                "baris {}: mix butuh node a b", line))?
                                .to_string(),
                            fac: opt_num(tok, "fac", line)?.unwrap_or(0.5),
                            fac_node: tok.iter().position(|t| *t == "facnode")
                                .and_then(|p| tok.get(p + 1))
                                .map(|s| s.to_string()),
                        },
                        "ramp" => ShaderNodeKind::ColorRamp {
                            input: tok.get(5).copied().ok_or_else(|| format!(
                                "baris {}: ramp butuh node input", line))?
                                .to_string(),
                            a: col("color", [0.0; 3])?,
                            b: col("color2", [1.0; 3])?,
                        },
                        "bump" => ShaderNodeKind::Bump {
                            input: tok.get(5).copied().ok_or_else(|| format!(
                                "baris {}: bump butuh node input", line))?
                                .to_string(),
                            strength: opt_num(tok, "strength", line)?
                                .unwrap_or(0.5),
                            scale: opt_num(tok, "scale", line)?
                                .unwrap_or(6.0),
                        },
                        other => return Err(format!(
                            "baris {}: jenis node shader '{}' tidak dikenal \
                             (principled/diffuse/glossy/emission/mix/\
                             fresnel/noise/checker/ramp/bump/color)",
                            line, other)),
                    };
                    let g = o.shader.get_or_insert_with(ShaderGraph::default);
                    g.set_node(id, kind);
                    st.log.push(format!("shader {} node {} {} ok",
                                        name, id, kind_name));
                }
                other => return Err(format!(
                    "baris {}: shader sub-perintah '{}' tidak dikenal \
                     (node/output/clear/list)", line, other)),
            }
            Ok(())
        }
        "geonodes" => {
            // geonodes <hasil> node <id> <jenis> ...
            // geonodes <hasil> output <id>  -> bangun objek hasil
            let sub = tok.get(2).copied().unwrap_or("");
            match sub {
                "node" => {
                    let id = tok.get(3).copied().ok_or_else(|| format!(
                        "baris {}: geonodes node butuh id", line))?;
                    let kind_name = tok.get(4).copied().unwrap_or("");
                    let arg = |i: usize| -> Result<String, String> {
                        tok.get(i).map(|s| s.to_string()).ok_or_else(||
                            format!("baris {}: argumen geonodes kurang", line))
                    };
                    let kind = match kind_name {
                        "input" => GeoNodeKind::Input { object: arg(5)? },
                        "distribute" => GeoNodeKind::Distribute {
                            input: arg(5)?,
                            count: cek_jumlah(
                                opt_num(tok, "count", line)?
                                    .unwrap_or(20.0),
                                line, "geonodes distribute count",
                                100_000)?,
                            seed: opt_num(tok, "seed", line)?
                                .unwrap_or(42.0) as u64,
                        },
                        "grid" => {
                            let nx = cek_jumlah(num(tok, 5, line)?,
                                line, "geonodes grid nx", 1000)?;
                            let ny = cek_jumlah(num(tok, 6, line)?,
                                line, "geonodes grid ny", 1000)?;
                            if nx * ny > 1_000_000 {
                                return Err(format!(
                                    "baris {}: geonodes grid {}x{} \
                                     terlalu besar (titik <= 1000000)",
                                    line, nx, ny));
                            }
                            GeoNodeKind::Grid {
                                nx, ny,
                                spacing: positif(
                                    opt_num(tok, "spacing", line)?
                                        .unwrap_or(1.0),
                                    line, "geonodes grid spacing")?,
                                z: opt_num(tok, "z", line)?
                                    .unwrap_or(0.0),
                            }
                        }
                        "instance" => GeoNodeKind::Instance {
                            points: arg(5)?, object: arg(6)?,
                            scale: positif(
                                opt_num(tok, "scale", line)?
                                    .unwrap_or(1.0),
                                line, "skala geonodes instance")?,
                            random_scale: nonnegatif(
                                opt_num(tok, "random", line)?
                                    .unwrap_or(0.0),
                                line, "geonodes instance random")?,
                            seed: opt_num(tok, "seed", line)?
                                .unwrap_or(7.0) as u64,
                        },
                        "transform" => {
                            let scale = vec_arg(tok, "scale", line)?
                                .unwrap_or([1.0; 3]);
                            for (i, sumbu) in ["x", "y", "z"]
                                .iter().enumerate() {
                                positif(scale[i], line, &format!(
                                    "skala geonodes transform {}",
                                    sumbu))?;
                            }
                            GeoNodeKind::Transform {
                                input: arg(5)?,
                                move_: vec_arg(tok, "move", line)?
                                    .unwrap_or([0.0; 3]),
                                rotate: vec_arg(tok, "rotate", line)?
                                    .unwrap_or([0.0; 3]),
                                scale,
                            }
                        }
                        "join" => GeoNodeKind::Join {
                            a: arg(5)?, b: arg(6)? },
                        "boolean" => GeoNodeKind::Boolean {
                            a: arg(5)?, b: arg(6)?,
                            op: tok.get(7).copied().unwrap_or("union")
                                .to_string(),
                        },
                        "extrude" => GeoNodeKind::Extrude {
                            input: arg(5)?,
                            dist: opt_num(tok, "dist", line)?
                                .unwrap_or(0.5),
                        },
                        other => return Err(format!(
                            "baris {}: jenis node geometri '{}' tidak \
                             dikenal (input/distribute/grid/instance/\
                             transform/join/boolean/extrude)", line, other)),
                    };
                    st.geo.entry(name.to_string())
                        .or_insert_with(GeoGraph::default)
                        .set_node(id, kind);
                    st.log.push(format!("geonodes {} node {} {} ok",
                                        name, id, kind_name));
                    Ok(())
                }
                "output" => {
                    let id = tok.get(3).copied().ok_or_else(|| format!(
                        "baris {}: geonodes output butuh id", line))?;
                    let graph = st.geo.get(name).cloned().ok_or_else(||
                        format!("baris {}: geonodes '{}' belum ada node",
                                line, name))?;
                    let mut graph = graph;
                    graph.output = Some(id.to_string());
                    let scene_ref = &st.scene;
                    let mesh = graph.evaluate(&|n| scene_ref.get(n)
                        .map(|o| o.mesh.clone()))
                        .map_err(|e| format!("baris {}: {}", line, e))?;
                    cek_operasi(st, line, "geonodes output", name,
                        mesh.vertices.len() as u128,
                        mesh.faces.len() as u128)?;
                    st.geo.insert(name.to_string(), graph);
                    if let Some(o) = st.scene.get_mut(name) {
                        o.mesh = mesh;
                    } else {
                        st.scene.objects.push(Object::new(name, mesh));
                    }
                    let o = st.scene.get(name).unwrap();
                    st.log.push(format!("geonodes {} output={}: {}",
                        name, id, audit(&o.mesh).summary()));
                    Ok(())
                }
                other => Err(format!(
                    "baris {}: geonodes sub-perintah '{}' tidak dikenal \
                     (node/output)", line, other)),
            }
        }
        "comp" => {
            // comp node <id> <jenis> ... ; comp output <id> <path.png>
            let sub = tok.get(1).copied().unwrap_or("");
            match sub {
                "node" => {
                    let id = tok.get(2).copied().ok_or_else(|| format!(
                        "baris {}: comp node butuh id", line))?;
                    let kind_name = tok.get(3).copied().unwrap_or("");
                    let arg = |i: usize| -> Result<String, String> {
                        tok.get(i).map(|s| s.to_string()).ok_or_else(||
                            format!("baris {}: argumen comp kurang", line))
                    };
                    let size = |tok: &[&str]|
                        -> Result<(usize, usize), String> {
                        opt_resolusi(tok, line, "comp")
                    };
                    let kind = match kind_name {
                        "render" => {
                            let (w, h) = size(tok)?;
                            CompNodeKind::Render {
                                pathtrace: tok.contains(&"pathtrace"),
                                width: w, height: h,
                                samples: cek_jumlah(
                                    opt_num(tok, "samples", line)?
                                        .unwrap_or(32.0),
                                    line, "comp samples", 100_000)?,
                            }
                        }
                        "grease" => {
                            let (w, h) = size(tok)?;
                            CompNodeKind::Grease { width: w, height: h,
                                frame: opt_num(tok, "frame", line)? }
                        }
                        "blur" => CompNodeKind::Blur {
                            input: arg(4)?,
                            radius: cek_jumlah(
                                opt_num(tok, "radius", line)?
                                    .unwrap_or(3.0),
                                line, "comp blur radius", 512)?,
                        },
                        "glare" => CompNodeKind::Glare {
                            input: arg(4)?,
                            threshold: opt_num(tok, "threshold", line)?
                                .unwrap_or(0.8),
                            strength: opt_num(tok, "strength", line)?
                                .unwrap_or(1.0),
                            radius: cek_jumlah(
                                opt_num(tok, "radius", line)?
                                    .unwrap_or(6.0),
                                line, "comp glare radius", 512)?,
                        },
                        "colorbalance" => CompNodeKind::ColorBalance {
                            input: arg(4)?,
                            lift: opt_num(tok, "lift", line)?.unwrap_or(0.0),
                            gamma: opt_num(tok, "gamma", line)?
                                .unwrap_or(1.0),
                            gain: opt_num(tok, "gain", line)?.unwrap_or(1.0),
                        },
                        "vignette" => CompNodeKind::Vignette {
                            input: arg(4)?,
                            strength: opt_num(tok, "strength", line)?
                                .unwrap_or(0.5),
                        },
                        "alphaover" => CompNodeKind::AlphaOver {
                            bg: arg(4)?, fg: arg(5)?,
                            opacity: opt_num(tok, "opacity", line)?
                                .unwrap_or(1.0),
                        },
                        "chromakey" | "lensdistortion" =>
                            stage6::parse_comp_node_kind(&tok[3..])
                                .map_err(|e| format!(
                                    "baris {}: {}", line, e))?,
                        other => return Err(format!(
                            "baris {}: jenis node compositor '{}' tidak \
                             dikenal (render/grease/blur/glare/\
                             colorbalance/vignette/alphaover/\
                             chromakey/lensdistortion)",
                            line, other)),
                    };
                    st.comp.set_node(id, kind);
                    st.log.push(format!("comp node {} {} ok",
                                        id, kind_name));
                    Ok(())
                }
                "output" => {
                    let id = tok.get(2).copied().ok_or_else(|| format!(
                        "baris {}: comp output butuh id", line))?;
                    let path = tok.get(3).copied().ok_or_else(|| format!(
                        "baris {}: comp output butuh path .png", line))?;
                    let exposure = opt_exposure(tok, line)?;
                    st.comp.output = Some(id.to_string());
                    let ci = st.comp.evaluate(&st.scene, &st.grease)
                        .map_err(|e| format!("baris {}: {}", line, e))?;
                    ci.img.save_png(path, exposure)
                        .map_err(|e| format!("baris {}: {}", line, e))?;
                    st.log.push(format!(
                        "comp output {} {}x{} -> {}", id,
                        ci.img.width, ci.img.height, path));
                    Ok(())
                }
                other => Err(format!(
                    "baris {}: comp sub-perintah '{}' tidak dikenal \
                     (node/output)", line, other)),
            }
        }
        "grease" => {
            // grease stroke [frame n] [color r g b] [width w] [fill]
            //        points x1 y1 x2 y2 ...
            // grease render <path.png> [width w] [height h] [frame n] [over]
            // grease anim <prefix> <f0> <f1> [width w] [height h]
            //        [fps n] [gif path] [mp4 path] [over]
            // grease clear
            let sub = tok.get(1).copied().unwrap_or("");
            match sub {
                "clear" => {
                    st.grease.clear();
                    st.log.push("grease dibersihkan".into());
                    Ok(())
                }
                "stroke" => {
                    let p = tok.iter().position(|t| *t == "points")
                        .ok_or_else(|| format!(
                            "baris {}: grease stroke butuh 'points x y ...'",
                            line))?;
                    let mut points = Vec::new();
                    let mut i = p + 1;
                    while i + 1 < tok.len() {
                        points.push([num(tok, i, line)?,
                                     num(tok, i + 1, line)?]);
                        i += 2;
                    }
                    if points.is_empty() {
                        return Err(format!(
                            "baris {}: grease stroke tanpa titik", line));
                    }
                    let pressures: Vec<f64> =
                        match tok.iter().position(|t| *t == "pressure") {
                            Some(pp) => {
                                let mut v = Vec::new();
                                let mut j = pp + 1;
                                while j < p {
                                    v.push(num(tok, j, line)?);
                                    j += 1;
                                }
                                v
                            }
                            None => Vec::new(),
                        };
                    st.grease.push(Stroke {
                        points,
                        width: positif(
                            opt_num(tok, "width", line)?.unwrap_or(4.0),
                            line, "lebar stroke grease")?,
                        color: vec_arg(tok, "color", line)?
                            .unwrap_or([1.0, 1.0, 1.0]),
                        fill: tok.contains(&"fill"),
                        frame: opt_num(tok, "frame", line)?,
                        layer: opt_num(tok, "layer", line)?
                            .unwrap_or(0.0) as i32,
                        pressures,
                        layer_visible: true,
                    });
                    st.log.push(format!("grease stroke #{} ({} titik)",
                        st.grease.len(),
                        st.grease.last().unwrap().points.len()));
                    Ok(())
                }
                "layer" => {
                    // grease layer <n> hide|show
                    let n = num(tok, 2, line)? as i32;
                    let vis = tok.get(3).copied() != Some("hide");
                    let mut cnt = 0;
                    for s in &mut st.grease {
                        if s.layer == n { s.layer_visible = vis; cnt += 1; }
                    }
                    st.log.push(format!("grease layer {} {} ({} stroke)",
                                        n, if vis { "show" } else { "hide" },
                                        cnt));
                    Ok(())
                }
                "render" => {
                    let path = tok.get(2).copied().ok_or_else(|| format!(
                        "baris {}: grease render butuh path .png", line))?;
                    let (w, h) = opt_resolusi(tok, line,
                                              "grease render")?;
                    let exposure = opt_exposure(tok, line)?;
                    let frame = opt_num(tok, "frame", line)?;
                    let mut ci = if tok.contains(&"over") {
                        let mut stt = RenderSettings::default();
                        stt.width = w; stt.height = h;
                        let img = render::render_raster(&st.scene, &stt);
                        stage6::CompImage { alpha: vec![1.0; w * h], img }
                    } else {
                        stage6::CompImage::solid(w, h,
                                                 st.scene.background, 1.0)
                    };
                    if tok.contains(&"onion") {
                        let before = opt_num(tok, "onion-before", line)?
                            .unwrap_or(1.0) as usize;
                        let after = opt_num(tok, "onion-after", line)?
                            .unwrap_or(1.0) as usize;
                        stage6::draw_grease_onion(
                            &mut ci, &st.grease,
                            frame.unwrap_or(0.0), before, after, 0.45);
                    } else if tok.contains(&"tween") {
                        let tw = stage6::grease_tween_frame(
                            &st.grease, frame.unwrap_or(0.0));
                        stage6::draw_strokes(&mut ci, &tw, None);
                    } else {
                        stage6::draw_strokes(&mut ci, &st.grease, frame);
                    }
                    ci.img.save_png(path, exposure)
                        .map_err(|e| format!("baris {}: {}", line, e))?;
                    st.log.push(format!("grease render {}x{} -> {}",
                                        w, h, path));
                    Ok(())
                }
                "anim" => {
                    let prefix = tok.get(2).copied().ok_or_else(|| format!(
                        "baris {}: grease anim butuh prefix", line))?;
                    let f0 = num(tok, 3, line)? as i64;
                    let f1 = num(tok, 4, line)? as i64;
                    if f1 < f0 || f1 - f0 > 600 {
                        return Err(format!(
                            "baris {}: grease anim rentang frame tidak valid",
                            line));
                    }
                    let (w, h) = opt_resolusi(tok, line,
                                              "grease anim")?;
                    let exposure = opt_exposure(tok, line)?;
                    let fps = cek_fps(
                        opt_num(tok, "fps", line)?.unwrap_or(24.0),
                        line)?;
                    let over = tok.contains(&"over");
                    let base = if over {
                        let mut stt = RenderSettings::default();
                        stt.width = w; stt.height = h;
                        Some(render::render_raster(&st.scene, &stt))
                    } else { None };
                    let mut frames = Vec::new();
                    for f in f0..=f1 {
                        let mut ci = match &base {
                            Some(img) => stage6::CompImage {
                                alpha: vec![1.0; w * h], img: img.clone() },
                            None => stage6::CompImage::solid(
                                w, h, st.scene.background, 1.0),
                        };
                        if tok.contains(&"tween") {
                            let tw = stage6::grease_tween_frame(
                                &st.grease, f as f64);
                            stage6::draw_strokes(&mut ci, &tw, None);
                        } else {
                            stage6::draw_strokes(&mut ci, &st.grease,
                                                 Some(f as f64));
                        }
                        let path = format!("{}-{:04}.png", prefix, f);
                        ci.img.save_png(&path, exposure)
                            .map_err(|e| format!("baris {}: {}", line, e))?;
                        frames.push(ci.img);
                    }
                    st.log.push(format!(
                        "grease anim {} frame {}x{} -> {}-NNNN.png",
                        frames.len(), w, h, prefix));
                    if let Some(p) = tok.iter().position(|t| *t == "gif") {
                        let gif = tok.get(p + 1).copied().ok_or_else(||
                            format!("baris {}: gif butuh path", line))?;
                        let bytes = anim::encode_gif(&frames, fps,
                                                     exposure);
                        std::fs::write(gif, &bytes).map_err(|e| format!(
                            "baris {}: gagal tulis GIF {}: {}",
                            line, gif, e))?;
                        st.log.push(format!("grease anim gif -> {} ({} byte)",
                                            gif, bytes.len()));
                    }
                    if let Some(p) = tok.iter().position(|t| *t == "mp4") {
                        let mp4 = tok.get(p + 1).copied().ok_or_else(||
                            format!("baris {}: mp4 butuh path", line))?;
                        let ffmpeg = std::env::var("SCULPTA_FFMPEG")
                            .unwrap_or_else(|_| "ffmpeg".to_string());
                        let pattern = format!("{}-%04d.png", prefix);
                        let out = std::process::Command::new(&ffmpeg)
                            .args(["-y", "-v", "error", "-framerate",
                                   &format!("{}", fps), "-start_number",
                                   &format!("{}", f0), "-i", &pattern,
                                   "-c:v", "libx264", "-pix_fmt",
                                   "yuv420p", mp4])
                            .output().map_err(|e| format!(
                                "baris {}: ffmpeg tidak ditemukan ({}): {}",
                                line, ffmpeg, e))?;
                        if !out.status.success() {
                            return Err(format!(
                                "baris {}: ffmpeg grease anim gagal: {}",
                                line, String::from_utf8_lossy(&out.stderr)));
                        }
                        st.log.push(format!("grease anim mp4 -> {}", mp4));
                    }
                    Ok(())
                }
                other => Err(format!(
                    "baris {}: grease sub-perintah '{}' tidak dikenal \
                     (stroke/render/anim/clear)", line, other)),
            }
        }
        "seq" => {
            // seq clip <path> [trim detik] [duration detik]
            // seq text <kata...> ; seq crossfade <detik> ; seq clear
            // seq render <out.mp4> [fps n] [width w] [height h]
            let sub = tok.get(1).copied().unwrap_or("");
            match sub {
                "clear" => {
                    st.seq = Sequencer::default();
                    st.log.push("seq dibersihkan".into());
                    Ok(())
                }
                "clip" => {
                    let path = tok.get(2).copied().ok_or_else(|| format!(
                        "baris {}: seq clip butuh path", line))?;
                    st.seq.clips.push(SeqClip {
                        path: path.to_string(),
                        trim_start: nonnegatif(
                            opt_num(tok, "trim", line)?.unwrap_or(0.0),
                            line, "seq clip trim")?,
                        duration: match opt_num(tok, "duration", line)? {
                            Some(d) => Some(positif(
                                d, line, "seq clip duration")?),
                            None => None,
                        },
                    });
                    st.log.push(format!("seq clip #{} {}",
                                        st.seq.clips.len(), path));
                    Ok(())
                }
                "text" => {
                    let t = text.splitn(3, ' ').nth(2).unwrap_or("")
                        .trim().to_string();
                    st.seq.text = if t.is_empty() { None } else { Some(t) };
                    st.log.push(format!("seq text: {:?}",
                                        st.seq.text));
                    Ok(())
                }
                "audio" => {
                    // seq audio <path> [fadein s] [fadeout s] [volume v]
                    let path = tok.get(2).copied().ok_or_else(|| format!(
                        "baris {}: seq audio butuh path", line))?;
                    st.seq.audio = Some(path.to_string());
                    st.seq.audio_fade_in = nonnegatif(
                        opt_num(tok, "fadein", line)?.unwrap_or(0.0),
                        line, "seq audio fadein")?;
                    st.seq.audio_fade_out = nonnegatif(
                        opt_num(tok, "fadeout", line)?.unwrap_or(0.0),
                        line, "seq audio fadeout")?;
                    st.seq.audio_volume = nonnegatif(
                        opt_num(tok, "volume", line)?.unwrap_or(1.0),
                        line, "seq audio volume")?;
                    st.log.push(format!("seq audio {}", path));
                    Ok(())
                }
                "transition" => {
                    let kind_name = tok.get(2).copied().ok_or_else(||
                        format!("baris {}: seq transition butuh jenis \
                                 (fade/wipeleft/wiperight/wipeup/\
                                 wipedown/slideleft/slideright/\
                                 slideup/slidedown)", line))?;
                    let dur = nonnegatif(
                        tok.get(3).map(|_| num(tok, 3, line))
                            .transpose()?.unwrap_or(0.3),
                        line, "durasi seq transition")?;
                    let kind = stage6::SeqTransition::parse(kind_name)
                        .map_err(|e| format!("baris {}: {}", line, e))?;
                    st.seq.set_transition(kind, dur);
                    st.log.push(format!(
                        "seq transition {} {}s", kind_name, dur));
                    Ok(())
                }
                "speed" => {
                    let clip = num(tok, 2, line)? as usize;
                    let factor = positif(num(tok, 3, line)?, line,
                                         "seq speed faktor")?;
                    if clip >= st.seq.clips.len() {
                        return Err(format!(
                            "baris {}: seq speed klip {} tidak ada \
                             ({} klip)", line, clip,
                            st.seq.clips.len()));
                    }
                    st.seq.set_speed(clip, factor);
                    st.log.push(format!(
                        "seq speed klip {} x{}", clip, factor));
                    Ok(())
                }
                "speedramp" => {
                    let clip = num(tok, 2, line)? as usize;
                    let from = positif(num(tok, 3, line)?, line,
                                       "seq speedramp dari")?;
                    let to = positif(num(tok, 4, line)?, line,
                                     "seq speedramp ke")?;
                    if clip >= st.seq.clips.len() {
                        return Err(format!(
                            "baris {}: seq speedramp klip {} tidak ada \
                             ({} klip)", line, clip,
                            st.seq.clips.len()));
                    }
                    st.seq.set_speed_ramp(clip, from, to);
                    st.log.push(format!(
                        "seq speedramp klip {} {}->{}",
                        clip, from, to));
                    Ok(())
                }
                "crossfade" => {
                    st.seq.crossfade = nonnegatif(num(tok, 2, line)?,
                                                  line,
                                                  "seq crossfade")?;
                    st.log.push(format!("seq crossfade {}s",
                                        st.seq.crossfade));
                    Ok(())
                }
                "render" => {
                    let out = tok.get(2).copied().ok_or_else(|| format!(
                        "baris {}: seq render butuh path .mp4", line))?;
                    // Sequencer tidak punya exposure sendiri;
                    // bila diberikan, tetap divalidasi supaya
                    // nilai negatif tidak diam-diam diabaikan.
                    if opt_num(tok, "exposure", line)?.is_some() {
                        opt_exposure(tok, line)?;
                        return Err(format!(
                            "baris {}: seq render tidak mendukung \
                             exposure (atur exposure saat render \
                             klip sumbernya)",
                            line));
                    }
                    let fps = cek_fps(
                        opt_num(tok, "fps", line)?.unwrap_or(24.0),
                        line)?;
                    let (w, h) = opt_resolusi(tok, line,
                                              "seq render")?;
                    let msg = stage6::render_sequencer(&st.seq, out, fps, w, h)
                        .map_err(|e| format!("baris {}: {}", line, e))?;
                    st.log.push(msg);
                    Ok(())
                }
                other => Err(format!(
                    "baris {}: seq sub-perintah '{}' tidak dikenal \
                     (clip/text/crossfade/render/clear)", line, other)),
            }
        }
        "trackpoint" => {
            // trackpoint <nama> <x> <y>  (piksel di frame pertama)
            let x = num(tok, 2, line)?;
            let y = num(tok, 3, line)?;
            st.trackpoints.push((name.to_string(), [x, y]));
            st.log.push(format!("trackpoint {} ({:.0},{:.0})",
                                name, x, y));
            Ok(())
        }
        "track" => {
            // track <prefix> <f0> <f1> [ext ppm|png] [template r]
            //       [search r] [apply]
            let prefix = tok.get(1).copied().ok_or_else(|| format!(
                "baris {}: track butuh prefix frame", line))?;
            let f0 = num(tok, 2, line)? as i64;
            let f1 = num(tok, 3, line)? as i64;
            let ext = tok.iter().position(|t| *t == "ext")
                .and_then(|p| tok.get(p + 1)).copied().unwrap_or("png");
            if st.trackpoints.is_empty() {
                return Err(format!(
                    "baris {}: track butuh trackpoint dulu", line));
            }
            if f1 < f0 || f1 - f0 > 10_000 {
                return Err(format!(
                    "baris {}: track rentang frame {}..{} tidak valid \
                     (jumlah frame <= 10001)",
                    line, f0, f1));
            }
            let mut frames = Vec::new();
            for f in f0..=f1 {
                let path = format!("{}-{:04}.{}", prefix, f, ext);
                frames.push(stage6::load_image_any(&path)
                    .map_err(|e| format!("baris {}: {}", line, e))?);
            }
            let tr = opt_num(tok, "template", line)?.unwrap_or(6.0)
                as usize;
            let sr = opt_num(tok, "search", line)?.unwrap_or(16.0)
                as usize;
            let mut tracks = Vec::new();
            for (pname, start) in &st.trackpoints {
                let t = stage6::track_point(&frames, *start, tr, sr);
                let last = t.last().unwrap();
                st.log.push(format!(
                    "track {}: ({:.0},{:.0}) -> ({:.0},{:.0}) ssd={:.5}",
                    pname, start[0], start[1], last.0[0], last.0[1],
                    last.1));
                tracks.push(t);
            }
            let (dx, dy, scale) =
                stage6::estimate_camera_motion(&tracks);
            st.log.push(format!(
                "track estimasi gerak kamera 2D: dx={:.1}px dy={:.1}px \
                 skala={:.3} ({} frame, template matching)",
                dx, dy, scale, frames.len()));
            if tok.contains(&"apply") {
                // Geser kamera berlawanan gerak titik (kasar, satuan
                // dunia = piksel/100) sebagai keyframe f0..f1.
                let cam = st.scene.camera.position;
                let look = st.scene.camera.target;
                let ease = anim::Ease::Linear;
                st.scene.anim.set_key("camera", "loc", f0 as f64,
                    vec![cam[0], cam[1], cam[2]], ease.clone());
                st.scene.anim.set_key("camera", "loc", f1 as f64,
                    vec![cam[0] - dx / 100.0, cam[1],
                         cam[2] + dy / 100.0], ease.clone());
                st.scene.anim.set_key("camera", "look", f0 as f64,
                    vec![look[0], look[1], look[2]], ease.clone());
                st.scene.anim.set_key("camera", "look", f1 as f64,
                    vec![look[0] - dx / 100.0, look[1],
                         look[2] + dy / 100.0], ease);
                st.log.push(
                    "track apply: keyframe kamera kasar dipasang".into());
            }
            Ok(())
        }
        "pnp_point" => {
            // pnp_point <x> <y> <z> <u> <v>
            st.pnp_points.push((
                [num(tok, 1, line)?, num(tok, 2, line)?,
                 num(tok, 3, line)?],
                [num(tok, 4, line)?, num(tok, 5, line)?]));
            st.log.push(format!("pnp_point #{}", st.pnp_points.len()));
            Ok(())
        }
        "pnp_solve" => {
            // pnp_solve <focal> <cx> <cy> [apply]
            let focal = num(tok, 1, line)?;
            let cx = num(tok, 2, line)?;
            let cy = num(tok, 3, line)?;
            let p3: Vec<V3> = st.pnp_points.iter().map(|p| p.0).collect();
            let p2: Vec<[f64; 2]> =
                st.pnp_points.iter().map(|p| p.1).collect();
            let pose = crate::perbaikan2::solve_pnp(
                &p3, &p2, focal, cx, cy, st.scene.camera.position)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            let pos = pose.camera_position();
            st.log.push(format!(
                "pnp_solve rms={:.3}px kamera=[{:.3},{:.3},{:.3}]",
                pose.rms_px, pos[0], pos[1], pos[2]));
            if tok.contains(&"apply") {
                // Target = centroid titik 3D.
                let mut c = [0.0; 3];
                for p in &p3 { c = add(c, *p); }
                st.scene.camera.position = pos;
                st.scene.camera.target =
                    scale(c, 1.0 / p3.len().max(1) as f64);
                st.log.push("pnp_solve apply: kamera dipasang".into());
            }
            Ok(())
        }
        "thicken" => {
            // thicken <obj> <tebal>: ketebalan hasil bake cloth/soft
            let thickness = num(tok, 2, line)?;
            let summary = crate::perbaikan3::thicken_object(
                &mut st.scene, name, thickness)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            st.log.push(format!(
                "thicken {} tebal={}: {}", name, thickness, summary));
            Ok(())
        }
        "uvpack" => {
            let margin = tok.get(2).map(|_| num(tok, 2, line))
                .transpose()?.unwrap_or(0.01);
            let o = st.scene.get_mut(name).ok_or_else(|| format!(
                "baris {}: objek '{}' tidak ada", line, name))?;
            let islands = crate::perbaikan3::uv_pack(&mut o.mesh,
                                                     margin)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            st.log.push(format!(
                "uvpack {}: {} island dipack ke 0..1 margin {}",
                name, islands, margin));
            Ok(())
        }
        "paint3d" => {
            // paint3d <obj> x y z <radius> <r> <g> <b> [strength]
            let center = [num(tok, 2, line)?, num(tok, 3, line)?,
                          num(tok, 4, line)?];
            let radius = num(tok, 5, line)?;
            let color = [num(tok, 6, line)?, num(tok, 7, line)?,
                         num(tok, 8, line)?];
            let strength = tok.get(9).map(|_| num(tok, 9, line))
                .transpose()?.unwrap_or(1.0);
            let o = st.scene.get_mut(name).ok_or_else(|| format!(
                "baris {}: objek '{}' tidak ada", line, name))?;
            let base = o.color;
            let touched = crate::perbaikan3::paint3d(
                &mut o.mesh, center, radius, color, base, strength)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            st.log.push(format!(
                "paint3d {} di ({:.2},{:.2},{:.2}) r={}: {} vertex",
                name, center[0], center[1], center[2], radius,
                touched));
            Ok(())
        }
        "shadergroup" => {
            // shadergroup save <nama> <obj> | apply <nama> <obj> | list
            match name {
                "save" => {
                    let gname = tok.get(2).copied().ok_or_else(||
                        format!("baris {}: shadergroup save butuh nama",
                                line))?;
                    let obj_name = tok.get(3).copied().ok_or_else(||
                        format!("baris {}: shadergroup save butuh objek",
                                line))?;
                    let graph = st.scene.get(obj_name)
                        .ok_or_else(|| format!(
                            "baris {}: objek '{}' tidak ada",
                            line, obj_name))?
                        .shader.clone().ok_or_else(|| format!(
                            "baris {}: objek '{}' belum punya shader                              graph", line, obj_name))?;
                    let n = graph.nodes.len();
                    st.shader_groups.insert(gname.to_string(), graph);
                    st.log.push(format!(
                        "shadergroup save {} dari {} ({} node)",
                        gname, obj_name, n));
                    Ok(())
                }
                "apply" => {
                    let gname = tok.get(2).copied().ok_or_else(||
                        format!("baris {}: shadergroup apply butuh nama",
                                line))?;
                    let obj_name = tok.get(3).copied().ok_or_else(||
                        format!("baris {}: shadergroup apply butuh objek",
                                line))?;
                    let graph = st.shader_groups.get(gname).cloned()
                        .ok_or_else(|| format!(
                            "baris {}: shadergroup '{}' belum disimpan",
                            line, gname))?;
                    let o = st.scene.get_mut(obj_name)
                        .ok_or_else(|| format!(
                            "baris {}: objek '{}' tidak ada",
                            line, obj_name))?;
                    o.shader = Some(graph);
                    st.log.push(format!(
                        "shadergroup apply {} -> {}", gname, obj_name));
                    Ok(())
                }
                "list" => {
                    let mut names: Vec<&String> =
                        st.shader_groups.keys().collect();
                    names.sort();
                    st.log.push(format!("shadergroup: [{}]",
                        names.iter().map(|n| n.as_str())
                            .collect::<Vec<_>>().join(", ")));
                    Ok(())
                }
                other => Err(format!(
                    "baris {}: shadergroup sub-perintah '{}' tidak                      dikenal (save|apply|list)", line, other)),
            }
        }
        "textttfkern" => {
            // textttfkern <nama> <font.ttf> <tinggi> <tebal> <teks...>
            let font_path = tok.get(2).copied().ok_or_else(|| format!(
                "baris {}: textttfkern butuh path font .ttf", line))?;
            let size = dimensi(num(tok, 3, line)? * unit, line,
                               "tinggi teks")?;
            let depth = dimensi(num(tok, 4, line)? * unit, line,
                                "tebal teks")?;
            let mut rest = text;
            for _ in 0..5 {
                rest = rest.trim_start();
                match rest.find(char::is_whitespace) {
                    Some(i) => rest = &rest[i..],
                    None => { rest = ""; break; }
                }
            }
            let content = rest.trim();
            if content.is_empty() {
                return Err(format!(
                    "baris {}: textttfkern butuh isi teks", line));
            }
            let nchar = content.chars().count() as u128;
            cek_ukuran_mesh(st, line, "textttfkern",
                            nchar * 2000, nchar * 3000, (0, 0))?;
            let font = std::fs::read(font_path).map_err(|e| format!(
                "baris {}: gagal baca font {}: {}", line, font_path, e))?;
            let (mesh, stats) = crate::perbaikan3::
                text_ttf_mesh_kerned(name, &font, content, size, depth)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            st.log.push(format!(
                "textttfkern {} kern={} pasangan ligature={} lebar={:.3}",
                name, stats.kern_pairs_applied,
                stats.ligatures_applied, stats.width));
            add_object!(mesh)
        }
        "textttfshape" => {
            // textttfshape <nama> <font.ttf> <tinggi> <tebal> <teks...>
            // GSUB ligature + GPOS kerning asli dari font.
            let font_path = tok.get(2).copied().ok_or_else(|| format!(
                "baris {}: textttfshape butuh path font .ttf", line))?;
            let size = dimensi(num(tok, 3, line)? * unit, line,
                               "tinggi teks")?;
            let depth = dimensi(num(tok, 4, line)? * unit, line,
                                "tebal teks")?;
            let mut rest = text;
            for _ in 0..5 {
                rest = rest.trim_start();
                match rest.find(char::is_whitespace) {
                    Some(i) => rest = &rest[i..],
                    None => { rest = ""; break; }
                }
            }
            let content = rest.trim();
            if content.is_empty() {
                return Err(format!(
                    "baris {}: textttfshape butuh isi teks", line));
            }
            let nchar = content.chars().count() as u128;
            cek_ukuran_mesh(st, line, "textttfshape",
                            nchar * 2000, nchar * 3000, (0, 0))?;
            let font = std::fs::read(font_path).map_err(|e| format!(
                "baris {}: gagal baca font {}: {}", line, font_path, e))?;
            let (mesh, stats) = crate::perbaikan2_media::
                text_ttf_mesh_shaped(name, &font, content, size, depth)
                .map_err(|e| format!("baris {}: {}", line, e))?;
            st.log.push(format!(
                "textttfshape {} ligature GSUB={} GPOS={} kern={} \
                 glyph={} lebar={:.3}",
                name, stats.ligatures_applied,
                stats.gpos_pairs_applied,
                stats.kern_table_pairs_applied, stats.glyphs.len(),
                stats.width));
            add_object!(mesh)
        }
        "bundle_point" => {
            // bundle_point <id> x y z (tebakan awal titik 3D)
            let p = [num(tok, 2, line)?, num(tok, 3, line)?,
                     num(tok, 4, line)?];
            if let Some(e) = st.bundle_points.iter_mut()
                .find(|(id, _)| id == name) {
                e.1 = p;
            } else {
                st.bundle_points.push((name.to_string(), p));
            }
            st.log.push(format!("bundle_point {} = {:?}", name, p));
            Ok(())
        }
        "bundle_cam" => {
            // bundle_cam <frame> x y z [look x y z]
            let frame = num(tok, 1, line)?;
            let pos = [num(tok, 2, line)?, num(tok, 3, line)?,
                       num(tok, 4, line)?];
            let look = vec_arg(tok, "look", line)?
                .unwrap_or(st.scene.camera.target);
            let cam = crate::perbaikan3::BundleCamera::
                from_look_at(pos, look);
            if let Some(e) = st.bundle_cams.iter_mut()
                .find(|(f, _)| (*f - frame).abs() < 1e-9) {
                e.1 = cam;
            } else {
                st.bundle_cams.push((frame, cam));
            }
            st.log.push(format!(
                "bundle_cam frame {} pos={:?} look={:?}",
                frame, pos, look));
            Ok(())
        }
        "bundle_obs" => {
            // bundle_obs <frame> <id> <u> <v>
            let frame = num(tok, 1, line)?;
            let id = tok.get(2).copied().ok_or_else(|| format!(
                "baris {}: bundle_obs butuh id titik", line))?;
            let uv = [num(tok, 3, line)?, num(tok, 4, line)?];
            st.bundle_obs.push((frame, id.to_string(), uv));
            st.log.push(format!(
                "bundle_obs frame {} {} ({:.1},{:.1}) #{}",
                frame, id, uv[0], uv[1], st.bundle_obs.len()));
            Ok(())
        }
        "bundle_clear" => {
            st.bundle_points.clear();
            st.bundle_cams.clear();
            st.bundle_obs.clear();
            st.log.push("bundle dibersihkan".into());
            Ok(())
        }
        "bundle_solve" => {
            // bundle_solve <focal> <cx> <cy> [rounds n] [apply]
            let focal = num(tok, 1, line)?;
            let cx = num(tok, 2, line)?;
            let cy = num(tok, 3, line)?;
            let rounds = opt_num(tok, "rounds", line)?
                .unwrap_or(30.0) as usize;
            let mut cams = st.bundle_cams.clone();
            cams.sort_by(|a, b| a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal));
            let cam_frames: Vec<f64> = cams.iter().map(|c| c.0)
                .collect();
            let cam_poses: Vec<_> = cams.iter().map(|c| c.1.clone())
                .collect();
            let points: Vec<V3> = st.bundle_points.iter()
                .map(|p| p.1).collect();
            let mut obs = Vec::new();
            for (frame, id, uv) in &st.bundle_obs {
                let ci = cam_frames.iter()
                    .position(|f| (*f - frame).abs() < 1e-9)
                    .ok_or_else(|| format!(
                        "baris {}: bundle_obs frame {} tanpa                          bundle_cam", line, frame))?;
                let pi = st.bundle_points.iter()
                    .position(|(pid, _)| pid == id)
                    .ok_or_else(|| format!(
                        "baris {}: bundle_obs titik '{}' tanpa                          bundle_point", line, id))?;
                obs.push((ci, pi, *uv));
            }
            // bundle_solve ... [distorsi] [huber <delta_px>]
            // [k1 <v>] [k2 <v>] — distorsi radial + robust Huber.
            let (result, dist_note) = if tok.contains(&"distorsi")
                || tok.contains(&"huber") {
                let delta = opt_num(tok, "huber", line)?
                    .unwrap_or(2.0);
                let k1 = opt_num(tok, "k1", line)?.unwrap_or(0.0);
                let k2 = opt_num(tok, "k2", line)?.unwrap_or(0.0);
                let cams2 = cam_poses.clone();
                let r = crate::perbaikan2::bundle_adjust_distorted(
                    &cams2, &points, &obs, focal, cx, cy, k1, k2,
                    delta, rounds)
                    .map_err(|e| format!("baris {}: {}", line, e))?;
                let note = format!(
                    " distorsi k1={:.4} k2={:.4} huber={} \
                     rms_inlier={:.3}px",
                    r.k1, r.k2, delta, r.rms_inlier_after);
                // Bungkus ke bentuk hasil lama untuk apply.
                let cameras = r.cameras;
                (crate::perbaikan3::BundleResult {
                    cameras,
                    points: r.points,
                    rms_before: r.rms_before,
                    rms_after: r.rms_after,
                    rounds: r.rounds,
                }, note)
            } else {
                (crate::perbaikan3::bundle_adjust(
                    &cam_poses, &points, &obs, focal, cx, cy, rounds)
                    .map_err(|e| format!("baris {}: {}", line, e))?,
                 String::new())
            };
            st.log.push(format!(
                "bundle_solve {} kamera {} titik {} observasi: \
                 rms {:.3}px -> {:.3}px{}",
                cam_poses.len(), points.len(), obs.len(),
                result.rms_before, result.rms_after, dist_note));
            if tok.contains(&"apply") {
                // Pasang pose hasil sebagai keyframe kamera +
                // titik hasil sebagai tebakan bundle berikutnya.
                for (i, cam) in result.cameras.iter().enumerate() {
                    let pos = cam.position();
                    // Target: centroid titik hasil.
                    let mut c = [0.0; 3];
                    for p in &result.points { c = add(c, *p); }
                    let target = scale(c, 1.0
                        / result.points.len().max(1) as f64);
                    st.scene.anim.set_key("camera", "loc",
                        cam_frames[i], pos.to_vec(), Ease::Linear);
                    st.scene.anim.set_key("camera", "look",
                        cam_frames[i], target.to_vec(), Ease::Linear);
                    if let Some(e) = st.bundle_cams.iter_mut()
                        .find(|(f, _)| (*f - cam_frames[i]).abs()
                              < 1e-9) {
                        e.1 = cam.clone();
                    }
                }
                for (i, p) in result.points.iter().enumerate() {
                    st.bundle_points[i].1 = *p;
                }
                st.log.push(
                    "bundle_solve apply: keyframe kamera dipasang"
                        .into());
            }
            Ok(())
        }
        "exportusd" => {
            let path = tok.get(1).copied().ok_or_else(|| format!(
                "baris {}: exportusd butuh path .usda", line))?;
            if path.ends_with(".usdc") {
                return Err(format!(
                    "baris {}: USDC biner belum didukung (format crate                      biner kompleks); pakai .usda teks", line));
            }
            std::fs::write(path, crate::perbaikan3::to_usda_full(&st.scene))
                .map_err(|e| format!("baris {}: gagal tulis {}: {}",
                                     line, path, e))?;
            st.log.push(format!("exportusd {} objek -> {}",
                                st.scene.objects.len(), path));
            Ok(())
        }
        "exportfbx" => {
            let path = tok.get(1).copied().ok_or_else(|| format!(
                "baris {}: exportfbx butuh path .fbx", line))?;
            if tok.contains(&"binary") {
                std::fs::write(path,
                    crate::perbaikan3::to_fbx_binary_full(&st.scene))
                    .map_err(|e| format!("baris {}: gagal tulis {}: {}",
                                         line, path, e))?;
                st.log.push(format!(
                    "exportfbx {} objek (binary 7400 + tekstur/\
                     skinning/blendshape/easing) -> {}",
                    st.scene.objects.len(), path));
            } else {
                std::fs::write(path,
                    crate::perbaikan2::to_fbx_ascii_animated(&st.scene))
                    .map_err(|e| format!("baris {}: gagal tulis {}: {}",
                                         line, path, e))?;
                st.log.push(format!(
                    "exportfbx {} objek (ASCII + animasi/kamera) -> {}",
                    st.scene.objects.len(), path));
            }
            Ok(())
        }
        other => Err(format!("baris {}: perintah '{}' tidak dikenal", line, other)),
    }
}
