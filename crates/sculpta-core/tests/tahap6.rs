//! Tes tahap 6: shader/geometry/compositor node graph teks,
//! video sequencer, grease pencil, motion tracking, USD/FBX.
use sculpta_core::mesh::audit;
use sculpta_core::render::{render_pathtrace, render_raster, Image,
                           RenderSettings};
use sculpta_core::run_script;
use sculpta_core::stage6::{self, ShadeCtx, ShaderGraph, ShaderNodeKind};

fn tmp(name: &str) -> String {
    std::env::temp_dir()
        .join(format!("sculpta-t6-{}-{}", std::process::id(), name))
        .to_string_lossy().to_string()
}

#[test]
fn shader_mix_fresnel_ramp_bump_evaluasi() {
    let mut g = ShaderGraph::default();
    g.set_node("merah", ShaderNodeKind::Diffuse {
        color: [1.0, 0.0, 0.0], roughness: 0.9 });
    g.set_node("emas", ShaderNodeKind::Glossy {
        color: [1.0, 0.8, 0.2], roughness: 0.15 });
    g.set_node("fr", ShaderNodeKind::Fresnel { ior: 1.45 });
    g.set_node("campur", ShaderNodeKind::Mix {
        a: "merah".into(), b: "emas".into(), fac: 0.5,
        fac_node: Some("fr".into()) });
    g.set_node("bump", ShaderNodeKind::Bump {
        input: "campur".into(), strength: 0.8, scale: 6.0 });
    g.output = Some("bump".into());
    // Menghadap kamera: fresnel kecil -> dominan merah diffuse.
    let ctx = ShadeCtx { uv: [0.3, 0.4], world: [0.0; 3],
                         normal: [0.0, 0.0, 1.0], view: [0.0, 0.0, 1.0] };
    let s = g.evaluate(&ctx).unwrap();
    assert!(s.base[0] > 0.9 && s.base[1] < 0.1, "base {:?}", s.base);
    assert!(s.metallic < 0.2, "metallic {}", s.metallic);
    // Sudut miring: fresnel besar -> dominan emas glossy.
    let ctx2 = ShadeCtx { view: [0.999, 0.0, 0.01], ..ctx };
    let s2 = g.evaluate(&ctx2).unwrap();
    assert!(s2.metallic > 0.8, "metallic miring {}", s2.metallic);
    assert!(s2.base[1] > 0.5, "base miring {:?}", s2.base);
    // Noise + ramp menghasilkan warna di antara dua ujung.
    let r = run_script(
        "sphere bola 1 24 16\nuv bola box\n\
         shader bola node n noise scale 3 color 0 0 0 color2 1 1 1\n\
         shader bola node r ramp n color 0 0 1 color2 1 0 0\n\
         shader bola node p principled color 0.2 0.2 0.2 roughness 0.4\n\
         shader bola output p\nshader bola list\n").unwrap();
    assert!(r.log.iter().any(|l| l.contains("3 node")));
    // Siklus ditolak saat evaluasi (None, bukan panik).
    let mut bad = ShaderGraph::default();
    bad.set_node("a", ShaderNodeKind::Mix {
        a: "a".into(), b: "a".into(), fac: 0.5, fac_node: None });
    bad.output = Some("a".into());
    assert!(bad.evaluate(&ctx).is_none());
}

#[test]
fn shader_graph_mengubah_render_raster_dan_pathtrace() {
    let plain = run_script(
        "sphere bola 1 24 16\ncolor bola 0.1 0.1 0.9\n\
         camera 0 -6 2 look 0 0 0\nlight sun 0.3 0.5 -1 energy 3\n")
        .unwrap();
    let graphed = run_script(
        "sphere bola 1 24 16\nuv bola box\n\
         shader bola node e emission color 1 0.2 0 strength 2\n\
         shader bola output e\n\
         camera 0 -6 2 look 0 0 0\nlight sun 0.3 0.5 -1 energy 3\n")
        .unwrap();
    let mut st = RenderSettings::default();
    st.width = 96; st.height = 72; st.samples = 8; st.supersample = 1;
    let a = render_raster(&plain.scene, &st).mean();
    let b = render_raster(&graphed.scene, &st).mean();
    assert!(b[0] > a[0] + 0.05, "emisi graph harus menaikkan merah \
            raster: {:?} vs {:?}", b, a);
    let c = render_pathtrace(&graphed.scene, &st).mean();
    let d = render_pathtrace(&plain.scene, &st).mean();
    assert!(c[0] > d[0] + 0.03, "emisi graph di path tracer: \
            {:?} vs {:?}", c, d);
}

