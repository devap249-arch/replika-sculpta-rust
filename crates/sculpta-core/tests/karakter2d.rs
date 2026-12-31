//! Tes karakter 2D di adegan 3D: alpha, unlit, keyframe
//! tekstur, billboard, subtitle, cache, bloom, fog, loop.
use sculpta_core::karakter2d::*;
use sculpta_core::render::*;
use sculpta_core::{anim, run_script};

fn settings(w: usize, h: usize) -> RenderSettings {
    RenderSettings { width: w, height: h, supersample: 1,
                     samples: 16, bounces: 3, caustic_photons: 0,
                     ..Default::default() }
}

fn tmp_png(name: &str, w: usize, h: usize,
           px: Vec<[f64; 4]>) -> String {
    let dir = std::env::temp_dir().join("sculpta-karakter-test");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    let bytes: Vec<u8> = px.iter().flat_map(|p| {
        [0, 1, 2, 3].map(|k| (p[k].clamp(0.0, 1.0) * 255.0)
            .round() as u8)
    }).collect();
    std::fs::write(&path, encode_png_rgba(w, h, &bytes)).unwrap();
    path.to_string_lossy().to_string()
}

/// Kiri merah pekat, kanan transparan.
fn png_setengah() -> String {
    let (w, h) = (64, 64);
    let px: Vec<[f64; 4]> = (0..w * h).map(|i| {
        if i % w < w / 2 { [1.0, 0.1, 0.1, 1.0] }
        else { [0.0, 1.0, 0.0, 0.0] }
    }).collect();
    tmp_png("setengah.png", w, h, px)
}

fn png_warna(name: &str, c: [f64; 4]) -> String {
    tmp_png(name, 32, 32, vec![c; 32 * 32])
}

#[test]
fn alpha_tembus_raster_dan_pathtrace() {
    let png = png_setengah();
    let script = format!(
        "box latar 8 0.2 5 at 0 2 1.5\n\
         color latar 0.1 0.2 0.95\n\
         material latar unlit on\n\
         sprite karakter {png} 2 2 at 0 0 0 unlit\n\
         camera 0 -6 1.2 look 0 0 1 fov 42\n\
         light sun 0 0.3 -1 energy 3\n");
    let r = run_script(&script).unwrap();
    for img in [render_raster(&r.scene, &settings(160, 120)),
                render_pathtrace(&r.scene, &settings(160, 120))] {
        // Kiri karakter merah, kanan tembus ke latar biru.
        let kiri = img.pixel(62, 60);
        let kanan = img.pixel(98, 60);
        assert!(kiri[0] > kiri[2] * 2.0, "kiri merah: {:?}", kiri);
        assert!(kanan[2] > kanan[0] * 2.0,
                "kanan tembus biru: {:?}", kanan);
    }
}

#[test]
fn alpha_bayangan_mengikuti_bentuk() {
    // Lingkaran pekat di tengah, sudut transparan: bayangan di
    // lantai lebih kecil daripada sprite kotak pekat penuh.
    let (w, h) = (64, 64);
    let lingkaran: Vec<[f64; 4]> = (0..w * h).map(|i| {
        let (x, y) = ((i % w) as f64 - 32.0, (i / w) as f64 - 32.0);
        if x * x + y * y < 20.0 * 20.0 {
            [0.9, 0.2, 0.2, 1.0]
        } else { [0.0, 0.0, 0.0, 0.0] }
    }).collect();
    let png_ling = tmp_png("lingkaran.png", w, h, lingkaran);
    let png_kotak = png_warna("kotak.png", [0.9, 0.2, 0.2, 1.0]);
    let buat = |png: &str| {
        let r = run_script(&format!(
            "plane lantai 24 24\n\
             color lantai 0.85 0.85 0.85\n\
             sprite karakter {png} 2 2 at 0 0 0\n\
             camera 0 -7 4.5 look 0 0.8 0.4 fov 45\n\
             light sun 0 0.45 -1 energy 3.5\n")).unwrap();
        render_raster(&r.scene, &settings(192, 144))
    };
    // Kegelapan rata-rata area bayangan di belakang sprite.
    let gelap = |img: &Image| {
        let mut s = 0.0;
        for y in 30..62 { for x in 66..126 {
            let p = img.pixel(x, y);
            s += p[0] + p[1] + p[2];
        } }
        s
    };
    let (a, b) = (gelap(&buat(&png_ling)), gelap(&buat(&png_kotak)));
    assert!(a > b * 1.05,
            "bayangan lingkaran harus lebih kecil/terang: {} vs {}",
            a, b);
}

