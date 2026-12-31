//! Tes perbaikan animasi: GLB parenting bersarang, kamera,
//! morph target shape key, skinning, IK dua tulang, boneloc.
//! JSON chunk GLB di-parse dengan parser mini di file ini dan
//! accessor dibaca langsung dari chunk BIN.
use sculpta_core::anim::{self, Bone, Ease, ShapeKeySet};
use sculpta_core::{export, run_script, Scene};
use std::collections::HashMap;

// ---------------------------------------------------------- JSON mini

#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter()
                .find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn arr(&self) -> &[Json] {
        match self { Json::Arr(a) => a, _ => &[] }
    }
    fn num(&self) -> f64 {
        match self { Json::Num(n) => *n, _ => f64::NAN }
    }
    fn string(&self) -> &str {
        match self { Json::Str(s) => s, _ => "" }
    }
    fn nums(&self) -> Vec<f64> {
        self.arr().iter().map(|v| v.num()).collect()
    }
}

struct Parser<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        while self.pos < self.src.len()
            && self.src[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }
    fn value(&mut self) -> Json {
        self.ws();
        match self.src[self.pos] {
            b'{' => {
                self.pos += 1;
                let mut pairs = Vec::new();
                loop {
                    self.ws();
                    if self.src[self.pos] == b'}' {
                        self.pos += 1;
                        break;
                    }
                    let key = match self.value() {
                        Json::Str(s) => s,
                        _ => panic!("kunci objek bukan string"),
                    };
                    self.ws();
                    assert_eq!(self.src[self.pos], b':');
                    self.pos += 1;
                    let val = self.value();
                    pairs.push((key, val));
                    self.ws();
                    if self.src[self.pos] == b',' { self.pos += 1; }
                }
                Json::Obj(pairs)
            }
            b'[' => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    if self.src[self.pos] == b']' {
                        self.pos += 1;
                        break;
                    }
                    items.push(self.value());
                    self.ws();
                    if self.src[self.pos] == b',' { self.pos += 1; }
                }
                Json::Arr(items)
            }
            b'"' => {
                self.pos += 1;
                let mut s = String::new();
                while self.src[self.pos] != b'"' {
                    if self.src[self.pos] == b'\\' {
                        self.pos += 1;
                        match self.src[self.pos] {
                            b'n' => s.push('\n'),
                            b't' => s.push('\t'),
                            b'r' => s.push('\r'),
                            b'u' => {
                                let hex = std::str::from_utf8(
                                    &self.src[self.pos + 1
                                               ..self.pos + 5])
                                    .unwrap();
                                let cp = u32::from_str_radix(hex, 16)
                                    .unwrap();
                                s.push(char::from_u32(cp)
                                       .unwrap_or('?'));
                                self.pos += 4;
                            }
                            c => s.push(c as char),
                        }
                    } else {
                        // Salin satu char UTF-8 utuh.
                        let rest = std::str::from_utf8(
                            &self.src[self.pos..]).unwrap();
                        let c = rest.chars().next().unwrap();
                        s.push(c);
                        self.pos += c.len_utf8() - 1;
                    }
                    self.pos += 1;
                }
                self.pos += 1;
                Json::Str(s)
            }
            b't' => { self.pos += 4; Json::Bool(true) }
            b'f' => { self.pos += 5; Json::Bool(false) }
            b'n' => { self.pos += 4; Json::Null }
            _ => {
                let start = self.pos;
                while self.pos < self.src.len()
                    && matches!(self.src[self.pos],
                                b'0'..=b'9' | b'-' | b'+' | b'.'
                                | b'e' | b'E') {
                    self.pos += 1;
                }
                Json::Num(std::str::from_utf8(
                    &self.src[start..self.pos]).unwrap()
                    .parse().unwrap())
            }
        }
    }
}

// ------------------------------------------------------------ GLB

struct Glb {
    root: Json,
    bin: Vec<u8>,
}

