//! Exporter OBJ(+MTL), STL binary, GLB (glTF binary). Ditulis dari nol.
//! GLB membawa animasi objek (translation/rotation/scale dibake per
//! frame dari track keyframe, easing ikut terbawa), hierarki
//! parenting sebagai node bersarang, kamera (node + `cameras[]` +
//! animasi translation/rotation), shape key sebagai morph target
//! (+ animasi `weights`), dan skinning (`skins[]`, joint hierarki,
//! `JOINTS_0`/`WEIGHTS_0`, animasi rotasi/translasi tulang).
use crate::anim;
use crate::mesh::*;
use std::fmt::Write as _;

pub fn to_obj(scene: &Scene, mtl_name: &str) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# sculpta replika - OBJ export");
    if !mtl_name.is_empty() { let _ = writeln!(s, "mtllib {}", mtl_name); }
    // Indeks OBJ terpisah per jenis atribut (v, vt, vn).
    let (mut base, mut vt_base, mut vn_base) = (1usize, 1usize, 1usize);
    for o in &scene.objects {
        let _ = writeln!(s, "o {}", o.name);
        for v in &o.mesh.vertices {
            let _ = writeln!(s, "v {:.6} {:.6} {:.6}", v[0], v[1], v[2]);
        }
        // UV per-corner (seam): vt ditulis per corner face;
        // tanpa face_uvs, vt per-vertex seperti lama.
        let corner_uv = o.mesh.has_face_uvs();
        let has_uv = corner_uv
            || (o.mesh.uvs.len() == o.mesh.vertices.len()
                && !o.mesh.uvs.is_empty());
        if corner_uv {
            for fu in &o.mesh.face_uvs {
                for uv in fu {
                    let _ = writeln!(s, "vt {:.6} {:.6}", uv[0], uv[1]);
                }
            }
        } else if has_uv {
            for uv in &o.mesh.uvs {
                let _ = writeln!(s, "vt {:.6} {:.6}", uv[0], uv[1]);
            }
        }
        for f in &o.mesh.faces {
            let n = o.mesh.face_normal(*f);
            let _ = writeln!(s, "vn {:.6} {:.6} {:.6}", n[0], n[1], n[2]);
        }
        let _ = writeln!(s, "usemtl {}", o.name);
        let mut cur_group: Option<u32> = None;
        for (i, f) in o.mesh.faces.iter().enumerate() {
            let g = o.mesh.face_group[i];
            if cur_group != Some(g) {
                let _ = writeln!(s, "g {}", o.mesh.groups[g as usize]);
                cur_group = Some(g);
            }
            let ni = vn_base + i;
            if corner_uv {
                let vt = vt_base + i * 3;
                let _ = writeln!(s, "f {}/{}/{} {}/{}/{} {}/{}/{}",
                    base + f[0] as usize, vt, ni,
                    base + f[1] as usize, vt + 1, ni,
                    base + f[2] as usize, vt + 2, ni);
            } else if has_uv {
                let _ = writeln!(s, "f {}/{}/{} {}/{}/{} {}/{}/{}",
                    base + f[0] as usize, vt_base + f[0] as usize, ni,
                    base + f[1] as usize, vt_base + f[1] as usize, ni,
                    base + f[2] as usize, vt_base + f[2] as usize, ni);
            } else {
                let _ = writeln!(s, "f {}//{} {}//{} {}//{}",
                    base + f[0] as usize, ni,
                    base + f[1] as usize, ni,
                    base + f[2] as usize, ni);
            }
        }
        base += o.mesh.vertices.len();
        if corner_uv { vt_base += o.mesh.faces.len() * 3; }
        else if has_uv { vt_base += o.mesh.vertices.len(); }
        vn_base += o.mesh.faces.len();
    }
    s
}

pub fn to_mtl(scene: &Scene) -> String {
    let mut s = String::new();
    for o in &scene.objects {
        let _ = writeln!(s, "newmtl {}", o.name);
        let _ = writeln!(s, "Kd {:.4} {:.4} {:.4}", o.color[0], o.color[1], o.color[2]);
        // Ekstensi PBR MTL (Pr roughness, Pm metallic) + emisi Ke.
        let _ = writeln!(s, "Pr {:.4}\nPm {:.4}", o.roughness, o.metallic);
        let _ = writeln!(s, "Ke {:.4} {:.4} {:.4}",
                         o.emission[0], o.emission[1], o.emission[2]);
        let _ = writeln!(s, "Ka 0.1 0.1 0.1\nKs 0.2 0.2 0.2\nNs 50\n");
    }
    s
}

pub fn to_stl_binary(scene: &Scene) -> Vec<u8> {
    let total: usize = scene.objects.iter().map(|o| o.mesh.faces.len()).sum();
    let mut out = Vec::with_capacity(84 + total * 50);
    let mut header = [0u8; 80];
    let label = b"sculpta replika STL";
    header[..label.len()].copy_from_slice(label);
    out.extend_from_slice(&header);
    out.extend_from_slice(&(total as u32).to_le_bytes());
    for o in &scene.objects {
        for f in &o.mesh.faces {
            let n = o.mesh.face_normal(*f);
            for c in n { out.extend_from_slice(&(c as f32).to_le_bytes()); }
            for &vi in f {
                for c in o.mesh.vertices[vi as usize] {
                    out.extend_from_slice(&(c as f32).to_le_bytes());
                }
            }
            out.extend_from_slice(&0u16.to_le_bytes());
        }
    }
    out
}

/// Konversi titik/arah Z-up kita ke glTF Y-up: (x,y,z)->(x,z,-y).
fn to_gltf(v: V3) -> [f64; 3] { [v[0], v[2], -v[1]] }

/// Escape string untuk JSON (nama objek/tulang/shape key).
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// Pembangun chunk BIN + daftar bufferView/accessor GLB.
struct GlbBuilder {
    bin: Vec<u8>,
    views: Vec<String>,
    accessors: Vec<String>,
}

impl GlbBuilder {
    fn new() -> Self {
        GlbBuilder { bin: Vec::new(), views: vec![], accessors: vec![] }
    }
    /// Tambah data mentah sebagai bufferView (target 0 = tanpa target).
    fn push_view(&mut self, data: &[u8], target: u32) -> usize {
        while self.bin.len() % 4 != 0 { self.bin.push(0); }
        let offset = self.bin.len();
        self.bin.extend_from_slice(data);
        if target == 0 {
            self.views.push(format!(
                "{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{}}}",
                offset, data.len()));
        } else {
            self.views.push(format!(
                "{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{},\"target\":{}}}",
                offset, data.len(), target));
        }
        self.views.len() - 1
    }
    /// Tambah accessor; `minmax` wajib untuk POSITION (termasuk
    /// morph target) menurut spesifikasi glTF.
    fn push_accessor(&mut self, view: usize, component: u32,
                     count: usize, ty: &str,
                     minmax: Option<([f32; 3], [f32; 3])>) -> usize {
        let mm = match minmax {
            Some((lo, hi)) => format!(
                ",\"min\":[{},{},{}],\"max\":[{},{},{}]",
                lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]),
            None => String::new(),
        };
        self.accessors.push(format!(
            "{{\"bufferView\":{},\"componentType\":{},\"count\":{},\"type\":\"{}\"{}}}",
            view, component, count, ty, mm));
        self.accessors.len() - 1
    }
    /// Accessor f32 dari daftar nilai datar.
    fn f32_accessor(&mut self, vals: &[f32], ty: &str,
                    target: u32) -> usize {
        let ncomp = match ty { "VEC2" => 2, "VEC3" => 3,
                               "VEC4" => 4, "MAT4" => 16, _ => 1 };
        let mut data = Vec::with_capacity(vals.len() * 4);
        for v in vals { data.extend_from_slice(&v.to_le_bytes()); }
        let view = self.push_view(&data, target);
        self.push_accessor(view, 5126, vals.len() / ncomp, ty, None)
    }
}