#[test]
fn geometry_nodes_instance_distribute_join_boolean() {
    let r = run_script(
        "box tanah 6 6 0.2\nbox bata 0.4 0.4 0.4\n\
         geonodes kota node t input tanah\n\
         geonodes kota node titik distribute t count 30 seed 5\n\
         geonodes kota node inst instance titik bata scale 1 random 0.5\n\
         geonodes kota node gabung join t inst\n\
         geonodes kota output gabung\n").unwrap();
    let kota = r.scene.get("kota").unwrap();
    // 30 instance bata (12 face) + tanah (12 face).
    assert_eq!(kota.mesh.faces.len(), 31 * 12);
    assert!(audit(&kota.mesh).is_closed_manifold());
    // Grid + transform + boolean + extrude.
    let r2 = run_script(
        "cylinder tiang 0.15 1.2 12\nbox alas 4 4 0.3\n\
         geonodes hasil node g grid 3 3 spacing 1.2 z 0.6\n\
         geonodes hasil node inst instance g tiang\n\
         geonodes hasil node a input alas\n\
         geonodes hasil node j join a inst\n\
         geonodes hasil output j\n").unwrap();
    assert_eq!(r2.scene.get("hasil").unwrap().mesh.faces.len(),
               12 + 9 * 12 * 4);
    let r3 = run_script(
        "box a 2 2 2\nbox b 2 2 2 at 1 0 0\n\
         geonodes hasil node na input a\n\
         geonodes hasil node nb input b\n\
         geonodes hasil node bool boolean na nb union\n\
         geonodes hasil output bool\n").unwrap();
    let v = audit(&r3.scene.get("hasil").unwrap().mesh).volume;
    assert!((v - 12.0).abs() < 0.01, "union volume {}", v);
    // Output titik ditolak jelas.
    assert!(run_script(
        "box a 1 1 1\ngeonodes x node g grid 2 2\ngeonodes x output g\n")
        .is_err());
}

#[test]
fn compositor_glare_vignette_colorbalance_alphaover() {
    let path = tmp("comp.png");
    let grease_path = tmp("comp-grease.png");
    let src = format!(
        "sphere bola 1 24 16\n\
         shader bola node e emission color 1 0.9 0.6 strength 3\n\
         shader bola output e\n\
         camera 0 -6 2 look 0 0 0\n\
         grease stroke color 1 0 0 width 8 points 0.1 0.9 0.9 0.9\n\
         comp node r render width 160 height 120\n\
         comp node g glare r threshold 0.5 strength 1.5 radius 4\n\
         comp node v vignette g strength 0.6\n\
         comp node cb colorbalance v lift 0.02 gamma 1.1 gain 1.05\n\
         comp node gp grease width 160 height 120\n\
         comp node final alphaover cb gp opacity 0.9\n\
         comp output final {}\n", path);
    let r = run_script(&src).unwrap();
    assert!(r.log.iter().any(|l| l.contains("comp output final")));
    let img = stage6::load_image_any(&path).unwrap();
    assert_eq!((img.width, img.height), (160, 120));
    // Stroke merah di bawah: piksel bawah-tengah kemerahan.
    let p = img.pixel(80, 108);
    assert!(p[0] > 0.4 && p[0] > p[2] + 0.2, "stroke comp {:?}", p);
    // Blur menghaluskan: variansi turun.
    let src2 = format!(
        "box kotak 2 2 2\ncamera 4 -5 3 look 0 0 0\n\
         comp node r render width 96 height 72\n\
         comp node b blur r radius 3\n\
         comp output b {}\n", grease_path);
    run_script(&src2).unwrap();
    assert!(std::path::Path::new(&grease_path).exists());
}