/// Parse + verifikasi struktur GLB (magic, versi, panjang total,
/// chunk JSON lalu BIN, panjang chunk konsisten).
fn parse_glb(data: &[u8]) -> Glb {
    assert_eq!(&data[0..4], b"glTF", "magic GLB");
    let version = u32::from_le_bytes(data[4..8].try_into().unwrap());
    assert_eq!(version, 2);
    let total = u32::from_le_bytes(data[8..12].try_into().unwrap())
        as usize;
    assert_eq!(total, data.len(), "panjang total GLB");
    let json_len = u32::from_le_bytes(data[12..16].try_into().unwrap())
        as usize;
    assert_eq!(&data[16..20], b"JSON");
    assert_eq!(json_len % 4, 0);
    let json_src = std::str::from_utf8(&data[20..20 + json_len])
        .unwrap();
    let mut parser = Parser { src: json_src.as_bytes(), pos: 0 };
    let root = parser.value();
    let bin_off = 20 + json_len;
    let bin_len = u32::from_le_bytes(
        data[bin_off..bin_off + 4].try_into().unwrap()) as usize;
    assert_eq!(&data[bin_off + 4..bin_off + 8], b"BIN\0");
    assert_eq!(bin_off + 8 + bin_len, data.len(),
               "chunk BIN menutup file persis");
    let bin = data[bin_off + 8..bin_off + 8 + bin_len].to_vec();
    // buffers[0].byteLength tidak melebihi chunk BIN (padding nol).
    let declared = root.get("buffers").unwrap().arr()[0]
        .get("byteLength").unwrap().num() as usize;
    assert!(declared <= bin_len && bin_len - declared < 4);
    Glb { root, bin }
}

impl Glb {
    fn nodes(&self) -> &[Json] {
        self.root.get("nodes").unwrap().arr()
    }
    fn node_by_name(&self, name: &str) -> (usize, &Json) {
        self.nodes().iter().enumerate()
            .find(|(_, n)| n.get("name").map(|v| v.string())
                  == Some(name))
            .unwrap_or_else(|| panic!("node '{}' tidak ada", name))
    }
    fn scene_roots(&self) -> Vec<usize> {
        self.root.get("scenes").unwrap().arr()[0]
            .get("nodes").unwrap().arr().iter()
            .map(|v| v.num() as usize).collect()
    }
    /// Baca accessor sebagai f64 datar (f32/u16/u32).
    fn accessor(&self, idx: usize) -> Vec<f64> {
        let acc = &self.root.get("accessors").unwrap().arr()[idx];
        let view = &self.root.get("bufferViews").unwrap().arr()
            [acc.get("bufferView").unwrap().num() as usize];
        let offset = view.get("byteOffset")
            .map(|v| v.num() as usize).unwrap_or(0);
        let count = acc.get("count").unwrap().num() as usize;
        let comp = acc.get("componentType").unwrap().num() as u32;
        let ncomp = match acc.get("type").unwrap().string() {
            "VEC2" => 2, "VEC3" => 3, "VEC4" => 4, "MAT4" => 16,
            _ => 1,
        };
        let size = match comp { 5126 | 5125 => 4, 5123 => 2,
                                _ => panic!("componentType {}", comp) };
        let mut out = Vec::with_capacity(count * ncomp);
        for i in 0..count * ncomp {
            let off = offset + i * size;
            let v = match comp {
                5126 => f32::from_le_bytes(
                    self.bin[off..off + 4].try_into().unwrap()) as f64,
                5125 => u32::from_le_bytes(
                    self.bin[off..off + 4].try_into().unwrap()) as f64,
                _ => u16::from_le_bytes(
                    self.bin[off..off + 2].try_into().unwrap()) as f64,
            };
            out.push(v);
        }
        out
    }
    /// Semua channel animasi: (node target, path, accessor output).
    fn channels(&self) -> Vec<(usize, String, usize)> {
        let Some(anims) = self.root.get("animations") else {
            return Vec::new();
        };
        let anim = &anims.arr()[0];
        let samplers = anim.get("samplers").unwrap().arr();
        anim.get("channels").unwrap().arr().iter().map(|ch| {
            let sampler = &samplers
                [ch.get("sampler").unwrap().num() as usize];
            let target = ch.get("target").unwrap();
            (target.get("node").unwrap().num() as usize,
             target.get("path").unwrap().string().to_string(),
             sampler.get("output").unwrap().num() as usize)
        }).collect()
    }
    fn channel_output(&self, node: usize, path: &str) -> Vec<f64> {
        let (_, _, acc) = self.channels().into_iter()
            .find(|(n, p, _)| *n == node && p == path)
            .unwrap_or_else(|| panic!(
                "channel {} node {} tidak ada", path, node));
        self.accessor(acc)
    }
}

