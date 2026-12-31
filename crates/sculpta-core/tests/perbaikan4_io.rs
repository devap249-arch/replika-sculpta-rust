//! Perbaikan putaran 4 Bagian B: UV per-corner (seam), FBX
//! binary tekstur/skinning/blendshape/easing, GLB skin
//! multi-objek + parenting.
use sculpta_core::anim::{Bone, Ease, ShapeKeySet};
use sculpta_core::mesh::{Object, Scene, Texture};
use sculpta_core::{export, import, perbaikan2, perbaikan3, prim};

fn kubus_seam() -> sculpta_core::Mesh {
    let mut m = prim::box_mesh("kubus", 2.0, 2.0, 2.0);
    m.uv_unwrap_corners("box", 1.0).unwrap();
    m
}

#[test]
fn uv_per_corner_seam_kubus() {
    let m = kubus_seam();
    assert_eq!(m.vertices.len(), 8);
    assert_eq!(m.faces.len(), 12);
    assert!(m.has_face_uvs());
    assert_eq!(m.face_uvs.len(), 12);
    // Vertex bersama antar-muka punya UV beda per muka (seam).
    assert!(m.uv_seam_corner_count() > 0,
            "seam corner = {}", m.uv_seam_corner_count());
    // Fallback per-vertex tetap tersinkron untuk kode lama.
    assert_eq!(m.uvs.len(), m.vertices.len());
    // Tiap muka kubus terproyeksi penuh 0..1 di kedua sumbu.
    for fu in &m.face_uvs {
        for uv in fu {
            assert!((0.0..=1.0).contains(&uv[0]));
            assert!((0.0..=1.0).contains(&uv[1]));
        }
    }
    // Transform per-corner menjaga seam.
    let mut m2 = m.clone();
    m2.uv_transform_corners([0.5, 0.5], [0.25, 0.25], 0.0).unwrap();
    assert!(m2.uv_seam_corner_count() > 0);
    for fu in &m2.face_uvs {
        for uv in fu {
            assert!((0.5..=1.0).contains(&uv[0]), "{uv:?}");
        }
    }
    assert_eq!(m2.uvs.len(), 8);
}

#[test]
fn uv_pack_per_corner_enam_island_kubus() {
    let mut m = kubus_seam();
    let islands = perbaikan3::uv_pack(&mut m, 0.01).unwrap();
    assert_eq!(islands, 6, "kubus box unwrap = 6 island muka");
    for fu in &m.face_uvs {
        for uv in fu {
            assert!((0.0..=1.0).contains(&uv[0]), "{uv:?}");
            assert!((0.0..=1.0).contains(&uv[1]), "{uv:?}");
        }
    }
    assert!(m.uv_seam_corner_count() > 0);
}

#[test]
fn paintbrush_per_corner_jangkau_seam() {
    let mut m = kubus_seam();
    perbaikan3::uv_pack(&mut m, 0.01).unwrap();
    // Cat di tengah island pertama; vertex terjangkau lewat
    // corner mana pun.
    let c = m.face_uvs[0][0];
    let n = perbaikan3::paint_brush_uv_corners(
        &mut m, c, 0.2, [1.0, 0.0, 0.0], [1.0, 1.0, 1.0], 1.0)
        .unwrap();
    assert!(n >= 1);
    assert_eq!(m.vertex_colors.len(), m.vertices.len());
}

#[test]
fn obj_roundtrip_seam_vertex_dibagi() {
    let mut scene = Scene::default();
    scene.objects.push(Object::new("kubus", kubus_seam()));
    let obj = export::to_obj(&scene, "");
    // vt per corner: 12 face x 3.
    assert_eq!(obj.lines().filter(|l| l.starts_with("vt ")).count(),
               36);
    let back = import::from_obj(&obj, None).unwrap();
    assert_eq!(back.len(), 1);
    let m = &back[0].mesh;
    assert_eq!(m.vertices.len(), 8, "vertex tetap dibagi");
    assert!(m.has_face_uvs());
    assert!(m.uv_seam_corner_count() > 0);
    assert_eq!(m.uvs.len(), 8);
}

