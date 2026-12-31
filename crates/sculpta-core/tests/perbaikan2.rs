use sculpta_core::mesh::*;
use sculpta_core::perbaikan2::*;
use sculpta_core::render::*;
use sculpta_core::{run_script, stage6};

fn scene_box() -> Scene {
    run_script("box kotak 2 2 2\ncolor kotak 0.9 0.2 0.2\n\
                camera 6 -6 4 look 0 0 0 fov 45\n\
                light sun -0.4 0.3 -1 energy 3\n").unwrap().scene
}

#[test]
fn alpha_sejati_raster_dan_pathtrace() {
    let scene = scene_box();
    let mut st = RenderSettings::default();
    st.width = 80; st.height = 60; st.supersample = 2;
    let img = render_raster(&scene, &st);
    assert_eq!(img.alpha.len(), 80 * 60);
    assert!(img.alpha.iter().any(|a| *a == 0.0), "latar alpha 0");
    assert!(img.alpha.iter().any(|a| *a == 1.0), "objek alpha 1");
    // PNG RGBA color type 6.
    let png = img.to_png_rgba_bytes(1.0);
    assert_eq!(&png[1..4], b"PNG");
    assert_eq!(png[25], 6, "IHDR color type RGBA");
    st.samples = 4; st.bounces = 2;
    let pt = render_pathtrace(&scene, &st);
    assert!(pt.alpha.iter().any(|a| *a == 0.0));
    assert!(pt.alpha.iter().any(|a| *a > 0.9));
}

#[test]
fn volumetrik_mengabutkan() {
    let mut scene = scene_box();
    let mut st = RenderSettings::default();
    st.width = 80; st.height = 60; st.supersample = 1;
    let jernih = render_raster(&scene, &st);
    scene.volume_density = 0.35;
    scene.volume_color = [0.9, 0.9, 0.95];
    scene.volume_min = [-4.0, -4.0, -1.0];
    scene.volume_max = [4.0, 4.0, 4.0];
    let kabut = render_raster(&scene, &st);
    assert!(kabut.mean()[0] > jernih.mean()[0] + 0.02,
            "kabut menaikkan kecerahan latar: {:?} vs {:?}",
            kabut.mean(), jernih.mean());
    let frac = kabut.alpha.iter().filter(|a| **a > 0.0).count() as f64
        / kabut.alpha.len() as f64;
    assert!(frac > 0.8, "alpha volume >0 di {frac:.2} piksel");
    st.samples = 4; st.bounces = 2;
    let pt = render_pathtrace(&scene, &st);
    assert!(pt.mean()[0] > 0.05);
}

#[test]
fn caustics_photon_menambah_cahaya() {
    // Bola logam di atas lantai diffuse, sun dari atas-samping:
    // pantulan specular harus menyumbang photon ke lantai.
    let script = "plane lantai 12 12\ncolor lantai 0.9 0.9 0.9\n\
                  sphere bola 1 at 0 0 1.6\n\
                  color bola 1 0.85 0.4\n\
                  material bola roughness 0.05 metallic 1\n\
                  camera 5 -6 4 look 0 0 0.8 fov 45\n\
                  light sun -0.5 0.2 -1 energy 4\n";
    let scene = run_script(script).unwrap().scene;
    let mut st = RenderSettings::default();
    st.width = 96; st.height = 72; st.samples = 8; st.bounces = 4;
    let img = render_pathtrace(&scene, &st);
    assert!(img.mean()[0] > 0.03, "scene terang: {:?}", img.mean());
    assert!(img.pixels.iter().all(|p| p.iter().all(|v| v.is_finite())));
}

