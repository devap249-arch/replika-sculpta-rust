//! Import OBJ, STL (binary & ASCII), dan GLB (glTF binary).
//! Ditulis dari nol, termasuk parser JSON kecil untuk chunk GLB.
use crate::mesh::*;
use std::collections::HashMap;

// ---------- JSON mini ----------
#[derive(Clone, Debug)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_arr(&self) -> &[Json] {
        match self { Json::Arr(a) => a, _ => &[] }
    }
    pub fn as_num(&self) -> f64 {
        match self { Json::Num(n) => *n, _ => 0.0 }
    }
    pub fn as_str(&self) -> &str {
        match self { Json::Str(s) => s, _ => "" }
    }
}

pub fn parse_json(src: &str) -> Result<Json, String> {
    let bytes = src.as_bytes();
    let mut pos = 0usize;
    let v = parse_value(bytes, &mut pos)?;
    skip_ws(bytes, &mut pos);
    if pos != bytes.len() {
        return Err(format!("JSON: sisa tak terduga di byte {}", pos));
    }
    Ok(v)
}

fn skip_ws(b: &[u8], pos: &mut usize) {
    while *pos < b.len() && matches!(b[*pos], b' ' | b'\t' | b'\n' | b'\r') {
        *pos += 1;
    }
}

fn parse_value(b: &[u8], pos: &mut usize) -> Result<Json, String> {
    skip_ws(b, pos);
    match b.get(*pos) {
        Some(b'{') => {
            *pos += 1;
            let mut pairs = Vec::new();
            skip_ws(b, pos);
            if b.get(*pos) == Some(&b'}') { *pos += 1; return Ok(Json::Obj(pairs)); }
            loop {
                let key = match parse_value(b, pos)? {
                    Json::Str(s) => s,
                    _ => return Err("JSON: kunci objek harus string".into()),
                };
                skip_ws(b, pos);
                if b.get(*pos) != Some(&b':') { return Err("JSON: ':' hilang".into()); }
                *pos += 1;
                let val = parse_value(b, pos)?;
                pairs.push((key, val));
                skip_ws(b, pos);
                match b.get(*pos) {
                    Some(b',') => { *pos += 1; }
                    Some(b'}') => { *pos += 1; break; }
                    _ => return Err("JSON: ',' atau '}' hilang".into()),
                }
            }
            Ok(Json::Obj(pairs))
        }
        Some(b'[') => {
            *pos += 1;
            let mut items = Vec::new();
            skip_ws(b, pos);
            if b.get(*pos) == Some(&b']') { *pos += 1; return Ok(Json::Arr(items)); }
            loop {
                items.push(parse_value(b, pos)?);
                skip_ws(b, pos);
                match b.get(*pos) {
                    Some(b',') => { *pos += 1; }
                    Some(b']') => { *pos += 1; break; }
                    _ => return Err("JSON: ',' atau ']' hilang".into()),
                }
            }
            Ok(Json::Arr(items))
        }
        Some(b'"') => {
            *pos += 1;
            let mut s = String::new();
            loop {
                match b.get(*pos) {
                    None => return Err("JSON: string tidak ditutup".into()),
                    Some(b'"') => { *pos += 1; break; }
                    Some(b'\\') => {
                        *pos += 1;
                        match b.get(*pos) {
                            Some(b'n') => s.push('\n'),
                            Some(b't') => s.push('\t'),
                            Some(b'r') => s.push('\r'),
                            Some(b'u') => {
                                let hex = std::str::from_utf8(
                                    b.get(*pos + 1..*pos + 5).unwrap_or(&[]))
                                    .unwrap_or("0");
                                let code = u32::from_str_radix(hex, 16).unwrap_or(0);
                                s.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                                *pos += 4;
                            }
                            Some(&c) => s.push(c as char),
                            None => return Err("JSON: escape terpotong".into()),
                        }
                        *pos += 1;
                    }
                    Some(_) => {
                        // Salin satu karakter UTF-8 utuh.
                        let rest = std::str::from_utf8(&b[*pos..])
                            .map_err(|_| "JSON: UTF-8 rusak")?;
                        let ch = rest.chars().next().unwrap();
                        s.push(ch);
                        *pos += ch.len_utf8();
                    }
                }
            }
            Ok(Json::Str(s))
        }
        Some(b't') => { expect(b, pos, "true")?; Ok(Json::Bool(true)) }
        Some(b'f') => { expect(b, pos, "false")?; Ok(Json::Bool(false)) }
        Some(b'n') => { expect(b, pos, "null")?; Ok(Json::Null) }
        Some(_) => {
            let start = *pos;
            while *pos < b.len()
                && matches!(b[*pos], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E') {
                *pos += 1;
            }
            std::str::from_utf8(&b[start..*pos]).unwrap_or("")
                .parse::<f64>()
                .map(Json::Num)
                .map_err(|_| "JSON: angka rusak".to_string())
        }
        None => Err("JSON: akhir tak terduga".into()),
    }
}