#[test]
fn glb_roundtrip_seam_dan_usda_facevarying() {
    let mut scene = Scene::default();
    scene.objects.push(Object::new("kubus", kubus_seam()));
    let glb = export::to_glb(&scene);
    let back = import::from_glb(&glb).unwrap();
    assert_eq!(back.len(), 1);
    assert!(back[0].mesh.has_face_uvs(),
            "GLB import membawa face_uvs");
    assert!(back[0].mesh.uv_seam_corner_count() > 0,
            "seam GLB utuh sesudah weld");

    let usda = perbaikan3::to_usda_full(&scene);
    assert!(usda.contains("faceVarying"), "{usda}");
    let back2 = perbaikan3::from_usda_corners(&usda).unwrap();
    assert_eq!(back2.len(), 1);
    assert!(back2[0].mesh.has_face_uvs());
    assert!(back2[0].mesh.uv_seam_corner_count() > 0);
    assert_eq!(back2[0].mesh.vertices.len(), 8);
}

fn scene_fbx_penuh() -> Scene {
    let mut scene = Scene::default();
    scene.anim.fps = 24.0;
    scene.anim.frame_start = 1.0;
    scene.anim.frame_end = 25.0;
    // Objek bertekstur + skin + blendshape.
    let mut mesh = prim::box_mesh("badan", 1.0, 1.0, 2.0);
    mesh.translate([0.0, 0.0, 1.0]);
    mesh.uv_unwrap_corners("box", 1.0).unwrap();
    let basis = mesh.vertices.clone();
    let mut obj = Object::new("badan", mesh);
    obj.color = [0.8, 0.3, 0.2];
    // Tekstur gambar 4x4 merah/kuning.
    let pixels: Vec<[f64; 3]> = (0..16).map(|i| {
        if i % 2 == 0 { [1.0, 0.0, 0.0] } else { [1.0, 1.0, 0.0] }
    }).collect();
    obj.texture = Texture::Image { width: 4, height: 4, pixels,
                                   scale: 1.0 };
    scene.objects.push(obj);
    // Tulang: pinggul -> dada.
    scene.anim.bones.push(Bone {
        name: "pinggul".into(), head: [0.0, 0.0, 0.0],
        tail: [0.0, 0.0, 1.0], parent: None,
    });
    scene.anim.bones.push(Bone {
        name: "dada".into(), head: [0.0, 0.0, 1.0],
        tail: [0.0, 0.0, 2.0], parent: Some("pinggul".into()),
    });
    let w_pinggul: Vec<f64> = basis.iter()
        .map(|v| if v[2] < 1.0 { 1.0 } else { 0.0 }).collect();
    let w_dada: Vec<f64> = basis.iter()
        .map(|v| if v[2] < 1.0 { 0.0 } else { 1.0 }).collect();
    scene.anim.weights.push(("badan".into(), "pinggul".into(),
                             w_pinggul));
    scene.anim.weights.push(("badan".into(), "dada".into(),
                             w_dada));
    // Blendshape: atas melebar.
    let mut key = basis.clone();
    for v in &mut key {
        if v[2] > 1.5 { v[0] *= 1.8; v[1] *= 1.8; }
    }
    scene.anim.shape_keys.push(ShapeKeySet {
        object: "badan".into(), basis,
        keys: vec![("melebar".into(), key)],
        values: vec![("melebar".into(), 0.5)],
    });
    // Animasi easing: objek loc ease-in-out, tulang dada rot
    // ease-out, shapekey linear.
    scene.anim.set_key("badan", "loc", 1.0, vec![0.0, 0.0, 0.0],
                       Ease::EaseInOut);
    scene.anim.set_key("badan", "loc", 25.0, vec![0.0, 0.0, 0.5],
                       Ease::Linear);
    scene.anim.set_key("bone:dada", "rot", 1.0,
                       vec![0.0, 0.0, 0.0], Ease::EaseOut);
    scene.anim.set_key("bone:dada", "rot", 25.0,
                       vec![30.0, 0.0, 0.0], Ease::Linear);
    scene.anim.set_key("badan", "shapekey:melebar", 1.0,
                       vec![0.0], Ease::Linear);
    scene.anim.set_key("badan", "shapekey:melebar", 25.0,
                       vec![1.0], Ease::Linear);
    // Objek kedua: tekstur checker + animasi easing, tanpa skin.
    let mut mesh2 = prim::box_mesh("kotak", 0.8, 0.8, 0.8);
    mesh2.translate([2.0, 0.0, 0.4]);
    mesh2.uv_unwrap_corners("box", 1.0).unwrap();
    let mut kotak = Object::new("kotak", mesh2);
    kotak.color = [0.2, 0.4, 0.9];
    kotak.texture = Texture::Checker { scale: 4.0,
                                       color2: [0.9, 0.9, 0.9] };
    scene.objects.push(kotak);
    scene.anim.set_key("kotak", "loc", 1.0, vec![0.0, 0.0, 0.0],
                       Ease::EaseInOut);
    scene.anim.set_key("kotak", "loc", 25.0, vec![0.0, 1.5, 0.0],
                       Ease::Constant);
    scene.anim.set_key("kotak", "rot", 1.0, vec![0.0, 0.0, 0.0],
                       Ease::EaseIn);
    scene.anim.set_key("kotak", "rot", 25.0, vec![0.0, 0.0, 90.0],
                       Ease::Linear);
    scene
}