fn approx(a: f64, b: f64, eps: f64) -> bool { (a - b).abs() < eps }

fn approx3(a: &[f64], b: [f64; 3], eps: f64) -> bool {
    a.len() >= 3 && (0..3).all(|k| approx(a[k], b[k], eps))
}

// ------------------------------------------------------------- tes GLB

#[test]
fn glb_parenting_node_bersarang_posisi_rest_sama() {
    let r = run_script(
        "box induk 2 2 2 at 0 0 1\nbox anak 1 1 1 at 3 0 1\n\
         parent anak induk\nanim range 1 11 fps 24\n\
         keyframe induk 1 loc 0 0 0\nkeyframe induk 11 loc 10 0 0\n")
        .unwrap();
    let glb = parse_glb(&export::to_glb(&r.scene));
    let (induk_i, induk) = glb.node_by_name("induk");
    let (anak_i, anak) = glb.node_by_name("anak");
    // Anak bersarang di bawah induk, bukan root scene.
    let kids: Vec<usize> = induk.get("children").unwrap().arr()
        .iter().map(|v| v.num() as usize).collect();
    assert_eq!(kids, vec![anak_i]);
    assert!(glb.scene_roots().contains(&induk_i));
    assert!(!glb.scene_roots().contains(&anak_i));
    // Translation lokal: induk pivot (0,0,1)->glTF (0,1,0);
    // anak relatif induk (3,0,0)->glTF (3,0,0).
    assert!(approx3(&induk.get("translation").unwrap().nums(),
                    [0.0, 1.0, 0.0], 1e-6));
    assert!(approx3(&anak.get("translation").unwrap().nums(),
                    [3.0, 0.0, 0.0], 1e-6));
    // Posisi dunia rest anak: induk+anak+centroid geometri anak
    // = pivot anak dunia (3,0,1) -> glTF (3,1,0).
    let mesh_i = anak.get("mesh").unwrap().num() as usize;
    let prim = &glb.root.get("meshes").unwrap().arr()[mesh_i]
        .get("primitives").unwrap().arr()[0];
    let pos_acc = prim.get("attributes").unwrap()
        .get("POSITION").unwrap().num() as usize;
    let pos = glb.accessor(pos_acc);
    let mut centroid = [0.0; 3];
    for c in pos.chunks_exact(3) {
        for k in 0..3 { centroid[k] += c[k]; }
    }
    let n = (pos.len() / 3) as f64;
    let world = [
        induk.get("translation").unwrap().nums()[0]
            + anak.get("translation").unwrap().nums()[0]
            + centroid[0] / n,
        induk.get("translation").unwrap().nums()[1]
            + anak.get("translation").unwrap().nums()[1]
            + centroid[1] / n,
        induk.get("translation").unwrap().nums()[2]
            + anak.get("translation").unwrap().nums()[2]
            + centroid[2] / n,
    ];
    assert!(approx3(&world, [3.0, 1.0, 0.0], 1e-5),
            "dunia rest anak {:?}", world);
    // Animasi induk tetap ada (anak ikut lewat hierarki).
    let out = glb.channel_output(induk_i, "translation");
    assert!(approx3(&out[out.len() - 3..], [10.0, 1.0, 0.0], 1e-5));
}