/// Daftar sampler+channel animasi GLB yang sedang dibangun.
#[derive(Default)]
struct AnimBuilder {
    samplers: Vec<String>,
    channels: Vec<String>,
}

impl AnimBuilder {
    fn add(&mut self, time_acc: usize, out_acc: usize,
           node: usize, path: &str) {
        self.samplers.push(format!(
            "{{\"input\":{},\"output\":{},\"interpolation\":\"LINEAR\"}}",
            time_acc, out_acc));
        self.channels.push(format!(
            "{{\"sampler\":{},\"target\":{{\"node\":{},\"path\":\"{}\"}}}}",
            self.samplers.len() - 1, node, path));
    }
    /// Kanal KHR_animation_pointer (mis. yfov kamera yang tidak
    /// punya channel path standar glTF).
    fn add_pointer(&mut self, time_acc: usize, out_acc: usize,
                   pointer: &str) {
        self.samplers.push(format!(
            "{{\"input\":{},\"output\":{},\"interpolation\":\"LINEAR\"}}",
            time_acc, out_acc));
        self.channels.push(format!(
            "{{\"sampler\":{},\"target\":{{\"extensions\":             {{\"KHR_animation_pointer\":{{\"pointer\":\"{}\"}}}}}}}}",
            self.samplers.len() - 1, pointer));
    }
}

/// Tangent face (xyz + handedness w) dari posisi + UV segitiga;
/// tanpa UV/degenerat memakai tangen tegak lurus normal sembarang
/// yang stabil. Untuk atribut TANGENT + delta morph TANGENT.
fn face_tangent(p: [V3; 3], uv: Option<[[f64; 2]; 3]>) -> [f64; 4] {
    let n = norm(cross(sub(p[1], p[0]), sub(p[2], p[0])));
    if let Some(uv) = uv {
        let e1 = sub(p[1], p[0]);
        let e2 = sub(p[2], p[0]);
        let du1 = [uv[1][0] - uv[0][0], uv[1][1] - uv[0][1]];
        let du2 = [uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]];
        let det = du1[0] * du2[1] - du2[0] * du1[1];
        if det.abs() > 1e-12 {
            let t = scale(sub(scale(e1, du2[1]), scale(e2, du1[1])),
                          1.0 / det);
            let b = scale(sub(scale(e2, du1[0]), scale(e1, du2[0])),
                          1.0 / det);
            let t = norm(sub(t, scale(n, dot(n, t))));
            if len(t) > 0.5 {
                let w = if dot(cross(n, t), b) < 0.0 { -1.0 }
                        else { 1.0 };
                return [t[0], t[1], t[2], w];
            }
        }
    }
    let helper = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] }
                 else { [0.0, 1.0, 0.0] };
    let t = norm(cross(helper, n));
    [t[0], t[1], t[2], 1.0]
}