#[test]
fn fbx_penuh_tekstur_skin_blendshape_easing() {
    let scene = scene_fbx_penuh();
    let fbx = perbaikan3::to_fbx_binary_full(&scene);
    assert!(fbx.starts_with(b"Kaydara FBX Binary"));
    let text = String::from_utf8_lossy(&fbx);
    for needle in ["Texture", "Video", "Content", "DiffuseColor",
                   "UVMap", "LimbNode", "Skeleton", "Skin",
                   "Cluster", "TransformLink", "BindPose",
                   "BlendShape", "BlendShapeChannel",
                   "DeformPercent", "FullWeights", "pinggul",
                   "dada", "melebar", "badan_texture.png",
                   "kotak_texture.png"] {
        assert!(text.contains(needle), "FBX tanpa {needle}");
    }
    // PNG tertanam (signature PNG di dalam Content).
    assert!(fbx.windows(4).any(|w| w == b"\x89PNG"),
            "PNG tertanam tidak ada");
    // KeyAttrFlags cubic (8|1024|8192|16384 = 25608) hadir.
    let cubic = 25608i32.to_le_bytes();
    assert!(fbx.windows(4).any(|w| w == cubic),
            "flags cubic easing tidak ada");
    // Importer FBX binary sendiri tetap membaca geometrinya.
    let back = perbaikan2::from_fbx_binary(&fbx).unwrap();
    assert!(back.iter().any(|o| o.name == "badan"
                            && !o.mesh.faces.is_empty()),
            "roundtrip FBX: {:?}",
            back.iter().map(|o| &o.name).collect::<Vec<_>>());
    // Contoh untuk verifikasi Blender headless.
    let out_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../out");
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::write(
        out_dir.join("perbaikan4-fbx-tekstur-skin-blendshape.fbx"),
        &fbx).unwrap();
}

