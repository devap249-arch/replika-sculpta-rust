//! Tes integrasi DSL perbaikan kekurangan tahap 1-4:
//! subdivision CC, bevel busur, seleksi face, textstroke,
//! texture PPM, denoise, IK, dan MP4 via FFmpeg eksternal.
use sculpta_core::{audit, run_script};
use std::path::PathBuf;

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir()
        .join(format!("sculpta-perbaikan-{}-{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn dsl_subdivision_cc_dan_bevel_busur() {
    let r = run_script("box b 2 2 2\nsubdivision b 2 cc\n").unwrap();
    let m = &r.scene.objects[0].mesh;
    assert!(audit(m).is_closed_manifold());
    // CC standar sejati: kubus level 2 volume eksak ~2,801
    // (sudut valensi-3 tertarik kuat; bukan digelembungkan).
    assert!((m.volume() - 2.801).abs() < 0.05, "volume CC {}", m.volume());
    let r = run_script("box b 2 2 2\nbevel b 0.2 4\n").unwrap();
    let m = &r.scene.objects[0].mesh;
    assert!(audit(m).is_closed_manifold());
    assert!(m.volume() < 8.0 && m.volume() > 7.0, "vol {}", m.volume());
}

#[test]
fn dsl_extrude_inset_seleksi_face_dan_grup() {
    // Face 0,1 = muka atas kubus (prim box): extrude 0.5 -> +2 volume.
    let r = run_script("box b 2 2 2\nextrude b 0.5 face 0,1\n").unwrap();
    let m = &r.scene.objects[0].mesh;
    assert!(audit(m).is_closed_manifold(), "{}", audit(m).summary());
    assert!((m.volume() - 10.0).abs() < 0.6, "vol {}", m.volume());
    assert!(run_script("box b 2 2 2\nextrude b 0.5 face 99\n").is_err());
    assert!(run_script("box b 2 2 2\ninset b 0.2 group tidakada\n").is_err());
}

#[test]
fn dsl_textstroke_dan_texture_ppm() {
    let r = run_script("textstroke t 2 0.3 SCULPTA 2\n").unwrap();
    assert!(audit(&r.scene.objects[0].mesh).is_closed_manifold());

    let d = tmpdir("ppm");
    let ppm = d.join("cek.ppm");
    // PPM P6 2x2: merah hijau / biru putih.
    let mut bytes = b"P6\n2 2\n255\n".to_vec();
    bytes.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]);
    std::fs::write(&ppm, bytes).unwrap();
    let script = format!(
        "box b 2 2 2\nuv b box\ntexture b image {} 1\nrender {}/r.png raster 64 48 aa 1\n",
        ppm.display(), d.display());
    let r = run_script(&script).unwrap();
    assert!(std::path::Path::new(&format!("{}/r.png", d.display())).exists());
    assert!(matches!(r.scene.objects[0].texture,
                     sculpta_core::mesh::Texture::Image { .. }));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn dsl_render_denoise_dan_opsi() {
    let d = tmpdir("denoise");
    let script = format!(
        "sphere s 1 24 12 at 0 0 1\nplane p 8 8\nlight sun -0.4 0.3 -1 energy 3\n\
         render {}/pt.png pathtrace 96 72 samples 8 denoise 1.0\n\
         render {}/r.png raster 96 72 aa 1 shadow-size 1024 ao-radius 0.8\n",
        d.display(), d.display());
    run_script(&script).unwrap();
    assert!(d.join("pt.png").exists() && d.join("r.png").exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn dsl_ik_dan_keyframe_bone_loc() {
    let r = run_script(
        "box lengan 0.4 0.4 4 at 0 0 2\n\
         bone bahu 0 0 0 0 0 2\nbone siku 0 0 2 0 0 4 parent bahu\n\
         weight lengan bahu bottom 1\nweight lengan siku top 1 smooth 0.5\n\
         anim range 1 24 fps 24\n\
         ik bahu siku 2.5 0 2.5 frame 12\n\
         keyframe bone bahu 12 loc 0.2 0 0\n\
         evaluate 12\n").unwrap();
    assert!(r.scene.anim.track("bone:bahu", "rot").is_some());
    assert!(r.scene.anim.track("bone:siku", "rot").is_some());
    assert!(r.scene.anim.track("bone:bahu", "boneloc").is_some());
}

#[test]
fn dsl_renderanim_mp4_via_ffmpeg() {
    let d = tmpdir("mp4");
    let script = format!(
        "anim range 1 6 fps 12\nbox b 1 1 1 at 0 0 0.5\n\
         keyframe b 1 rot 0 0 0\nkeyframe b 6 rot 0 0 90\n\
         renderanim {}/frame 1 6 160 120 aa 1 fps 12 gif {}/a.gif mp4 {}/a.mp4\n",
        d.display(), d.display(), d.display());
    let ffmpeg_ada = std::process::Command::new("ffmpeg")
        .arg("-version").output().map(|o| o.status.success())
        .unwrap_or(false);
    if ffmpeg_ada {
        let r = run_script(&script).unwrap();
        assert!(r.log.iter().any(|l| l.contains("mp4") && l.contains("ffmpeg")),
                "{:?}", r.log);
        let mp4 = std::fs::read(d.join("a.mp4")).unwrap();
        assert!(mp4.len() > 1000);
        assert_eq!(&mp4[4..8], b"ftyp");
        // Verifikasi codec via ffprobe bila ada.
        if let Ok(o) = std::process::Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "v:0",
                   "-show_entries", "stream=codec_name,width,height,nb_frames",
                   "-of", "csv=p=0"])
            .arg(d.join("a.mp4")).output() {
            let s = String::from_utf8_lossy(&o.stdout).to_string();
            assert!(s.contains("h264"), "ffprobe: {}", s);
            assert!(s.contains("160") && s.contains("120"), "ffprobe: {}", s);
        }
    } else {
        // Tanpa ffmpeg: error jelas, PNG/GIF tetap ada.
        let err = run_script(&script).err().unwrap();
        assert!(err.contains("ffmpeg tidak ditemukan"), "{}", err);
        assert!(d.join("frame-0001.png").exists());
        assert!(d.join("a.gif").exists());
    }
    let _ = std::fs::remove_dir_all(&d);

    // Simulasikan ffmpeg tidak ada lewat env SCULPTA_FFMPEG
    // (di tes yang sama supaya tidak balapan env antar-thread).
    let d = tmpdir("mp4no");
    std::env::set_var("SCULPTA_FFMPEG", "ffmpeg-tidak-ada-sculpta-xyz");
    let script = format!(
        "anim range 1 3 fps 12\nbox b 1 1 1 at 0 0 0.5\n\
         renderanim {}/frame 1 3 80 60 aa 1 fps 12 gif {}/a.gif mp4 {}/a.mp4\n",
        d.display(), d.display(), d.display());
    let hasil = run_script(&script);
    std::env::remove_var("SCULPTA_FFMPEG");
    let err = hasil.err().unwrap();
    assert!(err.contains("ffmpeg tidak ditemukan"), "{}", err);
    assert!(d.join("frame-0001.png").exists(), "PNG harus tetap ada");
    assert!(d.join("a.gif").exists(), "GIF harus tetap ada");
    let _ = std::fs::remove_dir_all(&d);
}