/// GLB (glTF 2.0 binary): node+mesh per objek, material PBR warna
/// dasar, normal flat per face, dan `COLOR_0` (VEC3 float) per
/// titik bila `vertex_colors` lengkap. Sumbu glTF Y-up: (x,y,z)->(x,z,-y).
///
/// Model transform: geometri objek (tidak ber-skin) disimpan relatif
/// pivot-nya (centroid basis shape key, atau centroid mesh), node
/// membawa translation pivot. Anak parenting bersarang di bawah node
/// induk dengan translation lokal = pivot anak - pivot induk,
/// sehingga posisi dunia rest persis sama dan animasi induk ikut
/// menggerakkan anak (semantik sama dengan `anim::evaluate`).
/// Objek ber-skin: geometri koordinat dunia rest + node identitas
/// di root scene. Pengecualian perbaikan3: bila tepat satu objek
/// ber-skin dan ia punya induk/transform sendiri/anak, dipakai
/// mode wrapper — geometri relatif pivot, node membawa transform
/// objek (bersarang di induk), joint root menjadi anak node itu
/// dan inverseBind digeser pivot, sehingga skin+parenting+
/// transform objek+anak terbawa persis semantik `anim::evaluate`
/// (transform node mesh ber-skin diabaikan spesifikasi untuk
/// mesh-nya, tetapi hierarki joint di bawahnya tetap berlaku).
/// Beberapa objek ber-skin berbagi satu skin tetap mode lama.
///
/// Kamera selalu diexport sebagai node + `cameras[0]` perspektif
/// (yfov dari fov derajat, aspectRatio 16/9 karena scene tidak
/// menyimpan aspek render); animasi fov ditulis sebagai kanal
/// ekstensi KHR_animation_pointer ke
/// `/cameras/0/perspective/yfov` (+ extras lama untuk pembaca
/// sendiri). Shape key menjadi morph target POSITION+NORMAL+
/// TANGENT delta + `mesh.weights` awal; atribut TANGENT (VEC4)
/// ditulis bila ada UV atau morph. Tulang menjadi joint
/// hierarki dalam satu `skins[0]` bersama.
pub fn to_glb(scene: &Scene) -> Vec<u8> {
    let a = &scene.anim;
    let n_obj = scene.objects.len();
    let camera_node = n_obj;
    let joint_node0 = n_obj + 1;

    // Shape key set valid per objek (basis sejajar vertex mesh).
    let shape_set: Vec<Option<&anim::ShapeKeySet>> =
        scene.objects.iter().map(|o| {
            a.shape_keys.iter().find(|s| s.object == o.name
                && s.basis.len() == o.mesh.vertices.len()
                && s.keys.iter().any(|(_, v)| v.len() == s.basis.len()))
        }).collect();
    // Pivot per objek (sama dengan evaluate).
    let pivots: Vec<V3> = scene.objects.iter().enumerate().map(|(i, o)| {
        match shape_set[i] {
            Some(set) if !set.basis.is_empty() => {
                let mut c = [0.0; 3];
                for v in &set.basis { c = add(c, *v); }
                scale(c, 1.0 / set.basis.len() as f64)
            }
            _ => o.mesh.centroid(),
        }
    }).collect();
    // Objek ber-skin: punya entri weight ke tulang yang ada.
    let bone_index = |name: &str| a.bones.iter().position(|b| b.name == name);
    let skinned: Vec<bool> = scene.objects.iter().map(|o| {
        a.weights.iter().any(|(obj, bone, _)| obj == &o.name
                             && bone_index(bone).is_some())
    }).collect();
    let any_skin = skinned.iter().any(|s| *s);
    // Mode wrapper skin+parenting (perbaikan3): objek ber-skin
    // yang punya induk valid / track transform sendiri / anak
    // parenting butuh wrapper. Tepat satu objek ber-skin ->
    // wrapper tunggal (skin bersama lama). Beberapa objek
    // ber-skin dan ada yang butuh wrapper -> mode per-objek
    // (perbaikan4): tiap objek ber-skin dapat skin sendiri
    // dengan salinan hierarki joint di bawah node wrapper-nya,
    // jadi parenting/transform tiap objek berlaku persis
    // semantik evaluate walau berbagi tulang yang sama; objek
    // dengan subset tulang beda mendapat skin beda (hanya
    // tulang terbobot + leluhurnya).
    let needs_wrapper: Vec<bool> = (0..n_obj).map(|i| {
        if !skinned[i] { return false; }
        let name = &scene.objects[i].name;
        let has_parent = a.parent_of(name)
            .map(|pn| pn != name
                && scene.objects.iter().any(|o| o.name == pn))
            .unwrap_or(false);
        let has_track = ["loc", "rot", "scale"].iter()
            .any(|ch| a.track(name, ch).is_some());
        let has_child = scene.objects.iter()
            .any(|o| a.parent_of(&o.name) == Some(name.as_str()));
        has_parent || has_track || has_child
    }).collect();
    let n_skinned = skinned.iter().filter(|x| **x).count();
    let per_object_skin = n_skinned > 1
        && needs_wrapper.iter().any(|x| *x);
    let skin_wrapper: Option<usize> = if !per_object_skin
        && n_skinned == 1 {
        (0..n_obj).find(|&i| needs_wrapper[i])
    } else { None };
    let is_wrapper: Vec<bool> = (0..n_obj).map(|i| {
        skin_wrapper == Some(i) || (per_object_skin && skinned[i])
    }).collect();
    // Skin per objek (mode per-objek): tulang terbobot + leluhur,
    // urutan tulang asal; dummy rest per objek bila ada vertex
    // total bobot < 1. Node joint dialokasikan berurutan.
    struct ObjSkin {
        skin_index: usize,
        bones: Vec<usize>,
        joint_nodes: Vec<usize>,
        dummy_node: Option<usize>,
    }
    let mut obj_skins: Vec<Option<ObjSkin>> =
        (0..n_obj).map(|_| None).collect();
    let mut next_joint_node = joint_node0;
    if per_object_skin {
        let mut skin_index = 0usize;
        for oi in 0..n_obj {
            if !skinned[oi] { continue; }
            let o = &scene.objects[oi];
            let mut include = vec![false; a.bones.len()];
            for (obj, bone, _) in &a.weights {
                if obj == &o.name {
                    if let Some(mut bi) = bone_index(bone) {
                        loop {
                            include[bi] = true;
                            match a.bones[bi].parent.as_deref()
                                .and_then(bone_index) {
                                Some(pi) if pi != bi => bi = pi,
                                _ => break,
                            }
                        }
                    }
                }
            }
            let bones: Vec<usize> = (0..a.bones.len())
                .filter(|&bi| include[bi]).collect();
            let joint_nodes: Vec<usize> = bones.iter().map(|_| {
                let n = next_joint_node;
                next_joint_node += 1;
                n
            }).collect();
            let need_dummy_obj =
                (0..o.mesh.vertices.len()).any(|vi| {
                    let total: f64 = a.weights.iter()
                        .filter(|(obj, bone, _)| obj == &o.name
                                && bone_index(bone).is_some())
                        .map(|(_, _, w)| w.get(vi).copied()
                             .unwrap_or(0.0).max(0.0))
                        .sum();
                    total < 1.0 - 1e-9
                });
            let dummy_node = if need_dummy_obj {
                let n = next_joint_node;
                next_joint_node += 1;
                Some(n)
            } else { None };
            obj_skins[oi] = Some(ObjSkin { skin_index, bones,
                                           joint_nodes, dummy_node });
            skin_index += 1;
        }
    }
    // Perlu joint dummy "rest" bila ada vertex ber-skin yang total
    // bobotnya < 1 (sisa bobot di evaluate tetap di rest pose;
    // dummy ber-inverseBind identitas meniru persis itu).
    let need_dummy = any_skin && scene.objects.iter().enumerate()
        .filter(|(i, _)| skinned[*i])
        .any(|(_, o)| (0..o.mesh.vertices.len()).any(|vi| {
            let total: f64 = a.weights.iter()
                .filter(|(obj, bone, _)| obj == &o.name
                        && bone_index(bone).is_some())
                .map(|(_, _, w)| w.get(vi).copied().unwrap_or(0.0)
                     .max(0.0))
                .sum();
            total < 1.0 - 1e-9
        }));
    let dummy_joint = if need_dummy { Some(a.bones.len()) } else { None };
    let n_joints = if per_object_skin {
        next_joint_node - joint_node0
    } else if any_skin {
        a.bones.len() + usize::from(need_dummy)
    } else { 0 };

    // Induk valid per objek: ada, bukan diri sendiri, bukan objek
    // ber-skin (anaknya tidak bisa bersarang di node identitas
    // skin), anaknya sendiri tidak ber-skin, dan tidak siklus.
    let parent_idx: Vec<Option<usize>> = (0..n_obj).map(|i| {
        if skinned[i] && !is_wrapper[i] { return None; }
        let pname = a.parent_of(&scene.objects[i].name)?;
        let pi = scene.objects.iter().position(|o| o.name == pname)?;
        if pi == i || (skinned[pi] && !is_wrapper[pi]) {
            return None;
        }
        // Tolak siklus: rantai induk tidak boleh kembali ke i.
        let mut cur = pi;
        for _ in 0..=n_obj {
            if cur == i { return None; }
            match a.parent_of(&scene.objects[cur].name)
                .and_then(|p| scene.objects.iter()
                          .position(|o| o.name == p)) {
                Some(next) => cur = next,
                None => break,
            }
        }
        if cur == i { return None; }
        Some(pi)
    }).collect();

    let mut b = GlbBuilder::new();
    let mut meshes: Vec<String> = Vec::new();
    let mut materials: Vec<String> = Vec::new();

    for (oi, o) in scene.objects.iter().enumerate() {
        // Vertex basis (shape key) atau mesh apa adanya.
        let basis: &[V3] = match shape_set[oi] {
            Some(set) => &set.basis,
            None => &o.mesh.vertices,
        };
        let has_uv = o.mesh.has_uvs();
        let has_color = o.mesh.vertex_colors.len()
            == o.mesh.vertices.len() && !o.mesh.vertex_colors.is_empty();
        // Pengaruh tulang per vertex (indeks joint dalam skin).
        let influences: Vec<Vec<(usize, f64)>> = if skinned[oi] {
            (0..o.mesh.vertices.len()).map(|vi| {
                let mut inf: Vec<(usize, f64)> = a.weights.iter()
                    .filter(|(obj, _, _)| obj == &o.name)
                    .filter_map(|(_, bone, w)| {
                        let w = w.get(vi).copied().unwrap_or(0.0);
                        if w > 0.0 {
                            bone_index(bone).map(|bi| (bi, w))
                        } else { None }
                    }).collect();
                inf.sort_by(|x, y| y.1.partial_cmp(&x.1)
                            .unwrap_or(std::cmp::Ordering::Equal));
                inf.truncate(4);
                inf
            }).collect()
        } else { Vec::new() };

        // Vertex diperluas per face (normal flat dari basis).
        let mut pos: Vec<f32> = Vec::new();
        let mut nor: Vec<f32> = Vec::new();
        let mut tex: Vec<f32> = Vec::new();
        let mut col: Vec<f32> = Vec::new();
        let mut joints: Vec<u16> = Vec::new();
        let mut weights: Vec<f32> = Vec::new();
        // Delta morph per shape key, sejajar urutan corner.
        let morph_keys: Vec<&(String, Vec<V3>)> = match shape_set[oi] {
            Some(set) => set.keys.iter()
                .filter(|(_, v)| v.len() == set.basis.len()).collect(),
            None => Vec::new(),
        };
        let mut morph: Vec<Vec<f32>> =
            morph_keys.iter().map(|_| Vec::new()).collect();
        let mut morph_nor: Vec<Vec<f32>> =
            morph_keys.iter().map(|_| Vec::new()).collect();
        let mut morph_tan: Vec<Vec<f32>> =
            morph_keys.iter().map(|_| Vec::new()).collect();
        let mut tan: Vec<f32> = Vec::new();
        let want_tangent = has_uv || !morph_keys.is_empty();
        let mut idx: Vec<u8> = Vec::new();
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let mut vi = 0u32;
        for (fi, f) in o.mesh.faces.iter().enumerate() {
            let (pa, pb, pc) = (basis[f[0] as usize],
                                basis[f[1] as usize],
                                basis[f[2] as usize]);
            let n = norm(cross(sub(pb, pa), sub(pc, pa)));
            let gn = to_gltf(n);
            // UV per-corner: vertex GLB memang diekspansi per
            // corner, jadi seam terbawa persis.
            let face_uv = o.mesh.face_corner_uvs(fi);
            let ft = face_tangent([pa, pb, pc], face_uv);
            let gt = to_gltf([ft[0], ft[1], ft[2]]);
            for (ci, &idx_v) in f.iter().enumerate() {
                let v = basis[idx_v as usize];
                // Ber-skin mode lama: dunia rest; wrapper/lain:
                // relatif pivot.
                let v = if skinned[oi] && !is_wrapper[oi] {
                    v
                } else { sub(v, pivots[oi]) };
                let gv = to_gltf(v);
                for k in 0..3 {
                    lo[k] = lo[k].min(gv[k] as f32);
                    hi[k] = hi[k].max(gv[k] as f32);
                    pos.push(gv[k] as f32);
                    nor.push(gn[k] as f32);
                }
                if let Some(fuv) = face_uv {
                    tex.push(fuv[ci][0] as f32);
                    tex.push(fuv[ci][1] as f32);
                }
                if has_color {
                    // Warna ikut vertex asal corner ini (split
                    // per-corner), dijepit ke rentang glTF 0..1.
                    for c in o.mesh.vertex_colors[idx_v as usize] {
                        col.push(c.clamp(0.0, 1.0) as f32);
                    }
                }
                if want_tangent {
                    tan.extend_from_slice(&[gt[0] as f32,
                        gt[1] as f32, gt[2] as f32, ft[3] as f32]);
                }
                for (mi, (_, kverts)) in morph_keys.iter().enumerate() {
                    let d = to_gltf(sub(kverts[idx_v as usize],
                                        basis[idx_v as usize]));
                    for k in 0..3 { morph[mi].push(d[k] as f32); }
                    // Delta NORMAL morph: normal face key - basis.
                    let kn = norm(cross(
                        sub(kverts[f[1] as usize], kverts[f[0] as usize]),
                        sub(kverts[f[2] as usize], kverts[f[0] as usize])));
                    let dn = to_gltf(sub(kn, n));
                    for k in 0..3 { morph_nor[mi].push(dn[k] as f32); }
                    // Delta TANGENT morph (VEC3): tangent face key
                    // (UV sama) - tangent basis.
                    let kt = face_tangent(
                        [kverts[f[0] as usize],
                         kverts[f[1] as usize],
                         kverts[f[2] as usize]], face_uv);
                    let dt = to_gltf(sub([kt[0], kt[1], kt[2]],
                                         [ft[0], ft[1], ft[2]]));
                    for k in 0..3 { morph_tan[mi].push(dt[k] as f32); }
                }
                if skinned[oi] {
                    let inf = &influences[idx_v as usize];
                    let total: f64 = inf.iter().map(|(_, w)| w).sum();
                    let mut js = [0u16; 4];
                    let mut ws = [0f32; 4];
                    // Slot joint dalam skin objek ini: mode
                    // per-objek memetakan tulang -> slot subset.
                    let slot_of = |bi: usize| -> u16 {
                        match &obj_skins[oi] {
                            Some(os) => os.bones.iter()
                                .position(|&b| b == bi)
                                .unwrap_or(0) as u16,
                            None => bi as u16,
                        }
                    };
                    let dummy_slot: Option<u16> = match &obj_skins[oi] {
                        Some(os) => os.dummy_node
                            .map(|_| os.bones.len() as u16),
                        None => dummy_joint.map(|dj| dj as u16),
                    };
                    if total >= 1.0 {
                        // evaluate menormalisasi total > 1.
                        for (slot, (bi, w)) in inf.iter().enumerate() {
                            js[slot] = slot_of(*bi);
                            ws[slot] = (w / total) as f32;
                        }
                    } else {
                        for (slot, (bi, w)) in inf.iter().enumerate() {
                            js[slot] = slot_of(*bi);
                            ws[slot] = *w as f32;
                        }
                        // Sisa bobot ke joint dummy rest.
                        if let Some(dj) = dummy_slot {
                            let slot = inf.len().min(3);
                            if inf.len() < 4 {
                                js[slot] = dj;
                                ws[slot] = (1.0 - total) as f32;
                            }
                        }
                    }
                    joints.extend_from_slice(&js);
                    weights.extend_from_slice(&ws);
                }
                idx.extend_from_slice(&vi.to_le_bytes());
                vi += 1;
            }
        }
        let count = vi as usize;
        if count == 0 { lo = [0.0; 3]; hi = [0.0; 3]; }
        let pv = b.push_view(
            &pos.iter().flat_map(|x| x.to_le_bytes())
                .collect::<Vec<u8>>(), 34962);
        let pos_acc = b.push_accessor(pv, 5126, count, "VEC3",
                                      Some((lo, hi)));
        let nor_acc = b.f32_accessor(&nor, "VEC3", 34962);
        let iv = b.push_view(&idx, 34963);
        let idx_acc = b.push_accessor(iv, 5125, count, "SCALAR", None);
        let mut attrs = format!("\"POSITION\":{},\"NORMAL\":{}",
                                pos_acc, nor_acc);
        if has_uv {
            let t = b.f32_accessor(&tex, "VEC2", 34962);
            let _ = write!(attrs, ",\"TEXCOORD_0\":{}", t);
        }
        if has_color {
            let t = b.f32_accessor(&col, "VEC3", 34962);
            let _ = write!(attrs, ",\"COLOR_0\":{}", t);
        }
        if want_tangent {
            let t = b.f32_accessor(&tan, "VEC4", 34962);
            let _ = write!(attrs, ",\"TANGENT\":{}", t);
        }
        if skinned[oi] {
            let jdata: Vec<u8> = joints.iter()
                .flat_map(|x| x.to_le_bytes()).collect();
            let jv = b.push_view(&jdata, 34962);
            let j_acc = b.push_accessor(jv, 5123, count, "VEC4", None);
            let w_acc = b.f32_accessor(&weights, "VEC4", 34962);
            let _ = write!(attrs, ",\"JOINTS_0\":{},\"WEIGHTS_0\":{}",
                           j_acc, w_acc);
        }
        // Morph target POSITION delta (+ min/max wajib).
        let mut targets = String::new();
        for (mi, delta) in morph.iter().enumerate() {
            let (mut dlo, mut dhi) = ([f32::INFINITY; 3],
                                      [f32::NEG_INFINITY; 3]);
            for c in delta.chunks_exact(3) {
                for k in 0..3 {
                    dlo[k] = dlo[k].min(c[k]);
                    dhi[k] = dhi[k].max(c[k]);
                }
            }
            if count == 0 { dlo = [0.0; 3]; dhi = [0.0; 3]; }
            let dv = b.push_view(
                &delta.iter().flat_map(|x| x.to_le_bytes())
                    .collect::<Vec<u8>>(), 34962);
            let d_acc = b.push_accessor(dv, 5126, count, "VEC3",
                                        Some((dlo, dhi)));
            let nd = &morph_nor[mi];
            let (mut nlo, mut nhi) = ([f32::INFINITY; 3],
                                      [f32::NEG_INFINITY; 3]);
            for c in nd.chunks_exact(3) {
                for k in 0..3 {
                    nlo[k] = nlo[k].min(c[k]);
                    nhi[k] = nhi[k].max(c[k]);
                }
            }
            if count == 0 { nlo = [0.0; 3]; nhi = [0.0; 3]; }
            let nv = b.push_view(
                &nd.iter().flat_map(|x| x.to_le_bytes())
                    .collect::<Vec<u8>>(), 34962);
            let n_acc = b.push_accessor(nv, 5126, count, "VEC3",
                                        Some((nlo, nhi)));
            let td = &morph_tan[mi];
            let (mut tlo, mut thi) = ([f32::INFINITY; 3],
                                      [f32::NEG_INFINITY; 3]);
            for c in td.chunks_exact(3) {
                for k in 0..3 {
                    tlo[k] = tlo[k].min(c[k]);
                    thi[k] = thi[k].max(c[k]);
                }
            }
            if count == 0 { tlo = [0.0; 3]; thi = [0.0; 3]; }
            let tv = b.push_view(
                &td.iter().flat_map(|x| x.to_le_bytes())
                    .collect::<Vec<u8>>(), 34962);
            let t_acc = b.push_accessor(tv, 5126, count, "VEC3",
                                        Some((tlo, thi)));
            if mi > 0 { targets.push(','); }
            let _ = write!(targets,
                           "{{\"POSITION\":{},\"NORMAL\":{},\"TANGENT\":{}}}",
                           d_acc, n_acc, t_acc);
        }
        let targets_json = if morph_keys.is_empty() { String::new() }
            else { format!(",\"targets\":[{}]", targets) };
        // Bobot awal morph: nilai track pada frame awal, atau nilai
        // statis shape key.
        let (weights_json, extras_json) = if morph_keys.is_empty() {
            (String::new(), String::new())
        } else {
            let set = shape_set[oi].unwrap();
            let vals: Vec<String> = morph_keys.iter().map(|(kname, _)| {
                let v = a.sample(&o.name,
                        &format!("shapekey:{}", kname), a.frame_start)
                    .and_then(|s| s.first().copied())
                    .unwrap_or_else(|| set.value_of(kname));
                format!("{:.6}", v)
            }).collect();
            let names: Vec<String> = morph_keys.iter()
                .map(|(kname, _)| format!("\"{}\"", json_escape(kname)))
                .collect();
            (format!(",\"weights\":[{}]", vals.join(",")),
             format!(",\"extras\":{{\"targetNames\":[{}]}}",
                     names.join(",")))
        };
        meshes.push(format!(
            "{{\"name\":\"{}\",\"primitives\":[{{\"attributes\":{{{}}},\"indices\":{},\"material\":{}{}}}]{}{}}}",
            json_escape(&o.name), attrs, idx_acc, oi,
            targets_json, weights_json, extras_json));
        let emissive = if o.emission.iter().any(|e| *e > 0.0) {
            format!(",\"emissiveFactor\":[{:.4},{:.4},{:.4}]",
                    o.emission[0], o.emission[1], o.emission[2])
        } else { String::new() };
        materials.push(format!(
            "{{\"name\":\"{}\",\"pbrMetallicRoughness\":{{\"baseColorFactor\":[{:.4},{:.4},{:.4},1.0],\"metallicFactor\":{:.4},\"roughnessFactor\":{:.4}}}{}}}",
            json_escape(&o.name), o.color[0], o.color[1], o.color[2],
            o.metallic, o.roughness, emissive));
    }

    // Skin bersama: inverseBindMatrices = translasi -head (global
    // rest joint = translasi head, karena translation lokal joint
    // = head - head induk meneleskop). Dummy: identitas.
    // Mode wrapper: geometri relatif pivot + joint di bawah node
    // objek, IBM = translasi (pivot - head), dummy = pivot.
    let skins_json = if per_object_skin {
        let mut skins: Vec<String> = Vec::new();
        for oi in 0..n_obj {
            let Some(os) = &obj_skins[oi] else { continue };
            let mut ibm: Vec<f32> = Vec::new();
            for &bi in &os.bones {
                let t = to_gltf(sub(pivots[oi], a.bones[bi].head));
                ibm.extend_from_slice(&[
                    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
                    0.0, 0.0, 1.0, 0.0,
                    t[0] as f32, t[1] as f32, t[2] as f32, 1.0]);
            }
            if os.dummy_node.is_some() {
                let t = to_gltf(pivots[oi]);
                ibm.extend_from_slice(&[
                    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
                    0.0, 0.0, 1.0, 0.0,
                    t[0] as f32, t[1] as f32, t[2] as f32, 1.0]);
            }
            let ibm_acc = b.f32_accessor(&ibm, "MAT4", 0);
            let mut joints: Vec<String> = os.joint_nodes.iter()
                .map(|n| n.to_string()).collect();
            if let Some(dn) = os.dummy_node {
                joints.push(dn.to_string());
            }
            let skeleton = os.bones.iter().position(|&bi| {
                a.bones[bi].parent.as_deref()
                    .and_then(bone_index)
                    .map(|pi| !os.bones.contains(&pi))
                    .unwrap_or(true)
            }).map(|slot| format!(",\"skeleton\":{}",
                                  os.joint_nodes[slot]))
                .unwrap_or_default();
            skins.push(format!(
                "{{\"name\":\"sculpta-skin-{}\",\"joints\":[{}],\"inverseBindMatrices\":{}{}}}",
                json_escape(&scene.objects[oi].name),
                joints.join(","), ibm_acc, skeleton));
        }
        format!(",\"skins\":[{}]", skins.join(","))
    } else if any_skin {
        let mut ibm: Vec<f32> = Vec::new();
        for bone in &a.bones {
            let t = match skin_wrapper {
                Some(wi) => to_gltf(sub(pivots[wi], bone.head)),
                None => to_gltf(scale(bone.head, -1.0)),
            };
            // Matriks kolom-mayor: translasi di elemen 12..14.
            ibm.extend_from_slice(&[
                1.0, 0.0, 0.0, 0.0,
                0.0, 1.0, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                t[0] as f32, t[1] as f32, t[2] as f32, 1.0]);
        }
        if need_dummy {
            let t = match skin_wrapper {
                Some(wi) => to_gltf(pivots[wi]),
                None => [0.0; 3],
            };
            ibm.extend_from_slice(&[
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                t[0] as f32, t[1] as f32, t[2] as f32, 1.0]);
        }
        let ibm_acc = b.f32_accessor(&ibm, "MAT4", 0);
        let joints: Vec<String> = (0..n_joints)
            .map(|j| (joint_node0 + j).to_string()).collect();
        let skeleton = a.bones.iter().position(|bone| {
            bone.parent.as_deref()
                .map(|p| bone_index(p).is_none()).unwrap_or(true)
        }).map(|j| format!(",\"skeleton\":{}", joint_node0 + j))
            .unwrap_or_default();
        format!(",\"skins\":[{{\"name\":\"sculpta-skin\",\"joints\":[{}],\"inverseBindMatrices\":{}{}}}]",
                joints.join(","), ibm_acc, skeleton)
    } else { String::new() };

    // ---- node: objek, lalu kamera, lalu joint tulang (+dummy).
    let total_nodes = joint_node0 + n_joints;
    let mut nodes: Vec<String> = vec![String::new(); total_nodes];
    let children_of = |parent: usize| -> Vec<usize> {
        (0..n_obj).filter(|&i| parent_idx[i] == Some(parent)).collect()
    };
    // Joint akar (+dummy) anak node wrapper tiap objek.
    let wrapper_joint_kids = |oi: usize| -> Vec<usize> {
        if let Some(os) = &obj_skins[oi] {
            let mut v: Vec<usize> = os.bones.iter().enumerate()
                .filter(|(_, &bi)| a.bones[bi].parent.as_deref()
                    .and_then(bone_index)
                    .map(|pi| !os.bones.contains(&pi))
                    .unwrap_or(true))
                .map(|(slot, _)| os.joint_nodes[slot]).collect();
            if let Some(dn) = os.dummy_node { v.push(dn); }
            v
        } else if skin_wrapper == Some(oi) {
            let mut v: Vec<usize> = a.bones.iter().enumerate()
                .filter(|(_, bone)| bone.parent.as_deref()
                    .map(|pn| bone_index(pn).is_none())
                    .unwrap_or(true))
                .map(|(j, _)| joint_node0 + j).collect();
            if let Some(dj) = dummy_joint {
                v.push(joint_node0 + dj);
            }
            v
        } else { Vec::new() }
    };
    for (oi, o) in scene.objects.iter().enumerate() {
        let mut kids = children_of(oi);
        kids.extend_from_slice(&wrapper_joint_kids(oi));
        let kids_json = if kids.is_empty() { String::new() } else {
            format!(",\"children\":[{}]", kids.iter()
                    .map(|k| k.to_string()).collect::<Vec<_>>().join(","))
        };
        let skin_idx = obj_skins[oi].as_ref()
            .map(|os| os.skin_index).unwrap_or(0);
        if skinned[oi] && !is_wrapper[oi] {
            // Node identitas root + skin (transform node mesh
            // ber-skin diabaikan spesifikasi glTF).
            nodes[oi] = format!(
                "{{\"name\":\"{}\",\"mesh\":{},\"skin\":{}{}}}",
                json_escape(&o.name), oi, skin_idx, kids_json);
        } else if skinned[oi] {
            // Wrapper: node membawa transform objek + skin, joint
            // root anaknya (lihat doc fungsi).
            let base = match parent_idx[oi] {
                Some(pi) => sub(pivots[oi], pivots[pi]),
                None => pivots[oi],
            };
            let t = to_gltf(base);
            nodes[oi] = format!(
                "{{\"name\":\"{}\",\"mesh\":{},\"skin\":{},\"translation\":[{:.6},{:.6},{:.6}]{}}}",
                json_escape(&o.name), oi, skin_idx, t[0], t[1], t[2], kids_json);
        } else {
            let base = match parent_idx[oi] {
                Some(pi) => sub(pivots[oi], pivots[pi]),
                None => pivots[oi],
            };
            let t = to_gltf(base);
            nodes[oi] = format!(
                "{{\"name\":\"{}\",\"mesh\":{},\"translation\":[{:.6},{:.6},{:.6}]{}}}",
                json_escape(&o.name), oi, t[0], t[1], t[2], kids_json);
        }
    }
    // Kamera: pose rest = sampel frame awal bila ada track.
    let cam_pos0 = a.sample3("camera", "loc", a.frame_start)
        .unwrap_or(scene.camera.position);
    let cam_look0 = a.sample3("camera", "look", a.frame_start)
        .unwrap_or(scene.camera.target);
    let cam_fov0 = a.sample("camera", "fov", a.frame_start)
        .and_then(|v| v.first().copied())
        .unwrap_or(scene.camera.fov_deg);
    {
        let t = to_gltf(cam_pos0);
        let q = camera_quat_gltf(cam_pos0, cam_look0, scene.camera.up);
        nodes[camera_node] = format!(
            "{{\"name\":\"camera\",\"camera\":0,\"translation\":[{:.6},{:.6},{:.6}],\"rotation\":[{:.6},{:.6},{:.6},{:.6}]}}",
            t[0], t[1], t[2], q[0], q[1], q[2], q[3]);
    }
    if per_object_skin {
        // Salinan hierarki joint per objek ber-skin di bawah
        // node wrapper-nya; lokal akar terhadap pivot objek.
        for oi in 0..n_obj {
            let Some(os) = &obj_skins[oi] else { continue };
            for (slot, &bi) in os.bones.iter().enumerate() {
                let bone = &a.bones[bi];
                let parent_head = bone.parent.as_deref()
                    .and_then(bone_index)
                    .filter(|pi| os.bones.contains(pi))
                    .map(|pi| a.bones[pi].head)
                    .unwrap_or(pivots[oi]);
                let t = to_gltf(sub(bone.head, parent_head));
                let kids: Vec<usize> = os.bones.iter().enumerate()
                    .filter(|(_, &bj)| a.bones[bj].parent.as_deref()
                            == Some(bone.name.as_str()))
                    .map(|(sj, _)| os.joint_nodes[sj]).collect();
                let kids_json = if kids.is_empty() {
                    String::new()
                } else {
                    format!(",\"children\":[{}]", kids.iter()
                            .map(|k| k.to_string())
                            .collect::<Vec<_>>().join(","))
                };
                nodes[os.joint_nodes[slot]] = format!(
                    "{{\"name\":\"{}\",\"translation\":[{:.6},{:.6},{:.6}]{}}}",
                    json_escape(&bone.name), t[0], t[1], t[2],
                    kids_json);
            }
            if let Some(dn) = os.dummy_node {
                let t = to_gltf(scale(pivots[oi], -1.0));
                nodes[dn] = format!(
                    "{{\"name\":\"sculpta-rest\",\"translation\":[{:.6},{:.6},{:.6}]}}",
                    t[0], t[1], t[2]);
            }
        }
    } else if any_skin {
        for (bi, bone) in a.bones.iter().enumerate() {
            let is_root_bone = bone.parent.as_deref()
                .map(|pn| bone_index(pn).is_none()).unwrap_or(true);
            let parent_head = bone.parent.as_deref()
                .and_then(bone_index)
                .map(|pi| a.bones[pi].head)
                .unwrap_or_else(|| match skin_wrapper {
                    // Joint akar di bawah node wrapper: lokal
                    // terhadap pivot objek.
                    Some(wi) if is_root_bone => pivots[wi],
                    _ => [0.0; 3],
                });
            let t = to_gltf(sub(bone.head, parent_head));
            let kids: Vec<usize> = a.bones.iter().enumerate()
                .filter(|(_, bb)| bb.parent.as_deref()
                        == Some(bone.name.as_str()))
                .map(|(j, _)| joint_node0 + j).collect();
            let kids_json = if kids.is_empty() { String::new() } else {
                format!(",\"children\":[{}]", kids.iter()
                        .map(|k| k.to_string())
                        .collect::<Vec<_>>().join(","))
            };
            nodes[joint_node0 + bi] = format!(
                "{{\"name\":\"{}\",\"translation\":[{:.6},{:.6},{:.6}]{}}}",
                json_escape(&bone.name), t[0], t[1], t[2], kids_json);
        }
        if let Some(dj) = dummy_joint {
            nodes[joint_node0 + dj] = match skin_wrapper {
                Some(wi) => {
                    let t = to_gltf(scale(pivots[wi], -1.0));
                    format!(
                        "{{\"name\":\"sculpta-rest\",\"translation\":[{:.6},{:.6},{:.6}]}}",
                        t[0], t[1], t[2])
                }
                None => "{\"name\":\"sculpta-rest\"}".to_string(),
            };
        }
    }
    // Root scene: objek tanpa induk valid, kamera, joint akar.
    let mut roots: Vec<usize> = (0..n_obj)
        .filter(|&i| parent_idx[i].is_none()).collect();
    roots.push(camera_node);
    if any_skin && skin_wrapper.is_none() && !per_object_skin {
        for (bi, bone) in a.bones.iter().enumerate() {
            let is_root = bone.parent.as_deref()
                .map(|p| bone_index(p).is_none()).unwrap_or(true);
            if is_root { roots.push(joint_node0 + bi); }
        }
        if let Some(dj) = dummy_joint { roots.push(joint_node0 + dj); }
    }
    let yfov = cam_fov0.to_radians()
        .clamp(0.01, std::f64::consts::PI - 0.01);
    let fov_extras = match a.track("camera", "fov") {
        Some(track) if !track.keys.is_empty() => {
            let pts: Vec<String> = track.keys.iter().map(|k| format!(
                "[{:.3},{:.4}]", k.frame,
                k.values.first().copied().unwrap_or(50.0))).collect();
            format!(",\"extras\":{{\"sculpta_fov_track\":[{}]}}",
                    pts.join(","))
        }
        _ => String::new(),
    };
    let cameras_json = format!(
        ",\"cameras\":[{{\"name\":\"camera\",\"type\":\"perspective\",\"perspective\":{{\"aspectRatio\":{:.6},\"yfov\":{:.6},\"znear\":0.1,\"zfar\":1000.0}}{}}}]",
        16.0 / 9.0, yfov, fov_extras);

    // ---- animasi: bake tiap frame (maks 600) semua kanal.
    let has_obj_anim = scene.objects.iter().any(|o| {
        ["loc", "rot", "scale"].iter()
            .any(|ch| a.track(&o.name, ch).is_some())
    });
    let has_cam_anim = a.track("camera", "loc").is_some()
        || a.track("camera", "look").is_some();
    let has_fov_anim = a.track("camera", "fov")
        .map(|t| !t.keys.is_empty()).unwrap_or(false);
    let has_morph_anim = scene.objects.iter().enumerate().any(|(oi, o)| {
        shape_set[oi].map(|set| set.keys.iter().any(|(kname, _)| {
            a.track(&o.name, &format!("shapekey:{}", kname)).is_some()
        })).unwrap_or(false)
    });
    let has_bone_anim = any_skin && a.bones.iter().any(|bone| {
        let t = format!("bone:{}", bone.name);
        a.track(&t, "rot").is_some() || a.track(&t, "boneloc").is_some()
    });
    let mut animations = String::new();
    if has_obj_anim || has_cam_anim || has_morph_anim || has_bone_anim
        || has_fov_anim {
        let f0 = a.frame_start;
        let f1 = a.frame_end.max(f0);
        let nframes = (((f1 - f0).round() as usize) + 1).min(600).max(2);
        let fps = if a.fps > 0.0 { a.fps } else { 24.0 };
        let frames: Vec<f64> = (0..nframes).map(|i| {
            f0 + (f1 - f0) * i as f64 / (nframes - 1) as f64
        }).collect();
        let times: Vec<f32> = (0..nframes)
            .map(|i| (i as f64 / fps) as f32).collect();
        let tv = b.push_view(
            &times.iter().flat_map(|x| x.to_le_bytes())
                .collect::<Vec<u8>>(), 0);
        // Accessor waktu butuh min/max menurut spesifikasi.
        b.accessors.push(format!(
            "{{\"bufferView\":{},\"componentType\":5126,\"count\":{},\"type\":\"SCALAR\",\"min\":[0.0],\"max\":[{:.6}]}}",
            tv, nframes, (nframes - 1) as f64 / fps));
        let time_acc = b.accessors.len() - 1;
        let mut anim = AnimBuilder::default();

        // Kanal transform objek. Anak parenting: translation lokal
        // = pivot anak - pivot induk + loc (turunan semantik
        // evaluate; rotasi/skala anak tetap lokal). Objek ber-skin
        // mode lama: translation = loc saja (node rest identitas);
        // mode wrapper sama seperti objek biasa.
        for (oi, o) in scene.objects.iter().enumerate() {
            let base = if skinned[oi] && !is_wrapper[oi] {
                [0.0; 3]
            } else {
                match parent_idx[oi] {
                    Some(pi) => sub(pivots[oi], pivots[pi]),
                    None => pivots[oi],
                }
            };
            for (ch, path) in [("loc", "translation"),
                               ("rot", "rotation"),
                               ("scale", "scale")] {
                if a.track(&o.name, ch).is_none() { continue; }
                let mut vals: Vec<f32> = Vec::new();
                for &frame in &frames {
                    let v = a.sample3(&o.name, ch, frame)
                        .unwrap_or(if ch == "scale" { [1.0; 3] }
                                   else { [0.0; 3] });
                    match ch {
                        "loc" => {
                            let t = to_gltf(add(base, v));
                            vals.extend(t.iter().map(|x| *x as f32));
                        }
                        "scale" => vals.extend_from_slice(
                            &[v[0] as f32, v[2] as f32, v[1] as f32]),
                        _ => vals.extend_from_slice(&quat_gltf(v)),
                    }
                }
                let acc = b.f32_accessor(&vals,
                    if ch == "rot" { "VEC4" } else { "VEC3" }, 0);
                anim.add(time_acc, acc, oi, path);
            }
            // Kanal weights morph target.
            if let Some(set) = shape_set[oi] {
                let keys: Vec<&(String, Vec<V3>)> = set.keys.iter()
                    .filter(|(_, v)| v.len() == set.basis.len())
                    .collect();
                if keys.iter().any(|(kname, _)| {
                    a.track(&o.name,
                            &format!("shapekey:{}", kname)).is_some()
                }) {
                    let mut vals: Vec<f32> = Vec::new();
                    for &frame in &frames {
                        for (kname, _) in &keys {
                            let v = a.sample(&o.name,
                                    &format!("shapekey:{}", kname),
                                    frame)
                                .and_then(|s| s.first().copied())
                                .unwrap_or_else(|| set.value_of(kname));
                            vals.push(v as f32);
                        }
                    }
                    let acc = b.f32_accessor(&vals, "SCALAR", 0);
                    anim.add(time_acc, acc, oi, "weights");
                }
            }
        }
        // Kanal kamera: translation + rotation look-at per frame,
        // yfov lewat KHR_animation_pointer di bawah.
        if has_cam_anim {
            let mut tvals: Vec<f32> = Vec::new();
            let mut rvals: Vec<f32> = Vec::new();
            for &frame in &frames {
                let pos = a.sample3("camera", "loc", frame)
                    .unwrap_or(scene.camera.position);
                let look = a.sample3("camera", "look", frame)
                    .unwrap_or(scene.camera.target);
                let t = to_gltf(pos);
                tvals.extend(t.iter().map(|x| *x as f32));
                rvals.extend_from_slice(&camera_quat_gltf(
                    pos, look, scene.camera.up));
            }
            let t_acc = b.f32_accessor(&tvals, "VEC3", 0);
            anim.add(time_acc, t_acc, camera_node, "translation");
            let r_acc = b.f32_accessor(&rvals, "VEC4", 0);
            anim.add(time_acc, r_acc, camera_node, "rotation");
        }
        // Kanal fov kamera: KHR_animation_pointer yfov (radian).
        if has_fov_anim {
            let mut vals: Vec<f32> = Vec::new();
            for &frame in &frames {
                let fov = a.sample("camera", "fov", frame)
                    .and_then(|v| v.first().copied())
                    .unwrap_or(scene.camera.fov_deg);
                vals.push(fov.to_radians()
                    .clamp(0.01, std::f64::consts::PI - 0.01) as f32);
            }
            let acc = b.f32_accessor(&vals, "SCALAR", 0);
            anim.add_pointer(time_acc, acc,
                             "/cameras/0/perspective/yfov");
        }
        // Kanal tulang: rotasi pose + translasi boneloc per joint.
        // Hierarki joint meneruskan pose induk ke anak, persis
        // bone_matrices (lihat penurunan di catatan fungsi).
        if has_bone_anim {
            // Semua salinan joint tulang ini (mode per-objek:
            // satu per skin yang memuatnya).
            let mut bone_copies: Vec<(usize, usize, Option<V3>)> =
                Vec::new();
            if per_object_skin {
                for oi in 0..n_obj {
                    if let Some(os) = &obj_skins[oi] {
                        for (slot, &bi) in os.bones.iter().enumerate() {
                            bone_copies.push((bi,
                                os.joint_nodes[slot],
                                Some(pivots[oi])));
                        }
                    }
                }
            } else {
                for bi in 0..a.bones.len() {
                    bone_copies.push((bi, joint_node0 + bi,
                        skin_wrapper.map(|wi| pivots[wi])));
                }
            }
            for (bi, node, root_pivot) in bone_copies {
                let bone = &a.bones[bi];
                let target = format!("bone:{}", bone.name);
                if a.track(&target, "rot").is_some() {
                    let mut vals: Vec<f32> = Vec::new();
                    for &frame in &frames {
                        let rot = a.sample3(&target, "rot", frame)
                            .unwrap_or([0.0; 3]);
                        vals.extend_from_slice(&quat_gltf(rot));
                    }
                    let acc = b.f32_accessor(&vals, "VEC4", 0);
                    anim.add(time_acc, acc, node, "rotation");
                }
                if a.track(&target, "boneloc").is_some() {
                    let is_root_bone = bone.parent.as_deref()
                        .map(|pn| bone_index(pn).is_none())
                        .unwrap_or(true);
                    let parent_head = bone.parent.as_deref()
                        .and_then(bone_index)
                        .map(|pi| a.bones[pi].head)
                        .unwrap_or_else(|| match root_pivot {
                            Some(pv) if is_root_bone => pv,
                            _ => [0.0; 3],
                        });
                    let base = sub(bone.head, parent_head);
                    let mut vals: Vec<f32> = Vec::new();
                    for &frame in &frames {
                        let loc = a.sample3(&target, "boneloc", frame)
                            .unwrap_or([0.0; 3]);
                        let t = to_gltf(add(base, loc));
                        vals.extend(t.iter().map(|x| *x as f32));
                    }
                    let acc = b.f32_accessor(&vals, "VEC3", 0);
                    anim.add(time_acc, acc, node, "translation");
                }
            }
        }
        animations = format!(
            ",\"animations\":[{{\"name\":\"sculpta\",\"samplers\":[{}],\"channels\":[{}]}}]",
            anim.samplers.join(","), anim.channels.join(","));
    }

    let extensions_used = if has_fov_anim {
        ",\"extensionsUsed\":[\"KHR_animation_pointer\"]"
    } else { "" };
    let json = format!(
        "{{\"asset\":{{\"version\":\"2.0\",\"generator\":\"sculpta-replika\"}}{},\
         \"scene\":0,\"scenes\":[{{\"nodes\":[{}]}}],\"nodes\":[{}],\
         \"meshes\":[{}],\"materials\":[{}],\"accessors\":[{}],\
         \"bufferViews\":[{}],\"buffers\":[{{\"byteLength\":{}}}]{}{}{}}}",
        extensions_used,
        roots.iter().map(|r| r.to_string()).collect::<Vec<_>>().join(","),
        nodes.join(","), meshes.join(","), materials.join(","),
        b.accessors.join(","), b.views.join(","), b.bin.len(),
        cameras_json, skins_json, animations);
    let mut json_bytes = json.into_bytes();
    while json_bytes.len() % 4 != 0 { json_bytes.push(b' '); }
    let mut bin = b.bin;
    while bin.len() % 4 != 0 { bin.push(0); }

    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&0x46546C67u32.to_le_bytes()); // "glTF"
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F534Au32.to_le_bytes()); // "JSON"
    out.extend_from_slice(&json_bytes);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E4942u32.to_le_bytes()); // "BIN\0"
    out.extend_from_slice(&bin);
    out
    // Catatan keterbatasan jujur:
    // - Skin+parenting: satu objek ber-skin = wrapper tunggal;
    //   beberapa objek ber-skin dengan parenting/transform =
    //   skin per objek (salinan joint per objek, perbaikan4);
    //   beberapa objek ber-skin tanpa parenting berbagi satu
    //   skin node identitas root.
    // - Lebih dari 4 pengaruh tulang per vertex: diambil 4 terbesar.
    // - Animasi fov kamera butuh pembaca KHR_animation_pointer;
    //   pembaca tanpa ekstensi itu memakai yfov frame awal.
    // - Morph TANGENT delta dari tangent face flat (bukan tangent
    //   halus per-vertex).
}