fn expect(b: &[u8], pos: &mut usize, word: &str) -> Result<(), String> {
    if b[*pos..].starts_with(word.as_bytes()) {
        *pos += word.len();
        Ok(())
    } else {
        Err(format!("JSON: '{}' diharapkan", word))
    }
}

// ---------- OBJ ----------
/// Baca OBJ: `v`, `vt`, `f` (segitiga/poligon, indeks negatif
/// didukung), `o`/`g` jadi objek/grup, `usemtl` diabaikan
/// (warna diambil dari MTL bila `mtl_src` diberikan).
pub fn from_obj(src: &str, mtl_src: Option<&str>) -> Result<Vec<Object>, String> {
    let mut materials: HashMap<String, [f64; 3]> = HashMap::new();
    if let Some(mtl) = mtl_src {
        let mut cur = String::new();
        for line in mtl.lines() {
            let tok: Vec<&str> = line.split_whitespace().collect();
            match tok.first().copied() {
                Some("newmtl") => cur = tok.get(1).unwrap_or(&"").to_string(),
                Some("Kd") if tok.len() >= 4 => {
                    let c = [tok[1].parse().unwrap_or(0.8),
                             tok[2].parse().unwrap_or(0.8),
                             tok[3].parse().unwrap_or(0.8)];
                    materials.insert(cur.clone(), c);
                }
                _ => {}
            }
        }
    }

    let mut positions: Vec<V3> = Vec::new();
    let mut texcoords: Vec<[f64; 2]> = Vec::new();
    let mut objects: Vec<Object> = Vec::new();
    let mut cur_name = "imported".to_string();
    let mut cur_group = "imported".to_string();
    let mut cur_color = [0.8, 0.8, 0.8];
    // Vertex dibagi antar-face; UV disimpan per face-corner
    // (seam utuh), bukan dengan membelah vertex.
    let mut corner_map: HashMap<usize, u32> = HashMap::new();
    let mut cur_face_uvs: Vec<[[f64; 2]; 3]> = Vec::new();
    let mut cur_has_vt = false;

    for (ln, raw) in src.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        let tok: Vec<&str> = line.split_whitespace().collect();
        match tok[0] {
            "v" if tok.len() >= 4 => {
                positions.push([parse_f(tok[1], ln)?, parse_f(tok[2], ln)?,
                                parse_f(tok[3], ln)?]);
            }
            "vt" if tok.len() >= 3 => {
                texcoords.push([parse_f(tok[1], ln)?, parse_f(tok[2], ln)?]);
            }
            "o" => {
                cur_name = tok.get(1).unwrap_or(&"imported").to_string();
                cur_group = cur_name.clone();
            }
            "g" => {
                cur_group = tok.get(1).unwrap_or(&"group").to_string();
            }
            "usemtl" => {
                if let Some(c) = materials.get(tok.get(1).copied().unwrap_or("")) {
                    cur_color = *c;
                }
            }
            "f" if tok.len() >= 4 => {
                if objects.last().map(|o| o.name.as_str())
                    != Some(cur_name.as_str()) {
                    // Tutup objek sebelumnya: pasang face_uvs-nya.
                    if let Some(prev) = objects.last_mut() {
                        if cur_has_vt
                            && cur_face_uvs.len() == prev.mesh.faces.len()
                        {
                            prev.mesh.face_uvs =
                                std::mem::take(&mut cur_face_uvs);
                        } else {
                            cur_face_uvs.clear();
                        }
                    }
                    cur_has_vt = false;
                    objects.push(Object::new(&cur_name,
                                             Mesh::new(&cur_name)));
                    corner_map.clear();
                }
                let obj = objects.last_mut().unwrap();
                obj.color = cur_color;
                let g = obj.mesh.group_id(&cur_group);
                let mut ids: Vec<u32> = Vec::new();
                let mut uvs: Vec<[f64; 2]> = Vec::new();
                for corner in &tok[1..] {
                    let parts: Vec<&str> = corner.split('/').collect();
                    let vi = resolve_index(parts[0], positions.len(), ln)?;
                    let ti = if parts.len() > 1 && !parts[1].is_empty() {
                        Some(resolve_index(parts[1], texcoords.len(), ln)?)
                    } else { None };
                    if ti.is_some() { cur_has_vt = true; }
                    uvs.push(ti.map(|t| texcoords[t])
                             .unwrap_or([0.0, 0.0]));
                    let id = match corner_map.get(&vi) {
                        Some(&id) => id,
                        None => {
                            let id = obj.mesh.push_vert(positions[vi]);
                            corner_map.insert(vi, id);
                            id
                        }
                    };
                    ids.push(id);
                }
                for i in 1..ids.len() - 1 {
                    obj.mesh.push_face(ids[0], ids[i], ids[i + 1], g);
                    cur_face_uvs.push([uvs[0], uvs[i], uvs[i + 1]]);
                }
            }
            _ => {}
        }
    }
    if let Some(last) = objects.last_mut() {
        if cur_has_vt && cur_face_uvs.len() == last.mesh.faces.len() {
            last.mesh.face_uvs = cur_face_uvs;
        }
    }
    objects.retain(|o| !o.mesh.faces.is_empty());
    if objects.is_empty() {
        return Err("OBJ: tidak ada face yang terbaca".into());
    }
    for o in &mut objects {
        if o.mesh.has_face_uvs() {
            o.mesh.sync_vertex_uvs_from_corners();
        } else {
            o.mesh.face_uvs.clear();
            if o.mesh.uvs.len() != o.mesh.vertices.len() {
                o.mesh.uvs.clear();
            }
        }
        o.mesh.compact();
    }
    Ok(objects)
}