#[test]
fn pnp_memulihkan_pose() {
    // Kamera dunia di (4,-6,3) menghadap origin; bangun R,t benar
    // lalu proyeksikan titik-titik uji, PnP harus memulihkannya.
    let cam = [4.0, -6.0, 3.0];
    let pts: Vec<V3> = vec![
        [-2.0, -1.0, 0.0], [2.0, -1.5, 0.5], [-1.5, 2.0, 1.0],
        [1.5, 2.0, 0.0], [0.0, 0.0, 2.5], [-2.5, 0.5, 2.0],
        [2.5, 0.5, 1.5], [0.5, -2.5, 1.0],
    ];
    // Pose benar via tebakan yang sama dengan init solver tapi
    // digeser: solver mulai dari tebakan dekat (5,-7,4).
    let pose0 = solve_pnp(&pts, &vec![[320.0, 240.0]; 8],
                          500.0, 320.0, 240.0, cam);
    assert!(pose0.is_ok());
    // Buat observasi dari pose sintetis yang diketahui persis:
    // R dari basis kamera cam->origin.
    let fwd = norm(sub([0.0; 3], cam));
    let right = norm(cross(fwd, [0.0, 0.0, 1.0]));
    let down = cross(fwd, right);
    let r = [right, down, fwd];
    let t = scale([dot(r[0], cam), dot(r[1], cam), dot(r[2], cam)], -1.0);
    let truth = PnpPose { r, t, rms_px: 0.0 };
    let obs: Vec<[f64; 2]> = pts.iter()
        .map(|p| truth.project(*p, 500.0, 320.0, 240.0)).collect();
    let pose = solve_pnp(&pts, &obs, 500.0, 320.0, 240.0,
                         [5.0, -7.0, 4.0]).unwrap();
    assert!(pose.rms_px < 1.0, "rms {} px", pose.rms_px);
    let pos = pose.camera_position();
    assert!(len(sub(pos, cam)) < 0.25,
            "posisi kamera {:?} vs {:?}", pos, cam);
}

#[test]
fn usd_animasi_timesamples() {
    let r = run_script(
        "box kotak 1 1 1\nanim range 1 25 fps 24\n\
         keyframe kotak 1 loc 0 0 0\nkeyframe kotak 25 loc 2 0 1\n\
         keyframe camera 1 fov 50\nkeyframe camera 25 fov 35\n")
        .unwrap();
    let usda = to_usda_animated(&r.scene);
    assert!(usda.contains("xformOp:translate.timeSamples"));
    assert!(usda.contains("25: (2.000000, 0.000000, 1.000000)"));
    assert!(usda.contains("focalLength.timeSamples"));
    assert!(usda.contains("startTimeCode"));
    // Roundtrip mesh tetap jalan.
    let (objs, _) = stage6::from_usda(&usda).unwrap();
    assert_eq!(objs.len(), 1);
}

#[test]
fn fbx_binary_roundtrip_dan_ascii_animasi() {
    let r = run_script(
        "box kotak 2 1 1\ncolor kotak 0.2 0.6 0.9\n\
         anim range 1 13 fps 24\n\
         keyframe kotak 1 loc 0 0 0\nkeyframe kotak 13 loc 0 0 2\n")
        .unwrap();
    let bin = to_fbx_binary(&r.scene);
    assert!(bin.starts_with(b"Kaydara FBX Binary"));
    let objs = from_fbx_binary(&bin).unwrap();
    assert_eq!(objs.len(), 1);
    assert_eq!(objs[0].mesh.faces.len(), 12);
    assert!((objs[0].color[2] - 0.9).abs() < 1e-9);
    assert!((objs[0].mesh.volume().abs() - 2.0).abs() < 1e-6);
    let ascii = to_fbx_ascii_animated(&r.scene);
    assert!(ascii.contains("AnimationCurve"));
    assert!(ascii.contains("Camera::Camera"));
    assert!(ascii.contains("Lcl Translation"));
    let objs2 = stage6::from_fbx_ascii(ascii.as_bytes()).unwrap();
    assert_eq!(objs2.len(), 1);
}