#[test]
fn glb_kamera_node_cameras_dan_animasi() {
    let mut r = run_script("box a 1 1 1 at 0 0 0.5\n").unwrap();
    r.scene.camera.position = [0.0, -10.0, 2.0];
    r.scene.camera.target = [0.0, 0.0, 1.0];
    r.scene.camera.fov_deg = 50.0;
    let anim = &mut r.scene.anim;
    anim.frame_start = 1.0;
    anim.frame_end = 11.0;
    anim.set_key("camera", "loc", 1.0, vec![0.0, -10.0, 2.0],
                 Ease::Linear);
    anim.set_key("camera", "loc", 11.0, vec![10.0, 0.0, 2.0],
                 Ease::Linear);
    anim.set_key("camera", "look", 1.0, vec![0.0, 0.0, 1.0],
                 Ease::Linear);
    anim.set_key("camera", "look", 11.0, vec![0.0, 0.0, 1.0],
                 Ease::Linear);
    let glb = parse_glb(&export::to_glb(&r.scene));
    // cameras[] perspektif: yfov = 50 derajat dalam radian.
    let cams = glb.root.get("cameras").unwrap().arr();
    assert_eq!(cams.len(), 1);
    assert_eq!(cams[0].get("type").unwrap().string(), "perspective");
    let persp = cams[0].get("perspective").unwrap();
    assert!(approx(persp.get("yfov").unwrap().num(),
                   50f64.to_radians(), 1e-5));
    assert!(approx(persp.get("aspectRatio").unwrap().num(),
                   16.0 / 9.0, 1e-5));
    assert!(persp.get("znear").unwrap().num() > 0.0);
    assert!(persp.get("zfar").unwrap().num()
            > persp.get("znear").unwrap().num());
    // Node kamera menunjuk cameras[0], root scene, pose frame awal
    // (0,-10,2) -> glTF (0,2,10).
    let (cam_i, cam) = glb.node_by_name("camera");
    assert_eq!(cam.get("camera").unwrap().num() as usize, 0);
    assert!(glb.scene_roots().contains(&cam_i));
    assert!(approx3(&cam.get("translation").unwrap().nums(),
                    [0.0, 2.0, 10.0], 1e-6));
    let q = cam.get("rotation").unwrap().nums();
    assert_eq!(q.len(), 4);
    assert!(approx(q.iter().map(|x| x * x).sum::<f64>(), 1.0, 1e-5),
            "quaternion kamera satuan {:?}", q);
    // Channel translation+rotation kamera dibake per frame.
    let tout = glb.channel_output(cam_i, "translation");
    assert_eq!(tout.len(), 11 * 3);
    assert!(approx3(&tout[0..3], [0.0, 2.0, 10.0], 1e-5));
    assert!(approx3(&tout[tout.len() - 3..], [10.0, 2.0, 0.0], 1e-5));
    let rout = glb.channel_output(cam_i, "rotation");
    assert_eq!(rout.len(), 11 * 4);
    for quat in rout.chunks_exact(4) {
        assert!(approx(quat.iter().map(|x| x * x).sum::<f64>(),
                       1.0, 1e-5));
    }
    // Orientasi berubah selama orbit (quaternion awal != akhir).
    assert!(rout[0..4] != rout[rout.len() - 4..]);
    // Tanpa track apa pun: kamera tetap ada, animations tidak.
    let r2 = run_script("box a 1 1 1\n").unwrap();
    let glb2 = parse_glb(&export::to_glb(&r2.scene));
    assert!(glb2.root.get("cameras").is_some());
    assert!(glb2.root.get("animations").is_none());
    assert!(glb2.channels().is_empty());
}