#[test]
fn unlit_warna_persis_dan_tidak_terpengaruh_lampu() {
    let png = png_warna("kulit.png", [0.85, 0.55, 0.35, 1.0]);
    let buat = |lampu: &str| {
        let r = run_script(&format!(
            "sprite karakter {png} 2 2 at 0 0 0 unlit\n\
             camera 0 -6 1.2 look 0 0 1 fov 42\n{lampu}")).unwrap();
        render_raster(&r.scene, &settings(96, 72))
    };
    let terang = buat("light sun 0 0.3 -1 energy 5\n");
    let gelap = buat("light sun 0 -1 -0.2 energy 0.05\n");
    // Byte PNG tengah = warna gambar asli (217,140,89).
    let bytes = terang.to_srgb_bytes(1.0);
    let i = (36 * 96 + 48) * 3;
    assert!((bytes[i] as i32 - 217).abs() <= 2
        && (bytes[i + 1] as i32 - 140).abs() <= 2
        && (bytes[i + 2] as i32 - 89).abs() <= 2,
        "unlit harus persis warna asli: {:?}",
        &bytes[i..i + 3]);
    let (a, b) = (terang.pixel(48, 36), gelap.pixel(48, 36));
    assert!((a[0] - b[0]).abs() < 1e-9
        && (a[1] - b[1]).abs() < 1e-9,
        "lampu berubah unlit tetap: {:?} {:?}", a, b);
}

#[test]
fn keyframe_tekstur_ganti_per_frame() {
    let merah = png_warna("ekspresi-merah.png", [1.0, 0.1, 0.1, 1.0]);
    let biru = png_warna("ekspresi-biru.png", [0.1, 0.2, 1.0, 1.0]);
    let r = run_script(&format!(
        "sprite karakter {merah} 2 2 at 0 0 0 unlit\n\
         camera 0 -6 1.2 look 0 0 1 fov 42\n\
         keyframe karakter 1 texture {merah}\n\
         keyframe karakter 10 texture {biru}\n")).unwrap();
    let f1 = anim::evaluate(&r.scene, 5.0);
    let f2 = anim::evaluate(&r.scene, 10.0);
    let a = render_raster(&f1, &settings(96, 72)).pixel(48, 36);
    let b = render_raster(&f2, &settings(96, 72)).pixel(48, 36);
    assert!(a[0] > a[2] * 2.0, "frame 5 merah: {:?}", a);
    assert!(b[2] > b[0] * 2.0, "frame 10 biru: {:?}", b);
}

#[test]
fn billboard_selalu_menghadap_kamera() {
    let png = png_warna("bb.png", [1.0, 0.15, 0.15, 1.0]);
    let buat = |bb: &str| {
        // Kamera dari samping (+X): sprite biasa terlihat gepeng.
        let r = run_script(&format!(
            "sprite karakter {png} 2 2 at 0 0 0 unlit {bb}\n\
             camera 6 0 1.2 look 0 0 1 fov 42\n")).unwrap();
        let img = render_raster(&r.scene, &settings(160, 120));
        img.pixels.iter()
            .filter(|p| p[0] > p[2] * 2.0 && p[0] > 0.05).count()
    };
    let (gepeng, bb) = (buat(""), buat("billboard"));
    assert!(bb > gepeng * 8 && bb > 800,
            "billboard dari samping tetap lebar: {} vs {}",
            bb, gepeng);
}