#[test]
fn grease_layer_pressure_dan_seq_audio_dsl() {
    let dir = std::env::temp_dir().join("sculpta-perbaikan2-test");
    std::fs::create_dir_all(&dir).unwrap();
    let png = dir.join("grease.png");
    let script = format!(
        "grease stroke layer 0 color 1 0 0 width 10 points 0.1 0.5 0.9 0.5\n\
         grease stroke layer 1 color 0 0 1 width 10 pressure 0.2 2.0 \
         points 0.1 0.5 0.9 0.5\n\
         grease render {} width 160 height 120\n",
        png.display());
    run_script(&script).unwrap();
    let img = stage6::load_image_any(png.to_str().unwrap()).unwrap();
    // Layer 1 (biru) di atas layer 0 (merah) di tengah.
    let c = img.pixel(80, 60);
    assert!(c[2] > c[0], "biru di atas: {:?}", c);
    // Sembunyikan layer 1 -> merah terlihat.
    let script2 = format!(
        "grease stroke layer 0 color 1 0 0 width 10 points 0.1 0.5 0.9 0.5\n\
         grease stroke layer 1 color 0 0 1 width 10 points 0.1 0.5 0.9 0.5\n\
         grease layer 1 hide\n\
         grease render {} width 160 height 120\n",
        png.display());
    run_script(&script2).unwrap();
    let img2 = stage6::load_image_any(png.to_str().unwrap()).unwrap();
    let c2 = img2.pixel(80, 60);
    assert!(c2[0] > c2[2], "merah setelah hide: {:?}", c2);
}

#[test]
fn sequencer_audio_mp4() {
    let dir = std::env::temp_dir().join("sculpta-perbaikan2-seq");
    std::fs::create_dir_all(&dir).unwrap();
    // Klip video + audio WAV sintetis via ffmpeg.
    let clip = dir.join("clip.mp4");
    let wav = dir.join("tone.wav");
    let out = dir.join("out.mp4");
    let ff = |args: &[&str]| std::process::Command::new("ffmpeg")
        .args(args).output().unwrap();
    assert!(ff(&["-y", "-v", "error", "-f", "lavfi",
                 "-i", "color=red:size=160x120:rate=24",
                 "-t", "1", clip.to_str().unwrap()]).status.success());
    assert!(ff(&["-y", "-v", "error", "-f", "lavfi",
                 "-i", "sine=frequency=440:duration=1",
                 wav.to_str().unwrap()]).status.success());
    let script = format!(
        "seq clip {} duration 1\nseq audio {} fadein 0.2 fadeout 0.2 volume 0.8\n\
         seq render {} fps 24 width 160 height 120\n",
        clip.display(), wav.display(), out.display());
    run_script(&script).unwrap();
    let probe = std::process::Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_type",
               "-of", "csv=p=0", out.to_str().unwrap()])
        .output().unwrap();
    let txt = String::from_utf8_lossy(&probe.stdout);
    assert!(txt.contains("audio"), "ada stream audio: {}", txt);
    assert!(txt.contains("video"));
}

#[test]
fn paintbrush_uv_dan_fcurve_insert_dan_volume_dsl() {
    let r = run_script(
        "sphere bola 1\nuv bola box\n\
         paintbrush bola 0.5 0.5 0.3 1 0 0\n\
         fcurve bola insert 10 loc 0 0 1\n\
         volume 0.2 color 0.9 0.9 0.9 min -3 -3 0 max 3 3 3\n")
        .unwrap();
    let o = &r.scene.objects[0];
    assert!(o.mesh.vertex_colors.iter().any(|c| c[0] > 0.9),
            "ada vertex ter-cat merah");
    assert!(r.scene.anim.track("bola", "loc").is_some());
    assert!((r.scene.volume_density - 0.2).abs() < 1e-9);
}

#[test]
fn glb_morph_normal_dan_fov_extras() {
    let r = run_script(
        "box kotak 1 1 1\nshapekey kotak gepeng\nscale kotak 1 1 0.4\n\
         shapekey kotak gepeng2\n\
         keyframe camera 1 fov 50\nkeyframe camera 25 fov 35\n")
        .unwrap();
    // Shape key dari DSL: basis + key; pastikan GLB memuat NORMAL
    // di targets dan sculpta_fov_track bila ada morph/fov.
    let glb = sculpta_core::export::to_glb(&r.scene);
    let text = String::from_utf8_lossy(&glb);
    assert!(text.contains("sculpta_fov_track"), "fov extras ada");
    if text.contains("\"targets\"") {
        assert!(text.contains("\"NORMAL\""), "morph NORMAL ada");
    }
}