#[test]
fn glb_shapekey_morph_target_weights_dan_channel() {
    let mut r = run_script("box kotak 2 2 2 at 0 0 1\n").unwrap();
    let basis = r.scene.objects[0].mesh.vertices.clone();
    let gepeng: Vec<[f64; 3]> = basis.iter()
        .map(|v| [v[0], v[1], v[2] * 0.25]).collect();
    r.scene.anim.shape_keys.push(ShapeKeySet {
        object: "kotak".to_string(),
        basis,
        keys: vec![("gepeng".to_string(), gepeng)],
        values: vec![("gepeng".to_string(), 0.25)],
    });
    r.scene.anim.frame_start = 1.0;
    r.scene.anim.frame_end = 11.0;
    // Tanpa track: weights awal = nilai statis 0.25.
    let glb = parse_glb(&export::to_glb(&r.scene));
    let mesh = &glb.root.get("meshes").unwrap().arr()[0];
    assert!(approx(mesh.get("weights").unwrap().arr()[0].num(),
                   0.25, 1e-6));
    assert_eq!(mesh.get("extras").unwrap().get("targetNames")
               .unwrap().arr()[0].string(), "gepeng");
    let prim = &mesh.get("primitives").unwrap().arr()[0];
    let targets = prim.get("targets").unwrap().arr();
    assert_eq!(targets.len(), 1);
    let delta_acc = targets[0].get("POSITION").unwrap().num()
        as usize;
    let delta = glb.accessor(delta_acc);
    let pos_acc = prim.get("attributes").unwrap()
        .get("POSITION").unwrap().num() as usize;
    assert_eq!(delta.len(), glb.accessor(pos_acc).len());
    // Delta terbesar: vertex atas z=2 -> 0.5, delta z=-1.5,
    // di glTF sumbu Y. Vertex bawah z=0 delta 0.
    let min_y = delta.chunks_exact(3).map(|c| c[1])
        .fold(f64::MAX, f64::min);
    let max_y = delta.chunks_exact(3).map(|c| c[1])
        .fold(f64::MIN, f64::max);
    assert!(approx(min_y, -1.5, 1e-6), "delta min_y {}", min_y);
    assert!(approx(max_y, 0.0, 1e-6), "delta max_y {}", max_y);
    // Accessor morph POSITION punya min/max.
    let acc_json = &glb.root.get("accessors").unwrap().arr()[delta_acc];
    assert!(acc_json.get("min").is_some()
            && acc_json.get("max").is_some());
    // Dengan track shapekey: channel weights dibake 0 -> 1.
    r.scene.anim.set_key("kotak", "shapekey:gepeng", 1.0,
                         vec![0.0], Ease::Linear);
    r.scene.anim.set_key("kotak", "shapekey:gepeng", 11.0,
                         vec![1.0], Ease::Linear);
    let glb = parse_glb(&export::to_glb(&r.scene));
    let (kotak_i, _) = glb.node_by_name("kotak");
    let wout = glb.channel_output(kotak_i, "weights");
    assert_eq!(wout.len(), 11);
    assert!(approx(wout[0], 0.0, 1e-6));
    assert!(approx(wout[5], 0.5, 1e-6));
    assert!(approx(wout[10], 1.0, 1e-6));
    // weights awal mengikuti frame awal track (0), bukan statis.
    let mesh = &glb.root.get("meshes").unwrap().arr()[0];
    assert!(approx(mesh.get("weights").unwrap().arr()[0].num(),
                   0.0, 1e-6));
}