fn parse_f(s: &str, ln: usize) -> Result<f64, String> {
    s.parse::<f64>()
        .map_err(|_| format!("baris {}: '{}' bukan angka", ln + 1, s))
}

fn resolve_index(s: &str, count: usize, ln: usize) -> Result<usize, String> {
    let i: i64 = s.parse()
        .map_err(|_| format!("baris {}: indeks '{}' rusak", ln + 1, s))?;
    let idx = if i > 0 { i - 1 } else { count as i64 + i };
    if idx < 0 || idx as usize >= count {
        return Err(format!("baris {}: indeks {} di luar jangkauan", ln + 1, i));
    }
    Ok(idx as usize)
}

// ---------- STL ----------
/// Baca STL binary maupun ASCII jadi satu objek (di-weld).
pub fn from_stl(data: &[u8], name: &str) -> Result<Vec<Object>, String> {
    let mut mesh = Mesh::new(name);
    let is_ascii = data.len() > 5 && &data[..5] == b"solid"
        && std::str::from_utf8(data).map(|s| s.contains("facet")).unwrap_or(false);
    if is_ascii {
        let src = std::str::from_utf8(data).map_err(|_| "STL ASCII rusak")?;
        let mut tri: Vec<V3> = Vec::new();
        for line in src.lines() {
            let tok: Vec<&str> = line.split_whitespace().collect();
            if tok.first() == Some(&"vertex") && tok.len() >= 4 {
                tri.push([tok[1].parse().unwrap_or(0.0),
                          tok[2].parse().unwrap_or(0.0),
                          tok[3].parse().unwrap_or(0.0)]);
                if tri.len() == 3 {
                    let a = mesh.push_vert(tri[0]);
                    let b = mesh.push_vert(tri[1]);
                    let c = mesh.push_vert(tri[2]);
                    mesh.push_face(a, b, c, 0);
                    tri.clear();
                }
            }
        }
    } else {
        if data.len() < 84 {
            return Err("STL: file terlalu pendek".into());
        }
        let count = u32::from_le_bytes(data[80..84].try_into().unwrap()) as usize;
        if data.len() < 84 + count * 50 {
            return Err("STL: data segitiga terpotong".into());
        }
        for i in 0..count {
            let base = 84 + i * 50 + 12;
            let mut ids = [0u32; 3];
            for v in 0..3 {
                let mut p = [0.0; 3];
                for k in 0..3 {
                    let off = base + (v * 3 + k) * 4;
                    p[k] = f32::from_le_bytes(
                        data[off..off + 4].try_into().unwrap()) as f64;
                }
                ids[v] = mesh.push_vert(p);
            }
            mesh.push_face(ids[0], ids[1], ids[2], 0);
        }
    }
    if mesh.faces.is_empty() {
        return Err("STL: tidak ada segitiga".into());
    }
    mesh.weld();
    mesh.compact();
    Ok(vec![Object::new(name, mesh)])
}

