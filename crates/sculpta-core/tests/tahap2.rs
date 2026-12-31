use sculpta_core::{audit, export, import, ops, prim, run_script};
use std::f64::consts::PI;

fn closed(script: &str) -> sculpta_core::RunResult {
    let r = run_script(script).unwrap();
    for o in &r.scene.objects {
        let a = audit(&o.mesh);
        assert!(a.is_closed_manifold(), "{}: {}", o.name, a.summary());
    }
    r
}

#[test]
fn extrude_plane_jadi_solid_dan_inset() {
    let r = closed("plane p 4 4\nextrude p 1\n");
    assert!((r.scene.objects[0].mesh.volume() - 16.0).abs() < 1e-9);
    let r = closed("plane p 4 4\nextrude p 1\ninset p 0.5\nextrude p 0.5\n");
    // 16 + alas atas 3x3x0.5
    assert!((r.scene.objects[0].mesh.volume() - 20.5).abs() < 1e-9);
    // Extrude ke dalam (negatif) pada box.
    let r = closed("box b 4 4 2\nextrude b -0.5\n");
    assert!((r.scene.objects[0].mesh.volume() - 24.0).abs() < 1e-9);
}

#[test]
fn bevel_mengurangi_volume_tetap_manifold() {
    let r = closed("box b 2 2 2\nbevel b 0.2\n");
    let v = r.scene.objects[0].mesh.volume();
    assert!(v < 8.0 && v > 6.5, "vol {}", v);
    let r = closed("box b 2 2 2\nbevel b 0.2 3\n");
    let v = r.scene.objects[0].mesh.volume();
    assert!(v < 8.0 && v > 6.5, "vol {}", v);
    // Bevel setelah inset+extrude (kasus yang dulu gagal).
    closed("plane p 4 4\nextrude p 1\ninset p 0.5\nextrude p 0.5\nbevel p 0.1 2\n");
}

#[test]
fn subdivide_dan_subdivision() {
    let r = closed("box b 2 2 2\nsubdivide b 2\n");
    assert_eq!(r.scene.objects[0].mesh.faces.len(), 12 * 16);
    assert!((r.scene.objects[0].mesh.volume() - 8.0).abs() < 1e-9);
    let r = closed("box b 2 2 2\nsubdivision b 2\n");
    let v = r.scene.objects[0].mesh.volume();
    assert!(v < 8.0 && v > 2.6, "vol halus {}", v); // CC standar: kubus level 2 = 2,801 (sudut valensi-3 tertarik)
}

#[test]
fn loopcut_dan_knife() {
    let r = closed("box b 2 2 2\nloopcut b z 0.3\n");
    assert!((r.scene.objects[0].mesh.volume() - 8.0).abs() < 1e-6);
    assert!(r.scene.objects[0].mesh.faces.len() > 12);
    let r = closed("box b 2 2 2\nknife b 1 1 0 0 0 0\n");
    assert!((r.scene.objects[0].mesh.volume() - 8.0).abs() < 1e-6);
    assert!(run_script("box b 2 2 2\nloopcut b z 99\n").is_err());
}

#[test]
fn modifier_mirror_array_solidify_displace() {
    let r = closed("box b 1 2 2 at 0.5 0 0\nmirror b x 0\n");
    assert!((r.scene.objects[0].mesh.volume() - 8.0).abs() < 1e-9);
    let r = closed("box b 1 1 1\narray b 5 1.5 0 0\n");
    assert!((r.scene.objects[0].mesh.volume() - 5.0).abs() < 1e-9);
    let r = closed("plane p 3 3\nsolidify p 0.2\n");
    assert!((r.scene.objects[0].mesh.volume() - 1.8).abs() < 1e-9);
    let r = closed("sphere s 1 32 16\ndisplace s 0.05 3\n");
    assert!(r.scene.objects[0].mesh.volume() > 3.5);
}

#[test]
fn screw_dan_kurva_bezier() {
    // Profil persegi diputar 360 -> cincin torus persegi.
    let r = closed("plane p 1 2 at 1.5 0 0\nrotate p 90 0 0\nscrew p 360 64 0\n");
    let v = r.scene.objects[0].mesh.volume();
    // Penampang 1x2, jari-jari tengah 1.5: V = 2 * (pi*(2^2-1^2)) = 6pi
    assert!((v - 6.0 * PI).abs() < 0.1, "vol screw {}", v);
    // Screw parsial dengan kenaikan (pegas persegi).
    closed("plane p 1 1 at 1.5 0 0\nrotate p 90 0 0\nscrew p 270 48 2\n");
    let r = closed("curve c -3 0 0 -3 3 1 3 -3 2 3 0 3 40 0.25 12\n");
    assert!(r.scene.objects[0].mesh.volume() > 0.5);
}

#[test]
fn teks_3d_manifold() {
    let r = closed("text t 2 0.4 HALO 123\n");
    assert!(r.scene.objects[0].mesh.volume() > 0.0);
    closed("text t 1 0.3 ABCDEFGHIJKLMNOPQRSTUVWXYZ\n");
    assert!(run_script("text t 1 0.3 halo~\n").is_err());
}