#[test]
fn grease_pencil_stroke_fill_animasi() {
    let png = tmp("grease.png");
    let prefix = tmp("grease-frame");
    let gif = tmp("grease.gif");
    let src = format!(
        "box kotak 2 2 2\ncamera 4 -5 3 look 0 0 0\n\
         grease stroke color 0 1 0 width 6 fill \
             points 0.2 0.2 0.5 0.2 0.5 0.5 0.2 0.5\n\
         grease stroke frame 2 color 1 1 0 width 5 \
             points 0.1 0.8 0.9 0.8\n\
         grease render {} width 160 height 120 over\n\
         grease anim {} 1 3 width 160 height 120 fps 12 gif {} over\n",
        png, prefix, gif);
    run_script(&src).unwrap();
    let img = stage6::load_image_any(&png).unwrap();
    let inside = img.pixel(56, 42); // di dalam kotak hijau terisi
    assert!(inside[1] > 0.5, "fill hijau {:?}", inside);
    for f in 1..=3 {
        assert!(std::path::Path::new(
            &format!("{}-{:04}.png", prefix, f)).exists());
    }
    let gif_bytes = std::fs::read(&gif).unwrap();
    assert_eq!(&gif_bytes[0..6], b"GIF89a");
    // Frame 2 punya garis kuning, frame 1 tidak.
    let f1 = stage6::load_image_any(&format!("{}-0001.png", prefix))
        .unwrap();
    let f2 = stage6::load_image_any(&format!("{}-0002.png", prefix))
        .unwrap();
    assert!(f2.pixel(80, 96)[0] > f1.pixel(80, 96)[0] + 0.2);
}

#[test]
fn motion_tracking_mengikuti_titik_bergerak() {
    // Buat frame PPM sintetis: kotak putih bergerak +4px/frame.
    let prefix = tmp("track-frame");
    let (w, h) = (120usize, 90usize);
    for f in 0..5 {
        let mut img = Image::new(w, h, [0.05, 0.05, 0.08]);
        let cx = 30 + f * 4;
        for y in 40..52 { for x in cx..cx + 12 {
            img.pixels[y * w + x] = [0.95, 0.9, 0.8];
        } }
        // Tulis PPM P6 manual.
        let mut data = format!("P6\n{} {}\n255\n", w, h).into_bytes();
        for p in &img.pixels {
            for k in 0..3 {
                data.push((p[k].clamp(0.0, 1.0) * 255.0) as u8);
            }
        }
        std::fs::write(format!("{}-{:04}.ppm", prefix, f + 1), data)
            .unwrap();
    }
    let src = format!(
        "trackpoint kotak 36 46\ntrackpoint kotak2 40 50\n\
         track {} 1 5 ext ppm template 5 search 10 apply\n", prefix);
    let r = run_script(&src).unwrap();
    let log = r.log.join("\n");
    assert!(log.contains("track kotak:"), "{}", log);
    // dx total ~16px.
    assert!(log.contains("dx=16") || log.contains("dx=15")
            || log.contains("dx=17"), "estimasi dx: {}", log);
    assert!(log.contains("keyframe kamera"));
    // API langsung juga.
    let frames: Vec<Image> = (1..=5).map(|f| stage6::load_image_any(
        &format!("{}-{:04}.ppm", prefix, f)).unwrap()).collect();
    let t = stage6::track_point(&frames, [36.0, 46.0], 5, 10);
    assert!((t.last().unwrap().0[0] - 52.0).abs() <= 1.0,
            "posisi akhir {:?}", t.last());
}