// ---------- GLB ----------
/// Baca GLB: mesh/primitive, POSITION, TEXCOORD_0, COLOR_0
/// (VEC3/VEC4; float atau normalized ubyte/ushort, alpha
/// diabaikan), indices,
/// material baseColorFactor, transform node (TRS/matrix).
/// Sumbu dikembalikan ke Z-up: (x,y,z) glTF -> (x,-z,y).
pub fn from_glb(data: &[u8]) -> Result<Vec<Object>, String> {
    if data.len() < 20 || &data[0..4] != b"glTF" {
        return Err("GLB: header glTF tidak ada".into());
    }
    let json_len = u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
    let json_src = std::str::from_utf8(
        data.get(20..20 + json_len).ok_or("GLB: chunk JSON terpotong")?)
        .map_err(|_| "GLB: JSON bukan UTF-8")?;
    let root = parse_json(json_src)?;
    let bin_start = 20 + json_len + 8;
    let bin: &[u8] = if data.len() > bin_start { &data[bin_start..] } else { &[] };

    let views = root.get("bufferViews").map(|v| v.as_arr()).unwrap_or(&[]);
    let accessors = root.get("accessors").map(|v| v.as_arr()).unwrap_or(&[]);
    let materials = root.get("materials").map(|v| v.as_arr()).unwrap_or(&[]);
    let meshes = root.get("meshes").map(|v| v.as_arr()).unwrap_or(&[]);
    let nodes = root.get("nodes").map(|v| v.as_arr()).unwrap_or(&[]);

    let read_accessor = |idx: usize| -> Result<Vec<f64>, String> {
        let acc = accessors.get(idx).ok_or("GLB: accessor hilang")?;
        let view_i = acc.get("bufferView").map(|v| v.as_num() as usize).unwrap_or(0);
        let view = views.get(view_i).ok_or("GLB: bufferView hilang")?;
        let offset = view.get("byteOffset").map(|v| v.as_num() as usize).unwrap_or(0)
            + acc.get("byteOffset").map(|v| v.as_num() as usize).unwrap_or(0);
        let count = acc.get("count").map(|v| v.as_num() as usize).unwrap_or(0);
        let comp = acc.get("componentType").map(|v| v.as_num() as u32).unwrap_or(5126);
        let ncomp = match acc.get("type").map(|v| v.as_str()).unwrap_or("SCALAR") {
            "VEC2" => 2, "VEC3" => 3, "VEC4" => 4, _ => 1,
        };
        let stride = view.get("byteStride").map(|v| v.as_num() as usize)
            .unwrap_or(0);
        let comp_size = match comp { 5126 | 5125 => 4, 5123 => 2, 5121 => 1,
                                     _ => return Err(format!(
                                         "GLB: componentType {} belum didukung", comp)) };
        let step = if stride > 0 { stride } else { comp_size * ncomp };
        let mut out = Vec::with_capacity(count * ncomp);
        for i in 0..count {
            for k in 0..ncomp {
                let off = offset + i * step + k * comp_size;
                let slice = bin.get(off..off + comp_size)
                    .ok_or("GLB: data buffer terpotong")?;
                let v = match comp {
                    5126 => f32::from_le_bytes(slice.try_into().unwrap()) as f64,
                    5125 => u32::from_le_bytes(slice.try_into().unwrap()) as f64,
                    5123 => u16::from_le_bytes(slice.try_into().unwrap()) as f64,
                    _ => slice[0] as f64,
                };
                out.push(v);
            }
        }
        Ok(out)
    };

    // Transform node: kumpulkan (mesh_index, nama, matrix 4x4 kolom-mayor).
    let mut jobs: Vec<(usize, String, [f64; 16])> = Vec::new();
    fn node_matrix(node: &Json) -> [f64; 16] {
        if let Some(m) = node.get("matrix") {
            let a = m.as_arr();
            let mut out = [0.0; 16];
            for i in 0..16.min(a.len()) { out[i] = a[i].as_num(); }
            return out;
        }
        let t = node.get("translation").map(|v| v.as_arr()).unwrap_or(&[]);
        let r = node.get("rotation").map(|v| v.as_arr()).unwrap_or(&[]);
        let s = node.get("scale").map(|v| v.as_arr()).unwrap_or(&[]);
        let tv = [t.first().map(|v| v.as_num()).unwrap_or(0.0),
                  t.get(1).map(|v| v.as_num()).unwrap_or(0.0),
                  t.get(2).map(|v| v.as_num()).unwrap_or(0.0)];
        let q = [r.first().map(|v| v.as_num()).unwrap_or(0.0),
                 r.get(1).map(|v| v.as_num()).unwrap_or(0.0),
                 r.get(2).map(|v| v.as_num()).unwrap_or(0.0),
                 r.get(3).map(|v| v.as_num()).unwrap_or(1.0)];
        let sv = [s.first().map(|v| v.as_num()).unwrap_or(1.0),
                  s.get(1).map(|v| v.as_num()).unwrap_or(1.0),
                  s.get(2).map(|v| v.as_num()).unwrap_or(1.0)];
        let (x, y, z, w) = (q[0], q[1], q[2], q[3]);
        // Matriks rotasi dari quaternion, kolom-mayor, lalu skala & translasi.
        let rot = [
            [1.0-2.0*(y*y+z*z), 2.0*(x*y+z*w), 2.0*(x*z-y*w)],
            [2.0*(x*y-z*w), 1.0-2.0*(x*x+z*z), 2.0*(y*z+x*w)],
            [2.0*(x*z+y*w), 2.0*(y*z-x*w), 1.0-2.0*(x*x+y*y)],
        ];
        let mut out = [0.0; 16];
        for col in 0..3 {
            for row in 0..3 {
                out[col * 4 + row] = rot[col][row] * sv[col];
            }
        }
        out[12] = tv[0]; out[13] = tv[1]; out[14] = tv[2]; out[15] = 1.0;
        out
    }
    fn mul_mat(a: [f64; 16], b: [f64; 16]) -> [f64; 16] {
        let mut out = [0.0; 16];
        for col in 0..4 {
            for row in 0..4 {
                let mut s = 0.0;
                for k in 0..4 { s += a[k * 4 + row] * b[col * 4 + k]; }
                out[col * 4 + row] = s;
            }
        }
        out
    }
    let identity = [1.0,0.0,0.0,0.0, 0.0,1.0,0.0,0.0,
                    0.0,0.0,1.0,0.0, 0.0,0.0,0.0,1.0];
    fn walk(nodes: &[Json], idx: usize, parent: [f64; 16],
            jobs: &mut Vec<(usize, String, [f64; 16])>,
            mul: fn([f64; 16], [f64; 16]) -> [f64; 16],
            mat: fn(&Json) -> [f64; 16]) {
        let Some(node) = nodes.get(idx) else { return };
        let world = mul(parent, mat(node));
        if let Some(mi) = node.get("mesh") {
            let name = node.get("name").map(|v| v.as_str()).unwrap_or("")
                .to_string();
            jobs.push((mi.as_num() as usize, name, world));
        }
        if let Some(children) = node.get("children") {
            for c in children.as_arr() {
                walk(nodes, c.as_num() as usize, world, jobs, mul, mat);
            }
        }
    }
    let scene_i = root.get("scene").map(|v| v.as_num() as usize).unwrap_or(0);
    let scenes = root.get("scenes").map(|v| v.as_arr()).unwrap_or(&[]);
    if let Some(scene) = scenes.get(scene_i) {
        if let Some(roots) = scene.get("nodes") {
            for r in roots.as_arr() {
                walk(nodes, r.as_num() as usize, identity, &mut jobs,
                     mul_mat, node_matrix);
            }
        }
    }
    if jobs.is_empty() {
        for (i, _) in meshes.iter().enumerate() {
            jobs.push((i, String::new(), identity));
        }
    }

    let mut objects = Vec::new();
    for (mi, node_name, matrix) in jobs {
        let Some(mesh_json) = meshes.get(mi) else { continue };
        let name = if !node_name.is_empty() { node_name }
            else { mesh_json.get("name").map(|v| v.as_str())
                       .unwrap_or("imported").to_string() };
        let mut mesh = Mesh::new(&name);
        // UV per-corner dari TEXCOORD_0 (seam utuh sesudah weld).
        let mut glb_face_uvs: Vec<[[f64; 2]; 3]> = Vec::new();
        let mut glb_any_uv = false;
        let mut glb_any_color = false;
        let mut color = [0.8, 0.8, 0.8];
        let (mut metallic, mut roughness) = (0.0, 0.6);
        let mut emission = [0.0; 3];
        let apply = |p: V3| -> V3 {
            let x = matrix[0]*p[0] + matrix[4]*p[1] + matrix[8]*p[2] + matrix[12];
            let y = matrix[1]*p[0] + matrix[5]*p[1] + matrix[9]*p[2] + matrix[13];
            let z = matrix[2]*p[0] + matrix[6]*p[1] + matrix[10]*p[2] + matrix[14];
            [x, -z, y] // glTF Y-up -> Z-up
        };
        if let Some(prims) = mesh_json.get("primitives") {
            for prim in prims.as_arr() {
                let attrs = prim.get("attributes").cloned().unwrap_or(Json::Null);
                let pos_i = attrs.get("POSITION").map(|v| v.as_num() as usize);
                let Some(pos_i) = pos_i else { continue };
                let positions = read_accessor(pos_i)?;
                let uvs = attrs.get("TEXCOORD_0")
                    .map(|v| read_accessor(v.as_num() as usize))
                    .transpose()?;
                // COLOR_0 -> vertex_colors. Komponen integer
                // menurut spesifikasi glTF selalu normalized,
                // jadi dibagi nilai maksimumnya; float apa adanya.
                let colors: Option<Vec<[f64; 3]>> =
                    match attrs.get("COLOR_0") {
                        Some(c) => {
                            let ci = c.as_num() as usize;
                            let acc = accessors.get(ci)
                                .ok_or("GLB: accessor COLOR_0 hilang")?;
                            let ncomp = match acc.get("type")
                                .map(|v| v.as_str()).unwrap_or("") {
                                "VEC3" => 3,
                                "VEC4" => 4,
                                t => return Err(format!(
                                    "GLB: COLOR_0 type {} tidak didukung",
                                    t)),
                            };
                            let comp = acc.get("componentType")
                                .map(|v| v.as_num() as u32)
                                .unwrap_or(5126);
                            let skala = match comp {
                                5121 => 255.0,
                                5123 => 65535.0,
                                5126 => 1.0,
                                _ => return Err(format!(
                                    "GLB: COLOR_0 componentType {} \
                                     tidak didukung", comp)),
                            };
                            let raw = read_accessor(ci)?;
                            Some((0..raw.len() / ncomp).map(|k| [
                                raw[k * ncomp] / skala,
                                raw[k * ncomp + 1] / skala,
                                raw[k * ncomp + 2] / skala,
                            ]).collect())
                        }
                        None => None,
                    };
                let base = mesh.vertices.len() as u32;
                let nverts = positions.len() / 3;
                for i in 0..nverts {
                    let p = [positions[i*3], positions[i*3+1], positions[i*3+2]];
                    mesh.push_vert(apply(p));
                }
                // Selalu sejajarkan vertex_colors dengan vertex
                // (putih untuk primitive tanpa COLOR_0); dibuang
                // lagi di bawah bila tak ada primitive berwarna.
                match &colors {
                    Some(cols) => {
                        glb_any_color = true;
                        for k in 0..nverts {
                            mesh.vertex_colors.push(
                                cols.get(k).copied()
                                    .unwrap_or([1.0, 1.0, 1.0]));
                        }
                    }
                    None => {
                        for _ in 0..nverts {
                            mesh.vertex_colors.push([1.0, 1.0, 1.0]);
                        }
                    }
                }
                if let Some(uv) = &uvs {
                    if mesh.uvs.len() == base as usize {
                        for i in 0..nverts {
                            mesh.uvs.push([uv[i*2], uv[i*2+1]]);
                        }
                    }
                }
                if let Some(mat_i) = prim.get("material") {
                    if let Some(mat) = materials.get(mat_i.as_num() as usize) {
                        if let Some(pbr) = mat.get("pbrMetallicRoughness") {
                            if let Some(f) = pbr.get("baseColorFactor") {
                                let a = f.as_arr();
                                if a.len() >= 3 {
                                    color = [a[0].as_num(), a[1].as_num(),
                                             a[2].as_num()];
                                }
                            }
                            if let Some(m) = pbr.get("metallicFactor") {
                                metallic = m.as_num();
                            }
                            if let Some(r) = pbr.get("roughnessFactor") {
                                roughness = r.as_num();
                            }
                        }
                        if let Some(e) = mat.get("emissiveFactor") {
                            let a = e.as_arr();
                            if a.len() >= 3 {
                                emission = [a[0].as_num(), a[1].as_num(),
                                            a[2].as_num()];
                            }
                        }
                    }
                }
                let g = mesh.group_id(&name);
                let mut corner_uv = |vi: usize| -> [f64; 2] {
                    match &uvs {
                        Some(uv) if vi * 2 + 1 < uv.len() => {
                            glb_any_uv = true;
                            [uv[vi * 2], uv[vi * 2 + 1]]
                        }
                        _ => [0.0, 0.0],
                    }
                };
                match prim.get("indices") {
                    Some(idx_json) => {
                        let idx = read_accessor(idx_json.as_num() as usize)?;
                        for t in idx.chunks_exact(3) {
                            mesh.push_face(base + t[0] as u32,
                                           base + t[1] as u32,
                                           base + t[2] as u32, g);
                            glb_face_uvs.push([
                                corner_uv(t[0] as usize),
                                corner_uv(t[1] as usize),
                                corner_uv(t[2] as usize)]);
                        }
                    }
                    None => {
                        let mut i = 0u32;
                        while (i as usize) + 2 < nverts {
                            mesh.push_face(base + i, base + i + 1, base + i + 2, g);
                            glb_face_uvs.push([
                                corner_uv(i as usize),
                                corner_uv(i as usize + 1),
                                corner_uv(i as usize + 2)]);
                            i += 3;
                        }
                    }
                }
            }
        }
        if mesh.faces.is_empty() { continue; }
        if glb_any_uv && glb_face_uvs.len() == mesh.faces.len() {
            mesh.face_uvs = glb_face_uvs;
        }
        if mesh.uvs.len() != mesh.vertices.len() { mesh.uvs.clear(); }
        if !glb_any_color
            || mesh.vertex_colors.len() != mesh.vertices.len() {
            mesh.vertex_colors.clear();
        }
        mesh.weld();
        mesh.compact();
        if mesh.has_face_uvs() { mesh.sync_vertex_uvs_from_corners(); }
        let mut obj = Object::new(&name, mesh);
        obj.color = color;
        obj.metallic = metallic;
        obj.roughness = roughness;
        obj.emission = emission;
        objects.push(obj);
    }
    if objects.is_empty() {
        return Err("GLB: tidak ada mesh yang terbaca".into());
    }
    Ok(objects)
}