#[test]
fn uv_dan_export_ber_uv() {
    let r = closed("box b 2 2 2\nuv b box\n");
    let o = &r.scene.objects[0];
    assert_eq!(o.mesh.uvs.len(), o.mesh.vertices.len());
    let obj = export::to_obj(&r.scene, "x.mtl");
    assert!(obj.contains("vt ") && obj.contains("f 1/1/"));
    let glb = export::to_glb(&r.scene);
    assert!(String::from_utf8_lossy(&glb).contains("TEXCOORD_0"));
    let r = closed("plane p 2 2\nuv p planar 0.5\nsolidify p 0.1\n");
    assert_eq!(r.scene.objects.len(), 1);
}

#[test]
fn import_roundtrip_obj_stl_glb() {
    let r = closed("box b 2 3 4\ncolor b 0.2 0.4 0.9\nuv b box\nsphere s 1 24 12 at 5 0 0\n");
    // OBJ
    let obj = export::to_obj(&r.scene, "x.mtl");
    let mtl = export::to_mtl(&r.scene);
    let objs = import::from_obj(&obj, Some(&mtl)).unwrap();
    assert_eq!(objs.len(), 2);
    assert!(audit(&objs[0].mesh).is_closed_manifold());
    assert!((objs[0].mesh.volume() - 24.0).abs() < 1e-4);
    assert_eq!(objs[0].color, [0.2, 0.4, 0.9]);
    assert_eq!(objs[0].mesh.uvs.len(), objs[0].mesh.vertices.len());
    // STL binary
    let stl = export::to_stl_binary(&r.scene);
    let objs = import::from_stl(&stl, "gabungan").unwrap();
    assert_eq!(objs.len(), 1);
    assert!(audit(&objs[0].mesh).is_closed_manifold());
    // STL ASCII
    let ascii = b"solid t\n facet normal 0 0 1\n  outer loop\n   vertex 0 0 0\n   vertex 1 0 0\n   vertex 0 1 0\n  endloop\n endfacet\nendsolid t\n";
    let objs = import::from_stl(ascii, "t").unwrap();
    assert_eq!(objs[0].mesh.faces.len(), 1);
    // GLB
    let glb = export::to_glb(&r.scene);
    let objs = import::from_glb(&glb).unwrap();
    assert_eq!(objs.len(), 2);
    for o in &objs {
        assert!(audit(&o.mesh).is_closed_manifold(), "{}", o.name);
    }
    assert!((objs[0].mesh.volume() - 24.0).abs() < 1e-3,
            "vol glb {}", objs[0].mesh.volume());
    assert_eq!(objs[0].mesh.uvs.len(), objs[0].mesh.vertices.len());
}

#[test]
fn undo_redo_dan_rollback() {
    let r = run_script("box a 1 1 1\nbox b 1 1 1\nundo\n").unwrap();
    assert_eq!(r.scene.objects.len(), 1);
    let r = run_script("box a 1 1 1\nbox b 1 1 1\nundo\nredo\n").unwrap();
    assert_eq!(r.scene.objects.len(), 2);
    let r = run_script("box a 2 2 2\nmove a 5 0 0\nundo\n").unwrap();
    let c = r.scene.objects[0].mesh.centroid();
    assert!(c[0].abs() < 1e-9);
    // Langkah merusak ditolak + rollback (error menyebut rollback).
    let err = run_script("box a 2 2 2\nscale a 1 1 0\nbevel a 5\n")
        .err().unwrap_or_default();
    assert!(err.contains("rollback") || err.contains("bevel"), "{}", err);
}

#[test]
fn ukur_snap_grid_unit_koleksi() {
    let r = run_script(
        "box a 1 1 1\nbox b 1 1 1 at 3 4 0\nbox c 1 1 1 at 3 0 0\ndistance a b\nangle b a c\n")
        .unwrap();
    assert!(r.log.iter().any(|l| l.contains("distance a b = 5.0000")),
            "{:?}", r.log);
    assert!(r.log.iter().any(|l| l.contains("angle b a c = 53.13")),
            "{:?}", r.log);

    let r = run_script("box a 1 1 1 at 0.13 0.37 0\nsnap a 0.25\n").unwrap();
    let c = r.scene.objects[0].mesh.centroid();
    assert!((c[0] - 0.25).abs() < 1e-9 && (c[1] - 0.25).abs() < 1e-9);

    let r = run_script("grid 0.5\nbox a 1 1 1 at 0.3 0.8 0\n").unwrap();
    let c = r.scene.objects[0].mesh.centroid();
    assert!((c[0] - 0.5).abs() < 1e-9 && (c[1] - 1.0).abs() < 1e-9);

    let r = run_script("unit mm\nbox a 2000 1000 500\n").unwrap();
    assert!((r.scene.objects[0].mesh.volume() - 1.0).abs() < 1e-9);

    let r = run_script(
        "box a 1 1 1\ncollection a Bangunan\nhide a\nlist\nshow a\n").unwrap();
    assert_eq!(r.scene.objects[0].collection, "Bangunan");
    assert!(r.scene.objects[0].visible);
    assert!(r.log.iter().any(|l| l.contains("tersembunyi")));
}

#[test]
fn api_ops_langsung() {
    let mut m = prim::box_mesh("b", 2.0, 2.0, 2.0);
    ops::bevel(&mut m, 0.2, 2).unwrap();
    assert!(audit(&m).is_closed_manifold());
    ops::uv_unwrap(&mut m, "box", 1.0).unwrap();
    assert_eq!(m.uvs.len(), m.vertices.len());
    let t = ops::text3d("t", "OK", 1.0, 0.3).unwrap();
    assert!(audit(&t).is_closed_manifold());
}
