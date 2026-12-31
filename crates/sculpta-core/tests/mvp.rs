use sculpta_core::{audit, export, prim, run_script};
use std::f64::consts::PI;

#[test]
fn primitif_manifold_dan_volume() {
    let b = prim::box_mesh("b", 2.0, 3.0, 4.0);
    assert!(audit(&b).is_closed_manifold());
    assert!((b.volume() - 24.0).abs() < 1e-9);

    let c = prim::cylinder("c", 1.0, 2.0, 64);
    assert!(audit(&c).is_closed_manifold());
    assert!((c.volume() - PI * 2.0).abs() < 0.02);

    let s = prim::sphere("s", 1.0, 48, 24);
    assert!(audit(&s).is_closed_manifold());
    assert!((s.volume() - 4.0/3.0*PI).abs() < 0.05);

    let t = prim::torus("t", 2.0, 0.5, 48, 24);
    assert!(audit(&t).is_closed_manifold());
    assert!((t.volume() - 2.0*PI*PI*2.0*0.25).abs() < 0.2);

    let cone = prim::cone("k", 1.0, 3.0, 64);
    assert!(audit(&cone).is_closed_manifold());
    assert!((cone.volume() - PI).abs() < 0.02);
}

#[test]
fn plane_terbuka_terdeteksi() {
    let p = prim::plane("p", 2.0, 2.0);
    let a = audit(&p);
    assert!(!a.is_closed_manifold());
    assert_eq!(a.open_edges, 4);
}

#[test]
fn boolean_difference_lubang() {
    let r = run_script("box balok 4 4 2\ncylinder lubang 0.8 4 48\ndifference hasil balok lubang\n").unwrap();
    let o = &r.scene.objects[0];
    let a = audit(&o.mesh);
    assert!(a.is_closed_manifold(), "{}", a.summary());
    let expected = 32.0 - PI * 0.64 * 2.0;
    assert!((a.volume - expected).abs() < 0.05, "vol {} vs {}", a.volume, expected);
}

#[test]
fn boolean_union_dan_intersect() {
    let r = run_script("box a 2 2 2\nbox b 2 2 2 at 1 0 0\nunion u a b\n").unwrap();
    let a = audit(&r.scene.objects[0].mesh);
    assert!(a.is_closed_manifold(), "{}", a.summary());
    assert!((a.volume - 12.0).abs() < 1e-6, "vol {}", a.volume);

    let r = run_script("box a 2 2 2\nbox b 2 2 2 at 1 0 0\nintersect i a b\n").unwrap();
    let a = audit(&r.scene.objects[0].mesh);
    assert!(a.is_closed_manifold(), "{}", a.summary());
    assert!((a.volume - 4.0).abs() < 1e-6, "vol {}", a.volume);
}

#[test]
fn dsl_transform_warna_duplicate() {
    let r = run_script(
        "box kotak 1 1 1\nmove kotak 5 0 0\nrotate kotak 0 0 45\nscale kotak 2 1 1\ncolor kotak 1 0 0\nduplicate kotak salinan\nmove salinan 0 3 0\ncheck\n"
    ).unwrap();
    assert_eq!(r.scene.objects.len(), 2);
    assert_eq!(r.scene.objects[0].color, [1.0, 0.0, 0.0]);
    for o in &r.scene.objects {
        assert!(audit(&o.mesh).is_closed_manifold());
        assert!((o.mesh.volume() - 2.0).abs() < 1e-9);
    }
}

#[test]
fn dsl_error_jelas() {
    assert!(run_script("box a 1 1\n").is_err());
    assert!(run_script("ngawur a 1\n").is_err());
    assert!(run_script("move tidakada 1 0 0\n").is_err());
    assert!(run_script("box a 1 1 1\nbox a 1 1 1\n").is_err());
}

#[test]
fn export_format_valid() {
    let r = run_script("box kotak 2 2 2\ncolor kotak 0.2 0.4 0.9\n").unwrap();
    let obj = export::to_obj(&r.scene, "x.mtl");
    assert!(obj.contains("o kotak") && obj.contains("g kotak") && obj.contains("f "));
    assert!(export::to_mtl(&r.scene).contains("newmtl kotak"));

    let stl = export::to_stl_binary(&r.scene);
    assert_eq!(stl.len(), 84 + 12 * 50);
    assert_eq!(u32::from_le_bytes(stl[80..84].try_into().unwrap()), 12);

    let glb = export::to_glb(&r.scene);
    assert_eq!(&glb[0..4], b"glTF");
    let total = u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize;
    assert_eq!(total, glb.len());
}
