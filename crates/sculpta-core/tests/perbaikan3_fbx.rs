//! Perbaikan putaran 3 (FBX): `to_fbx_binary` harus bisa
//! diimpor Blender sungguhan (struktur node lengkap, array
//! zlib, kamera + animasi loc/rot/scale). Tes ini menulis
//! contoh `out/perbaikan3-scene.fbx` (kotak + bola berwarna +
//! animasi) untuk diverifikasi manual ke Blender headless,
//! dan memastikan roundtrip parser kita (termasuk inflate
//! array terkompresi) tetap benar.
use sculpta_core::mesh::*;
use sculpta_core::perbaikan2::*;
use sculpta_core::run_script;

fn scene_contoh() -> Scene {
    let mut r = run_script(
        "box kotak 2 1 1\n\
         move kotak 0 0 0.5\n\
         color kotak 0.8 0.1 0.1\n\
         material kotak roughness 0.35 metallic 0.2\n\
         sphere bola 0.8 48 32 at 2.5 0 0.8\n\
         color bola 0.1 0.3 0.9\n\
         material bola roughness 0.6 metallic 0\n\
         camera 7 -7 5 look 0 0 0.8 fov 50\n\
         anim range 1 25 fps 24\n\
         keyframe kotak 1 loc 0 0 0 rot 0 0 0 scale 1 1 1\n\
         keyframe kotak 25 loc 0 2 1 rot 0 0 90 scale 1.5 1 1\n\
         keyframe bola 1 loc 0 0 0\n\
         keyframe bola 25 loc 0 0 1.5\n\
         keyframe camera 1 fov 50\n\
         keyframe camera 25 fov 35\n",
    )
    .unwrap();
    // Warna per vertex pada bola (LayerElementColor).
    let bola = r.scene.get_mut("bola").unwrap();
    bola.mesh.vertex_colors = bola
        .mesh
        .vertices
        .iter()
        .map(|v| [0.5 + v[2] * 0.3, 0.4, 0.9])
        .collect();
    r.scene
}

#[test]
fn fbx_binary_struktur_lengkap_dan_roundtrip() {
    let scene = scene_contoh();
    let bin = to_fbx_binary(&scene);
    assert!(bin.starts_with(b"Kaydara FBX Binary"));

    // Node wajib format FBX harus ada (dulu hilang -> Blender
    // gagal impor dengan AttributeError NoneType elems).
    let teks = String::from_utf8_lossy(&bin);
    for wajib in [
        "FBXHeaderExtension",
        "SceneInfo",
        "FileId",
        "GlobalSettings",
        "Documents",
        "References",
        "Definitions",
        "PropertyTemplate",
        "Objects",
        "Geometry",
        "LayerElementNormal",
        "LayerElementUV",
        "LayerElementMaterial",
        "LayerElementColor",
        "Model",
        "Lcl Translation",
        "Lcl Rotation",
        "Lcl Scaling",
        "Material",
        "DiffuseColor",
        "NodeAttribute",
        "AnimationStack",
        "AnimationLayer",
        "AnimationCurveNode",
        "AnimationCurve",
        "KeyTime",
        "KeyValueFloat",
        "Connections",
        "Takes",
    ] {
        assert!(teks.contains(wajib), "node {wajib} hilang");
    }

    // Array besar harus terkompresi zlib: ukuran file jauh di
    // bawah estimasi array mentah tanpa kompresi (vertex f64 +
    // normal/UV/warna f32 + indeks i32 per sudut).
    let mut mentah = 0usize;
    for o in &scene.objects {
        let (v, f) = (o.mesh.vertices.len(), o.mesh.faces.len());
        mentah += v * 24 + f * 12 + f * 12 + v * 8 + f * 12
            + f * 12 + v * 16 + f * 12;
    }
    assert!(
        bin.len() * 4 < mentah * 3,
        "FBX {} byte vs mentah ~{} byte, zlib tampaknya mati",
        bin.len(),
        mentah
    );

    // Simpan contoh untuk verifikasi Blender headless.
    let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../out");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::write(out_dir.join("perbaikan3-scene.fbx"), &bin)
        .unwrap();

    // Roundtrip parser kita (membaca array zlib + transform
    // Model): nama, face, warna, volume, posisi centroid.
    let objs = from_fbx_binary(&bin).unwrap();
    assert_eq!(objs.len(), 2);
    let kotak = objs.iter().find(|o| o.name == "kotak").unwrap();
    let bola = objs.iter().find(|o| o.name == "bola").unwrap();
    assert_eq!(kotak.mesh.faces.len(), 12);
    assert_eq!(bola.mesh.faces.len(),
               scene.get("bola").unwrap().mesh.faces.len());
    assert!((kotak.color[0] - 0.8).abs() < 1e-9);
    assert!((bola.color[2] - 0.9).abs() < 1e-9);
    assert!((kotak.mesh.volume().abs() - 2.0).abs() < 1e-6,
            "volume kotak {}", kotak.mesh.volume());
    let vol_bola = scene.get("bola").unwrap().mesh.volume().abs();
    assert!((bola.mesh.volume().abs() - vol_bola).abs() < 1e-6);
    // Centroid kembali ke posisi dunia semula (transform Model
    // diterapkan parser, bukan geometri relatif pivot mentah).
    let c = kotak.mesh.centroid();
    assert!(len(sub(c, [0.0, 0.0, 0.5])) < 1e-9, "centroid {c:?}");
    let c = bola.mesh.centroid();
    assert!(len(sub(c, [2.5, 0.0, 0.8])) < 1e-6, "centroid {c:?}");
}

#[test]
fn fbx_binary_tanpa_animasi_tetap_lengkap() {
    let r = run_script("box kotak 1 1 1\ncolor kotak 0.2 0.6 0.9\n")
        .unwrap();
    let bin = to_fbx_binary(&r.scene);
    let teks = String::from_utf8_lossy(&bin);
    assert!(teks.contains("GlobalSettings"));
    assert!(teks.contains("Definitions"));
    assert!(!teks.contains("AnimationStack"));
    let objs = from_fbx_binary(&bin).unwrap();
    assert_eq!(objs.len(), 1);
    assert!((objs[0].mesh.volume().abs() - 1.0).abs() < 1e-6);
}