#[test]
fn glb_skinning_skins_joints_atribut_dan_animasi_tulang() {
    let mut r = run_script("box lengan 0.6 0.6 4 at 0 0 2\n").unwrap();
    let anim = &mut r.scene.anim;
    anim.bones.push(Bone { name: "bahu".into(), head: [0.0, 0.0, 0.0],
                           tail: [0.0, 0.0, 2.0], parent: None });
    anim.bones.push(Bone { name: "siku".into(), head: [0.0, 0.0, 2.0],
                           tail: [0.0, 0.0, 4.0],
                           parent: Some("bahu".into()) });
    // Vertex atas bobot penuh siku; vertex bawah tanpa bobot
    // (sisa bobot -> joint dummy rest).
    let weights: Vec<f64> = r.scene.objects[0].mesh.vertices.iter()
        .map(|v| if v[2] > 2.0 { 1.0 } else { 0.0 }).collect();
    anim.weights.push(("lengan".into(), "siku".into(), weights));
    anim.frame_start = 1.0;
    anim.frame_end = 11.0;
    anim.set_key("bone:bahu", "rot", 1.0, vec![0.0, 0.0, 0.0],
                 Ease::Linear);
    anim.set_key("bone:bahu", "rot", 11.0, vec![90.0, 0.0, 0.0],
                 Ease::Linear);
    anim.set_key("bone:siku", "boneloc", 1.0, vec![0.0, 0.0, 0.0],
                 Ease::Linear);
    anim.set_key("bone:siku", "boneloc", 11.0, vec![0.5, 0.0, 0.0],
                 Ease::Linear);
    let glb = parse_glb(&export::to_glb(&r.scene));
    let (bahu_i, bahu) = glb.node_by_name("bahu");
    let (siku_i, siku) = glb.node_by_name("siku");
    let (dummy_i, _) = glb.node_by_name("sculpta-rest");
    // Hierarki joint: siku anak bahu; bahu + dummy root scene.
    let kids: Vec<usize> = bahu.get("children").unwrap().arr()
        .iter().map(|v| v.num() as usize).collect();
    assert_eq!(kids, vec![siku_i]);
    assert!(glb.scene_roots().contains(&bahu_i));
    assert!(glb.scene_roots().contains(&dummy_i));
    // Translation lokal joint: bahu head (0,0,0); siku head relatif
    // bahu (0,0,2) -> glTF (0,2,0).
    assert!(approx3(&bahu.get("translation").unwrap().nums(),
                    [0.0, 0.0, 0.0], 1e-6));
    assert!(approx3(&siku.get("translation").unwrap().nums(),
                    [0.0, 2.0, 0.0], 1e-6));
    // skins[0]: joints memuat ketiga node, IBM MAT4 per joint.
    let skins = glb.root.get("skins").unwrap().arr();
    assert_eq!(skins.len(), 1);
    let joints: Vec<usize> = skins[0].get("joints").unwrap().arr()
        .iter().map(|v| v.num() as usize).collect();
    assert_eq!(joints, vec![bahu_i, siku_i, dummy_i]);
    assert_eq!(skins[0].get("skeleton").unwrap().num() as usize,
               bahu_i);
    let ibm_acc = skins[0].get("inverseBindMatrices").unwrap().num()
        as usize;
    let ibm_json = &glb.root.get("accessors").unwrap().arr()[ibm_acc];
    assert_eq!(ibm_json.get("type").unwrap().string(), "MAT4");
    assert_eq!(ibm_json.get("count").unwrap().num() as usize, 3);
    let ibm = glb.accessor(ibm_acc);
    // IBM siku: translasi -head glTF = (0,-2,0) di elemen 12..14.
    assert!(approx3(&ibm[16 + 12..16 + 15], [0.0, -2.0, 0.0], 1e-6));
    // IBM dummy identitas.
    assert!(approx3(&ibm[32 + 12..32 + 15], [0.0, 0.0, 0.0], 1e-6));
    // Node mesh ber-skin menunjuk skins[0], tanpa translation.
    let (_, lengan) = glb.node_by_name("lengan");
    assert_eq!(lengan.get("skin").unwrap().num() as usize, 0);
    assert!(lengan.get("translation").is_none());
    // Atribut JOINTS_0/WEIGHTS_0: ada vertex joint siku (indeks
    // skin 1) bobot 1, dan vertex dummy (indeks 2) bobot 1.
    let prim = &glb.root.get("meshes").unwrap().arr()[0]
        .get("primitives").unwrap().arr()[0];
    let attrs = prim.get("attributes").unwrap();
    let j_acc = attrs.get("JOINTS_0").unwrap().num() as usize;
    let w_acc = attrs.get("WEIGHTS_0").unwrap().num() as usize;
    let j_json = &glb.root.get("accessors").unwrap().arr()[j_acc];
    assert_eq!(j_json.get("componentType").unwrap().num() as u32,
               5123);
    assert_eq!(j_json.get("type").unwrap().string(), "VEC4");
    let js = glb.accessor(j_acc);
    let ws = glb.accessor(w_acc);
    assert_eq!(js.len(), ws.len());
    let mut ada_siku = false;
    let mut ada_dummy = false;
    for (j4, w4) in js.chunks_exact(4).zip(ws.chunks_exact(4)) {
        assert!(approx(w4.iter().sum::<f64>(), 1.0, 1e-5),
                "bobot ternormalisasi {:?}", w4);
        if j4[0] == 1.0 && approx(w4[0], 1.0, 1e-6) {
            ada_siku = true;
        }
        if j4[0] == 2.0 && approx(w4[0], 1.0, 1e-6) {
            ada_dummy = true;
        }
    }
    assert!(ada_siku && ada_dummy);
    // Animasi tulang: rotation bahu + translation siku (boneloc).
    let rout = glb.channel_output(bahu_i, "rotation");
    assert_eq!(rout.len(), 11 * 4);
    assert!(approx3(&rout[0..3], [0.0, 0.0, 0.0], 1e-6));
    assert!(approx(rout[3], 1.0, 1e-6));
    let last_q = &rout[rout.len() - 4..];
    assert!(approx(last_q.iter().map(|x| x * x).sum::<f64>(),
                   1.0, 1e-5));
    assert!(last_q[0].abs() > 0.1, "rotasi akhir bukan identitas");
    let tout = glb.channel_output(siku_i, "translation");
    assert!(approx3(&tout[0..3], [0.0, 2.0, 0.0], 1e-5));
    // boneloc akhir (0.5,0,0): lokal siku (0.5,0,2) -> glTF
    // (0.5,2,0).
    assert!(approx3(&tout[tout.len() - 3..], [0.5, 2.0, 0.0], 1e-5));
}