#[test]
fn subtitle_srt_outline_dan_waktu() {
    let subs = parse_srt(
        "1\n00:00:00,000 --> 00:00:01,500\nHalo <i>dunia</i>\n\n\
         2\n00:00:02,000 --> 00:00:03,000\nBaris kedua\n").unwrap();
    assert_eq!(subs.len(), 2);
    assert_eq!(subs[0].2, "Halo dunia");
    let font = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf";
    if !std::path::Path::new(font).exists() { return; }
    let dir = std::env::temp_dir().join("sculpta-karakter-test");
    let srt = dir.join("uji.srt");
    std::fs::write(&srt,
        "1\n00:00:00,000 --> 00:00:02,000\nHalo dunia\n").unwrap();
    let r = run_script(&format!(
        "box kotak 2 2 2 at 0 0 1\n\
         camera 0 -6 1.5 look 0 0 1\n\
         subtitle {} font {font} size 28\n",
        srt.to_string_lossy())).unwrap();
    let mut img = render_raster(&r.scene, &settings(320, 240));
    assert!(draw_subtitle(&mut img, &r.scene, 1.0));
    // Ada piksel putih (isi) dan hitam (outline) di area bawah.
    let (mut putih, mut hitam) = (0, 0);
    for y in 180..240 { for x in 0..320 {
        let p = img.pixel(x, y);
        if p[0] > 1.5 { putih += 1; }
        if p[0] < 0.01 && p[1] < 0.01 { hitam += 1; }
    } }
    assert!(putih > 50 && hitam > 50,
            "subtitle putih+outline: {} {}", putih, hitam);
    // Teks terbaca: piksel putih menyebar lebar (bukan gumpalan
    // di satu sudut) dan mask font berukuran wajar.
    let font_bytes = std::fs::read(font).unwrap();
    let (tw, th, mask) = sculpta_core::perbaikan2_media::
        rasterize_text_ttf(&font_bytes, "Halo dunia", 28.0).unwrap();
    assert!(tw > 100 && tw < 220 && th > 20 && th < 50,
            "mask teks wajar: {}x{}", tw, th);
    let kolom: Vec<usize> = (0..tw).filter(|&x|
        (0..th).any(|y| mask[y * tw + x] > 0.5)).collect();
    assert!(*kolom.last().unwrap() - kolom[0] > 90,
            "huruf menyebar: {:?}", kolom.first());
    // Di luar waktu subtitle tidak digambar.
    let mut img2 = render_raster(&r.scene, &settings(320, 240));
    assert!(!draw_subtitle(&mut img2, &r.scene, 5.0));
}

#[test]
fn cache_signature_dan_renderanim_reuse() {
    let r = run_script(
        "box kotak 1 1 1 at 0 0 0.5\ncamera 0 -6 2 look 0 0 0.5\n")
        .unwrap();
    let a = anim::evaluate(&r.scene, 1.0);
    let b = anim::evaluate(&r.scene, 2.0);
    assert_eq!(scene_signature(&a), scene_signature(&b));
    // Beda tekstur kecil (kedip) harus mengubah signature.
    let png_a = png_warna("sig-a.png", [1.0, 0.1, 0.1, 1.0]);
    let mut px = vec![[1.0, 0.1, 0.1, 1.0]; 32 * 32];
    px[500] = [0.0, 0.0, 0.0, 1.0];
    let png_b = tmp_png("sig-b.png", 32, 32, px);
    let sa = run_script(&format!(
        "sprite k {png_a} 1 1 unlit\n")).unwrap().scene;
    let sb = run_script(&format!(
        "sprite k {png_b} 1 1 unlit\n")).unwrap().scene;
    assert_ne!(scene_signature(&sa), scene_signature(&sb));
    let mut c = b.clone();
    c.objects[0].mesh.translate([0.5, 0.0, 0.0]);
    assert_ne!(scene_signature(&a), scene_signature(&c));

    let dir = std::env::temp_dir().join("sculpta-karakter-test");
    let prefix = dir.join("cache-frame").to_string_lossy().to_string();
    let r = run_script(&format!(
        "box kotak 1 1 1 at 0 0 0.5\n\
         camera 0 -6 2 look 0 0 0.5\n\
         renderanim {prefix} 1 6 96 72 cache on\n")).unwrap();
    assert!(r.log.iter().any(|l| l.contains(
        "cache dipakai ulang 5 frame")), "log: {:?}", r.log);
}