/// Baca file berdasarkan ekstensi (.obj/.stl/.glb).
/// Untuk OBJ, MTL pendamping dicari di folder yang sama.
pub fn from_file(path: &str) -> Result<Vec<Object>, String> {
    let lower = path.to_lowercase();
    if lower.ends_with(".obj") {
        let src = std::fs::read_to_string(path)
            .map_err(|e| format!("import {}: {}", path, e))?;
        // Cari mtllib di dalam OBJ.
        let mut mtl_src = None;
        for line in src.lines() {
            let tok: Vec<&str> = line.split_whitespace().collect();
            if tok.first() == Some(&"mtllib") {
                if let Some(mtl_name) = tok.get(1) {
                    let dir = std::path::Path::new(path).parent()
                        .unwrap_or(std::path::Path::new("."));
                    mtl_src = std::fs::read_to_string(dir.join(mtl_name)).ok();
                }
                break;
            }
        }
        from_obj(&src, mtl_src.as_deref())
    } else if lower.ends_with(".stl") {
        let data = std::fs::read(path)
            .map_err(|e| format!("import {}: {}", path, e))?;
        let stem = std::path::Path::new(path).file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "imported".into());
        from_stl(&data, &stem)
    } else if lower.ends_with(".glb") {
        let data = std::fs::read(path)
            .map_err(|e| format!("import {}: {}", path, e))?;
        from_glb(&data)
    } else if lower.ends_with(".usda") || lower.ends_with(".usd") {
        let src = std::fs::read_to_string(path)
            .map_err(|e| format!("import {}: {}", path, e))?;
        if src.contains("faceVarying") {
            crate::perbaikan3::from_usda_corners(&src)
        } else {
            crate::stage6::from_usda(&src).map(|(objs, _)| objs)
        }
    } else if lower.ends_with(".fbx") {
        let data = std::fs::read(path)
            .map_err(|e| format!("import {}: {}", path, e))?;
        if data.starts_with(b"Kaydara FBX Binary") {
            crate::perbaikan2::from_fbx_binary(&data)
        } else {
            crate::stage6::from_fbx_ascii(&data)
        }
    } else {
        Err(format!("import: format tidak dikenal (pakai .obj/.stl/.glb/.usda/.fbx): {}", path))
    }
}