// -------------------------------------------------------- tes rigging

/// Rantai dua tulang tegak: bahu (0,0,0)->(0,0,2),
/// siku (0,0,2)->(0,0,4).
fn rantai_dua_tulang() -> Scene {
    let mut scene = Scene::default();
    scene.anim.bones.push(Bone {
        name: "bahu".into(), head: [0.0, 0.0, 0.0],
        tail: [0.0, 0.0, 2.0], parent: None });
    scene.anim.bones.push(Bone {
        name: "siku".into(), head: [0.0, 0.0, 2.0],
        tail: [0.0, 0.0, 4.0], parent: Some("bahu".into()) });
    scene
}

/// Pasang hasil IK sebagai keyframe rot lalu hitung posisi ujung
/// (tail siku) dan sendi (head siku) dari matriks pose.
fn pose_ik(scene: &mut Scene, rots: &HashMap<String, [f64; 3]>)
    -> ([f64; 3], [f64; 3]) {
    for (name, rot) in rots {
        scene.anim.set_key(&format!("bone:{}", name), "rot", 1.0,
                           rot.to_vec(), Ease::Linear);
    }
    let mats = anim::bone_matrices(&scene.anim, 1.0);
    let ujung = anim::mat_apply(&mats["siku"], [0.0, 0.0, 4.0]);
    let sendi = anim::mat_apply(&mats["siku"], [0.0, 0.0, 2.0]);
    (ujung, sendi)
}

#[test]
fn ik_dua_tulang_target_tercapai() {
    for (target, pole) in [
        ([2.0, 0.0, 2.0], Some([5.0, 0.0, 2.0])),
        ([0.0, 3.0, 1.0], Some([0.0, 0.0, 5.0])),
        ([1.5, -2.0, 0.5], None),
        ([0.0, 0.0, 4.0], None),   // lurus ke atas (rest)
        ([-3.0, 0.0, -1.0], Some([-5.0, 0.0, 3.0])),
    ] {
        let mut scene = rantai_dua_tulang();
        let rots = anim::solve_two_bone_ik(
            &scene.anim, "bahu", "siku", target, pole).unwrap();
        assert_eq!(rots.len(), 2);
        assert!(rots.contains_key("bahu") && rots.contains_key("siku"));
        let (ujung, _) = pose_ik(&mut scene, &rots);
        assert!(approx3(&ujung, target, 1e-6),
                "target {:?} tercapai {:?} (pole {:?})",
                target, ujung, pole);
    }
    // Pole menentukan sisi tekukan: pole +X -> sendi x positif.
    let mut scene = rantai_dua_tulang();
    let rots = anim::solve_two_bone_ik(
        &scene.anim, "bahu", "siku", [0.0, 0.0, 2.0],
        Some([5.0, 0.0, 2.0])).unwrap();
    let (ujung, sendi) = pose_ik(&mut scene, &rots);
    assert!(approx3(&ujung, [0.0, 0.0, 2.0], 1e-6));
    assert!(sendi[0] > 1.0, "sendi ke sisi pole: {:?}", sendi);
    // Pole berlawanan membalik sisi tekukan.
    let mut scene = rantai_dua_tulang();
    let rots = anim::solve_two_bone_ik(
        &scene.anim, "bahu", "siku", [0.0, 0.0, 2.0],
        Some([-5.0, 0.0, 2.0])).unwrap();
    let (_, sendi) = pose_ik(&mut scene, &rots);
    assert!(sendi[0] < -1.0, "sendi ke sisi pole: {:?}", sendi);
}