#[test]
fn bloom_glare_menambah_pendar() {
    let r = run_script(
        "box lampu 0.6 0.6 0.6 at 0 0 1\n\
         material lampu emission 3 2 1\n\
         camera 0 -6 1.2 look 0 0 1 fov 42\n\
         background 0.01 0.01 0.02\n").unwrap();
    let img = render_raster(&r.scene, &settings(160, 120));
    let glow = sculpta_core::stage6::apply_glare(&img, 0.5, 1.0, 8);
    // Piksel di samping kotak emisi ikut berpendar.
    let (a, b) = (img.pixel(58, 60), glow.pixel(58, 60));
    assert!(b[0] > a[0] + 0.02,
            "bloom menyebar cahaya: {:?} -> {:?}", a, b);
}

#[test]
fn fog_jarak_warna_dan_atur() {
    let buat = |fog: &str| {
        let r = run_script(&format!(
            "box jauh 3 0.5 3 at 0 14 1.5\n\
             color jauh 0.1 0.2 0.9\n\
             material jauh unlit on\n\
             camera 0 -6 1.5 look 0 0 1.5 fov 42\n{fog}")).unwrap();
        render_raster(&r.scene, &settings(128, 96)).pixel(64, 48)
    };
    let tanpa = buat("");
    let kabut = buat("fog 0.9 0.55 0.3 start 5 end 18\n");
    assert!(tanpa[2] > tanpa[0] * 2.0, "tanpa fog biru: {:?}", tanpa);
    assert!(kabut[0] > kabut[2],
            "fog senja menggeser ke oranye: {:?}", kabut);
    // fog_factor: 0 sebelum start, 1 sesudah end.
    let r = run_script("box k 1 1 1\nfog 1 0 0 start 5 end 15\n")
        .unwrap();
    assert_eq!(fog_factor(&r.scene, 3.0), 0.0);
    assert_eq!(fog_factor(&r.scene, 20.0), 1.0);
    assert!(run_script("box k 1 1 1\nfog 1 0 0 start 15 end 5\n")
        .is_err());
}

#[test]
fn loop_variabel_sculpt() {
    let r = run_script(
        "let jarak = 2.5\n\
         for i in 0..4\n\
           box rumah_$i 1 1 1 at ${i * jarak} 0 0.5\n\
         endfor\n\
         repeat 3 as j\n\
           sphere bola_$j 0.3 at $j 3 0.3\n\
         endrepeat\n\
         for a in 0..2\n\
           for b in 0..2\n\
             box petak_${a}_${b} 0.4 0.4 0.4 \
             at ${a * 2} ${b * 2 + 6} 0.2\n\
           endfor\n\
         endfor\n").unwrap();
    let nama: Vec<&str> = r.scene.objects.iter()
        .map(|o| o.name.as_str()).collect();
    assert_eq!(r.scene.objects.len(), 4 + 3 + 4, "{:?}", nama);
    let rumah3 = r.scene.get("rumah_3").unwrap();
    assert!((rumah3.mesh.centroid()[0] - 7.5).abs() < 1e-9);
    assert!(r.scene.get("petak_1_1").is_some());
    // Variabel tidak dikenal = error jelas.
    assert!(run_script("box k $tidakada 1 1\n").is_err());
    assert!(run_script("for i in 0..3\nbox k_$i 1 1 1\n").is_err());
}