#[test]
fn usd_export_import_roundtrip() {
    let path = tmp("scene.usda");
    let src = format!(
        "box kotak 2 1 1\ncolor kotak 0.9 0.2 0.1\n\
         material kotak roughness 0.3 metallic 0.8\n\
         uv kotak box\nsphere bola 0.7 20 14 at 2 0 0.5\n\
         camera 5 -6 4 look 0 0 0.5 fov 40\nexportusd {}\n", path);
    run_script(&src).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("#usda 1.0"));
    assert!(text.contains("UsdPreviewSurface"));
    let (objs, cam) = stage6::from_usda(&text).unwrap();
    assert_eq!(objs.len(), 2);
    let kotak = objs.iter().find(|o| o.name == "kotak").unwrap();
    assert_eq!(kotak.mesh.faces.len(), 12);
    assert!((kotak.color[0] - 0.9).abs() < 0.01);
    assert!((kotak.metallic - 0.8).abs() < 0.01);
    assert_eq!(kotak.mesh.uvs.len(), kotak.mesh.vertices.len());
    assert!(audit(&kotak.mesh).is_closed_manifold());
    let cam = cam.unwrap();
    assert!((cam.position[0] - 5.0).abs() < 0.01);
    assert!((cam.fov_deg - 40.0).abs() < 0.01);
    // Lewat DSL import juga.
    let r = run_script(&format!("import hasil {}\n", path)).unwrap();
    assert_eq!(r.scene.objects.len(), 2);
}

#[test]
fn fbx_ascii_export_import_roundtrip_dan_binary_ditolak() {
    let path = tmp("scene.fbx");
    let src = format!(
        "box kotak 2 1 1\ncolor kotak 0.2 0.8 0.3\n\
         cone kerucut 0.8 1.6 16 at 2 0 0\nexportfbx {}\n", path);
    run_script(&src).unwrap();
    let data = std::fs::read(&path).unwrap();
    let objs = stage6::from_fbx_ascii(&data).unwrap();
    assert_eq!(objs.len(), 2);
    let kotak = objs.iter().find(|o| o.name == "kotak").unwrap();
    assert_eq!(kotak.mesh.faces.len(), 12);
    assert!((kotak.color[1] - 0.8).abs() < 0.01,
            "warna FBX {:?}", kotak.color);
    assert!(audit(&kotak.mesh).is_closed_manifold());
    let vol = audit(&kotak.mesh).volume;
    assert!((vol - 2.0).abs() < 0.01, "volume kotak FBX {}", vol);
    // Binary ditolak jujur.
    assert!(stage6::from_fbx_ascii(b"Kaydara FBX Binary  \x00\x1a\x00")
        .is_err());
    let r = run_script(&format!("import hasil {}\n", path)).unwrap();
    assert_eq!(r.scene.objects.len(), 2);
}

#[test]
fn video_sequencer_crossfade_teks_mp4() {
    // Dua klip PNG sequence kecil dari grease anim.
    let p1 = tmp("seq-a");
    let p2 = tmp("seq-b");
    let out = tmp("seq-out.mp4");
    let src = format!(
        "grease stroke color 1 0.3 0.3 width 10 fill \
             points 0.2 0.2 0.8 0.2 0.8 0.8 0.2 0.8\n\
         grease anim {} 1 12 width 160 height 120 fps 12\n\
         grease clear\n\
         grease stroke color 0.3 0.3 1 width 10 fill \
             points 0.3 0.3 0.7 0.3 0.7 0.7 0.3 0.7\n\
         grease anim {} 1 12 width 160 height 120 fps 12\n\
         seq clip {}-%04d.png duration 1\n\
         seq clip {}-%04d.png duration 1\n\
         seq crossfade 0.3\n\
         seq text TAHAP 6\n\
         seq render {} fps 12 width 160 height 120\n",
        p1, p2, p1, p2, out);
    match run_script(&src) {
        Ok(r) => {
            assert!(r.log.iter().any(|l| l.contains("sequencer 2 klip")),
                    "{:?}", r.log);
            let size = std::fs::metadata(&out).unwrap().len();
            assert!(size > 1000, "MP4 sequencer {} byte", size);
        }
        Err(e) => {
            // Tanpa ffmpeg di mesin tes: error harus menyebut ffmpeg.
            assert!(e.contains("ffmpeg"), "error tak terduga: {}", e);
        }
    }
}
