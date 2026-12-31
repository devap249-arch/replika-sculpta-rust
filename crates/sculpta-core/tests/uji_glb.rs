//! Uji GLB COLOR_0: warna per titik export/import, termasuk
//! vertex split per-corner (UV seam) dan accessor normalized
//! ubyte/ushort gaya file eksternal.
use sculpta_core::mesh::{Object, Scene};
use sculpta_core::{export, import, prim};

fn dekat(a: [f64; 3], b: [f64; 3], tol: f64) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() <= tol)
}

#[test]
fn glb_color0_roundtrip_per_posisi_dengan_uv_seam() {
    // Kubus 8 vertex warna beda-beda + UV per-corner (seam):
    // export membelah vertex per corner, warna harus ikut
    // vertex asalnya; import me-weld lagi jadi 8 vertex.
    let mut mesh = prim::box_mesh("warna", 2.0, 2.0, 2.0);
    mesh.uv_unwrap_corners("box", 1.0).unwrap();
    let warna: Vec<[f64; 3]> = (0..8)
        .map(|i| [i as f64 / 7.0, 1.0 - i as f64 / 7.0,
                  (i % 3) as f64 / 2.0])
        .collect();
    mesh.vertex_colors = warna.clone();
    let posisi = mesh.vertices.clone();

    let mut scene = Scene::default();
    scene.objects.push(Object::new("warna", mesh));
    let glb = export::to_glb(&scene);
    let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap())
        as usize;
    let json = std::str::from_utf8(&glb[20..20 + json_len]).unwrap();
    assert!(json.contains("\"COLOR_0\""),
            "export harus menulis COLOR_0: {json}");

    let back = import::from_glb(&glb).unwrap();
    assert_eq!(back.len(), 1);
    let m = &back[0].mesh;
    assert_eq!(m.vertices.len(), 8);
    assert_eq!(m.vertex_colors.len(), m.vertices.len(),
               "vertex_colors hasil import harus lengkap");
    // Bandingkan per posisi (urutan vertex boleh berubah).
    for (v, c) in m.vertices.iter().zip(&m.vertex_colors) {
        let asal = posisi.iter().position(|p| dekat(*p, *v, 1e-6))
            .unwrap_or_else(|| panic!("posisi {v:?} tak dikenal"));
        assert!(dekat(*c, warna[asal], 1e-6),
                "warna di {v:?}: {c:?}, harusnya {:?}",
                warna[asal]);
    }
    // Semua warna asal hadir (multiset), bukan putih seragam.
    for w in &warna {
        assert!(m.vertex_colors.iter().any(|c| dekat(*c, *w, 1e-6)),
                "warna {w:?} hilang sesudah roundtrip");
    }
}

#[test]
fn glb_tanpa_vertex_colors_tidak_menulis_color0() {
    let mut scene = Scene::default();
    scene.objects.push(Object::new(
        "polos", prim::box_mesh("polos", 1.0, 1.0, 1.0)));
    let glb = export::to_glb(&scene);
    let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap())
        as usize;
    let json = std::str::from_utf8(&glb[20..20 + json_len]).unwrap();
    assert!(!json.contains("COLOR_0"),
            "tanpa vertex_colors jangan tulis COLOR_0");
    let back = import::from_glb(&glb).unwrap();
    assert!(back[0].mesh.vertex_colors.is_empty(),
            "import tanpa COLOR_0: vertex_colors tetap kosong");
}

/// GLB minimal satu segitiga dengan COLOR_0 sesuai parameter
/// (componentType, type, data mentah), gaya file eksternal.
fn glb_segitiga_warna(component: u32, ty: &str, warna: &[u8]) -> Vec<u8> {
    let pos: Vec<u8> = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]
        .iter().flat_map(|x| x.to_le_bytes()).collect();
    let idx: Vec<u8> = [0u16, 1, 2].iter()
        .flat_map(|x| x.to_le_bytes()).collect();
    let mut bin = Vec::new();
    let mut views = Vec::new();
    for data in [&pos, &warna.to_vec(), &idx] {
        while bin.len() % 4 != 0 { bin.push(0); }
        views.push(format!(
            "{{\"buffer\":0,\"byteOffset\":{},\"byteLength\":{}}}",
            bin.len(), data.len()));
        bin.extend_from_slice(data);
    }
    let json = format!(
        "{{\"asset\":{{\"version\":\"2.0\"}},\"scene\":0,\
         \"scenes\":[{{\"nodes\":[0]}}],\
         \"nodes\":[{{\"name\":\"segitiga\",\"mesh\":0}}],\
         \"meshes\":[{{\"name\":\"segitiga\",\"primitives\":[{{\
         \"attributes\":{{\"POSITION\":0,\"COLOR_0\":1}},\
         \"indices\":2}}]}}],\
         \"accessors\":[\
         {{\"bufferView\":0,\"componentType\":5126,\"count\":3,\
         \"type\":\"VEC3\",\"min\":[0,0,0],\"max\":[1,1,0]}},\
         {{\"bufferView\":1,\"componentType\":{component},\
         \"count\":3,\"type\":\"{ty}\",\"normalized\":true}},\
         {{\"bufferView\":2,\"componentType\":5123,\"count\":3,\
         \"type\":\"SCALAR\"}}],\
         \"bufferViews\":[{}],\
         \"buffers\":[{{\"byteLength\":{}}}]}}",
        views.join(","), bin.len());
    let mut json = json.into_bytes();
    while json.len() % 4 != 0 { json.push(b' '); }
    while bin.len() % 4 != 0 { bin.push(0); }
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let mut out = Vec::new();
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}

#[test]
fn glb_import_color0_ubyte_vec4_normalized() {
    // Merah, hijau, biru penuh; alpha 128/255/0 diabaikan.
    let warna: [u8; 12] = [255, 0, 0, 128, 0, 255, 0, 255,
                           0, 0, 255, 0];
    let glb = glb_segitiga_warna(5121, "VEC4", &warna);
    let back = import::from_glb(&glb).unwrap();
    let m = &back[0].mesh;
    assert_eq!(m.vertex_colors.len(), 3);
    assert!(dekat(m.vertex_colors[0], [1.0, 0.0, 0.0], 1e-9),
            "{:?}", m.vertex_colors);
    assert!(dekat(m.vertex_colors[1], [0.0, 1.0, 0.0], 1e-9));
    assert!(dekat(m.vertex_colors[2], [0.0, 0.0, 1.0], 1e-9));
}

#[test]
fn glb_import_color0_ushort_vec3_normalized() {
    let nilai: [u16; 9] = [65535, 32768, 0, 0, 65535, 16384,
                           8192, 0, 65535];
    let warna: Vec<u8> = nilai.iter()
        .flat_map(|x| x.to_le_bytes()).collect();
    let glb = glb_segitiga_warna(5123, "VEC3", &warna);
    let back = import::from_glb(&glb).unwrap();
    let m = &back[0].mesh;
    assert_eq!(m.vertex_colors.len(), 3);
    assert!(dekat(m.vertex_colors[0],
                  [1.0, 32768.0 / 65535.0, 0.0], 1e-9),
            "{:?}", m.vertex_colors);
    assert!(dekat(m.vertex_colors[1],
                  [0.0, 1.0, 16384.0 / 65535.0], 1e-9));
    assert!(dekat(m.vertex_colors[2],
                  [8192.0 / 65535.0, 0.0, 1.0], 1e-9));
}