/// Quaternion glTF (x,y,z,w) dari matriks rotasi murni row-major.
fn quat_from_mat(m: &anim::Mat4) -> [f32; 4] {
    let (m00, m01, m02) = (m[0], m[1], m[2]);
    let (m10, m11, m12) = (m[4], m[5], m[6]);
    let (m20, m21, m22) = (m[8], m[9], m[10]);
    let trace = m00 + m11 + m22;
    let (x, y, z, w) = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        ((m21 - m12) / s, (m02 - m20) / s, (m10 - m01) / s, 0.25 * s)
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        (0.25 * s, (m01 + m10) / s, (m02 + m20) / s, (m21 - m12) / s)
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        ((m01 + m10) / s, 0.25 * s, (m12 + m21) / s, (m02 - m20) / s)
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        ((m02 + m20) / s, (m12 + m21) / s, 0.25 * s, (m10 - m01) / s)
    };
    let n = (x * x + y * y + z * z + w * w).sqrt().max(1e-12);
    [(x / n) as f32, (y / n) as f32, (z / n) as f32, (w / n) as f32]
}

/// Quaternion glTF (x,y,z,w) dari rotasi Euler derajat Z-up kita.
/// Konversi basis C: (x,y,z)->(x,z,-y); R' = C R C^-1.
fn quat_gltf(rot_deg: V3) -> [f32; 4] {
    let r = anim::mat_rotation_deg(rot_deg);
    // C dan inversnya (transpose).
    let c: anim::Mat4 = [1.0,0.0,0.0,0.0, 0.0,0.0,1.0,0.0,
                         0.0,-1.0,0.0,0.0, 0.0,0.0,0.0,1.0];
    let ci: anim::Mat4 = [1.0,0.0,0.0,0.0, 0.0,0.0,-1.0,0.0,
                          0.0,1.0,0.0,0.0, 0.0,0.0,0.0,1.0];
    let m = anim::mat_mul(&c, &anim::mat_mul(&r, &ci));
    quat_from_mat(&m)
}