#[test]
fn glb_skin_multi_objek_parenting() {
    let mut scene = Scene::default();
    scene.anim.fps = 24.0;
    scene.anim.frame_start = 1.0;
    scene.anim.frame_end = 25.0;
    // Induk non-skin + dua objek ber-skin (subset tulang beda)
    // + anak non-skin dari objek ber-skin kedua.
    let mut induk = Object::new(
        "induk", prim::box_mesh("induk", 0.5, 0.5, 0.5));
    induk.mesh.translate([3.0, 0.0, 0.0]);
    scene.objects.push(induk);
    let mut a = Object::new("lengan_kiri",
                            prim::box_mesh("lengan_kiri", 1.0, 1.0, 2.0));
    a.mesh.translate([-1.0, 0.0, 1.0]);
    scene.objects.push(a);
    let mut b = Object::new("lengan_kanan",
                            prim::box_mesh("lengan_kanan", 1.0, 1.0, 2.0));
    b.mesh.translate([1.0, 0.0, 1.0]);
    scene.objects.push(b);
    let mut anak = Object::new(
        "ujung", prim::box_mesh("ujung", 0.3, 0.3, 0.3));
    anak.mesh.translate([1.0, 0.0, 2.5]);
    scene.objects.push(anak);

    for (name, head, tail, parent) in [
        ("bahu", [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], None),
        ("siku", [0.0, 0.0, 1.0], [0.0, 0.0, 2.0], Some("bahu")),
        ("pergelangan", [0.0, 0.0, 2.0], [0.0, 0.0, 2.5],
         Some("siku")),
    ] {
        scene.anim.bones.push(Bone {
            name: name.into(), head, tail,
            parent: parent.map(|p| p.to_string()),
        });
    }
    // kiri: bahu+siku; kanan: siku+pergelangan (skin beda).
    for (obj, bones) in [("lengan_kiri", ["bahu", "siku"]),
                         ("lengan_kanan", ["siku", "pergelangan"])] {
        let n = scene.get(obj).unwrap().mesh.vertices.len();
        for (i, bone) in bones.iter().enumerate() {
            let w: Vec<f64> = (0..n).map(|vi| {
                if vi % 2 == i { 1.0 } else { 0.0 }
            }).collect();
            scene.anim.weights.push((obj.into(), bone.to_string(), w));
        }
    }
    scene.anim.set_parent("lengan_kiri", Some("induk"));
    scene.anim.set_parent("ujung", Some("lengan_kanan"));
    scene.anim.set_key("bone:siku", "rot", 1.0, vec![0.0; 3],
                       Ease::Linear);
    scene.anim.set_key("bone:siku", "rot", 25.0,
                       vec![45.0, 0.0, 0.0], Ease::Linear);

    let glb = export::to_glb(&scene);
    let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap())
        as usize;
    let root = import::parse_json(
        std::str::from_utf8(&glb[20..20 + json_len]).unwrap())
        .unwrap();
    let nodes = root.get("nodes").unwrap().as_arr();
    let node_by_name = |name: &str| -> Vec<usize> {
        nodes.iter().enumerate()
            .filter(|(_, n)| n.get("name").map(|v| v.as_str())
                    == Some(name))
            .map(|(i, _)| i).collect()
    };
    let children = |i: usize| -> Vec<usize> {
        nodes[i].get("children").map(|c| {
            c.as_arr().iter().map(|v| v.as_num() as usize).collect()
        }).unwrap_or_default()
    };
    // Dua skin terpisah, joint node tidak tumpang tindih.
    let skins = root.get("skins").unwrap().as_arr();
    assert_eq!(skins.len(), 2, "skin per objek");
    let joints_of = |si: usize| -> Vec<usize> {
        skins[si].get("joints").unwrap().as_arr().iter()
            .map(|v| v.as_num() as usize).collect()
    };
    let (j0, j1) = (joints_of(0), joints_of(1));
    assert!(j0.iter().all(|j| !j1.contains(j)),
            "joint skin beda harus node beda: {j0:?} {j1:?}");
    // kiri: bahu+siku (2 joint, bobot penuh -> tanpa dummy);
    // kanan: bahu(leluhur)+siku+pergelangan (3 joint).
    assert_eq!(j0.len(), 2);
    assert_eq!(j1.len(), 3);
    // Node objek menunjuk skin masing-masing.
    let kiri = node_by_name("lengan_kiri")[0];
    let kanan = node_by_name("lengan_kanan")[0];
    assert_eq!(nodes[kiri].get("skin").unwrap().as_num() as usize, 0);
    assert_eq!(nodes[kanan].get("skin").unwrap().as_num() as usize, 1);
    // Hierarki: induk > kiri > joint bahu; kanan > ujung + joint.
    let induk = node_by_name("induk")[0];
    assert!(children(induk).contains(&kiri));
    assert!(children(kiri).contains(&j0[0]),
            "joint akar kiri anak node kiri");
    let ujung = node_by_name("ujung")[0];
    assert!(children(kanan).contains(&ujung));
    assert!(children(kanan).contains(&j1[0]));
    // Joint siku ada di kedua skin sebagai node beda, dan kanal
    // animasi rotasi menarget kedua salinannya.
    let siku_nodes = node_by_name("siku");
    assert_eq!(siku_nodes.len(), 2);
    let anims = root.get("animations").unwrap().as_arr();
    let channels = anims[0].get("channels").unwrap().as_arr();
    let rot_targets: Vec<usize> = channels.iter().filter_map(|c| {
        let t = c.get("target")?;
        if t.get("path").map(|p| p.as_str()) == Some("rotation") {
            t.get("node").map(|n| n.as_num() as usize)
        } else { None }
    }).collect();
    for sn in &siku_nodes {
        assert!(rot_targets.contains(sn),
                "kanal rotasi siku {sn} hilang: {rot_targets:?}");
    }
    // Root scene: induk + kanan + kamera, bukan joint/kiri/ujung.
    let roots: Vec<usize> = root.get("scenes").unwrap().as_arr()[0]
        .get("nodes").unwrap().as_arr().iter()
        .map(|v| v.as_num() as usize).collect();
    assert!(roots.contains(&induk) && roots.contains(&kanan));
    assert!(!roots.contains(&kiri) && !roots.contains(&ujung));
    assert!(j0.iter().chain(j1.iter()).all(|j| !roots.contains(j)));
}

#[test]
fn ease_end_slopes() {
    assert_eq!(Ease::Linear.end_slopes(), (1.0, 1.0));
    assert_eq!(Ease::EaseIn.end_slopes(), (0.0, 3.0));
    assert_eq!(Ease::EaseOut.end_slopes(), (3.0, 0.0));
    assert_eq!(Ease::EaseInOut.end_slopes(), (0.0, 0.0));
    let (a, b) = Ease::Bezier(0.25, 0.1, 0.25, 1.0).end_slopes();
    assert!((a - 0.4).abs() < 1e-9);
    assert!(b.abs() < 1e-9);
}