#[test]
fn ik_target_luar_jangkauan_ter_clamp_lurus() {
    let mut scene = rantai_dua_tulang();
    // Target 10 satuan, jangkauan total 4: rantai lurus ke target.
    let rots = anim::solve_two_bone_ik(
        &scene.anim, "bahu", "siku", [10.0, 0.0, 0.0], None).unwrap();
    let (ujung, sendi) = pose_ik(&mut scene, &rots);
    assert!(approx3(&ujung, [4.0, 0.0, 0.0], 1e-6),
            "ujung ter-clamp {:?}", ujung);
    assert!(approx3(&sendi, [2.0, 0.0, 0.0], 1e-6),
            "rantai lurus, sendi {:?}", sendi);
    // Arah miring di luar jangkauan: ujung sejauh 4 ke arah target.
    let mut scene = rantai_dua_tulang();
    let rots = anim::solve_two_bone_ik(
        &scene.anim, "bahu", "siku", [6.0, 8.0, 0.0],
        Some([0.0, 0.0, 5.0])).unwrap();
    let (ujung, _) = pose_ik(&mut scene, &rots);
    assert!(approx3(&ujung, [2.4, 3.2, 0.0], 1e-6),
            "ujung ter-clamp miring {:?}", ujung);
    // Error: tulang tidak ada / bukan anak langsung.
    let scene = rantai_dua_tulang();
    assert!(anim::solve_two_bone_ik(
        &scene.anim, "bahu", "tidakada", [0.0; 3], None).is_err());
    assert!(anim::solve_two_bone_ik(
        &scene.anim, "siku", "bahu", [0.0; 3], None).is_err());
}

#[test]
fn boneloc_menggeser_origin_tulang_dan_anak() {
    let mut scene = rantai_dua_tulang();
    // Geser origin bahu +X 1 pada frame 11.
    scene.anim.set_key("bone:bahu", "boneloc", 1.0,
                       vec![0.0, 0.0, 0.0], Ease::Linear);
    scene.anim.set_key("bone:bahu", "boneloc", 11.0,
                       vec![1.0, 0.0, 0.0], Ease::Linear);
    // Frame 1 rest persis.
    let mats = anim::bone_matrices(&scene.anim, 1.0);
    assert!(approx3(&anim::mat_apply(&mats["bahu"], [0.0, 0.0, 0.0]),
                    [0.0, 0.0, 0.0], 1e-9));
    // Frame 11: head bahu dan seluruh siku bergeser +X 1.
    let mats = anim::bone_matrices(&scene.anim, 11.0);
    assert!(approx3(&anim::mat_apply(&mats["bahu"], [0.0, 0.0, 0.0]),
                    [1.0, 0.0, 0.0], 1e-9));
    assert!(approx3(&anim::mat_apply(&mats["siku"], [0.0, 0.0, 2.0]),
                    [1.0, 0.0, 2.0], 1e-9));
    assert!(approx3(&anim::mat_apply(&mats["siku"], [0.0, 0.0, 4.0]),
                    [1.0, 0.0, 4.0], 1e-9));
    // Tengah frame: geser setengah (interpolasi track).
    let mats = anim::bone_matrices(&scene.anim, 6.0);
    assert!(approx3(&anim::mat_apply(&mats["bahu"], [0.0, 0.0, 0.0]),
                    [0.5, 0.0, 0.0], 1e-9));
    // boneloc siku saja: hanya siku yang bergeser, bahu tetap.
    let mut scene = rantai_dua_tulang();
    scene.anim.set_key("bone:siku", "boneloc", 1.0,
                       vec![0.0, 2.0, 0.0], Ease::Linear);
    let mats = anim::bone_matrices(&scene.anim, 1.0);
    assert!(approx3(&anim::mat_apply(&mats["bahu"], [0.0, 0.0, 2.0]),
                    [0.0, 0.0, 2.0], 1e-9));
    assert!(approx3(&anim::mat_apply(&mats["siku"], [0.0, 0.0, 2.0]),
                    [0.0, 2.0, 2.0], 1e-9));
    // evaluate ikut menghormati boneloc lewat skinning.
    let mut r = run_script(
        "box balok 1 1 4 at 0 0 2\nbone pangkal 0 0 0 0 0 2\n\
         weight balok pangkal all 1\n").unwrap();
    r.scene.anim.set_key("bone:pangkal", "boneloc", 1.0,
                         vec![3.0, 0.0, 0.0], Ease::Linear);
    let ev = anim::evaluate(&r.scene, 1.0);
    let c = ev.get("balok").unwrap().mesh.centroid();
    assert!(approx(c[0], 3.0, 1e-9), "centroid geser boneloc {}", c[0]);
}