/// Quaternion orientasi kamera glTF: kamera memandang -Z lokal,
/// +Y atas, +X kanan. Basis dibangun dari posisi/target/up Z-up
/// lalu dikonversi ke sumbu glTF.
fn camera_quat_gltf(pos: V3, target: V3, up: V3) -> [f32; 4] {
    let fwd_raw = sub(target, pos);
    let fwd = if len(fwd_raw) < 1e-12 { [0.0, 1.0, 0.0] }
              else { norm(fwd_raw) };
    let mut right_raw = cross(fwd, up);
    if len(right_raw) < 1e-9 {
        // Pandangan sejajar up: pakai up cadangan.
        let alt = if fwd[1].abs() < 0.9 { [0.0, 1.0, 0.0] }
                  else { [1.0, 0.0, 0.0] };
        right_raw = cross(fwd, alt);
    }
    let right = norm(right_raw);
    let true_up = cross(right, fwd);
    // Kolom basis kamera (ruang glTF): X=kanan, Y=atas, Z=-maju.
    let cols = [to_gltf(right), to_gltf(true_up),
                to_gltf(scale(fwd, -1.0))];
    let mut m = anim::mat_identity();
    for col in 0..3 {
        for row in 0..3 { m[row * 4 + col] = cols[col][row]; }
    }
    quat_from_mat(&m)
}
