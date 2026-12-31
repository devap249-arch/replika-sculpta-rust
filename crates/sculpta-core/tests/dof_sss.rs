//! Tes blur kedalaman (DOF) + subsurface scattering (SSS).
use sculpta_core::dof_sss::*;
use sculpta_core::render::*;
use sculpta_core::run_script;

fn settings(w: usize, h: usize) -> RenderSettings {
    RenderSettings { width: w, height: h, supersample: 1,
                     samples: 32, bounces: 4, caustic_photons: 0,
                     ..Default::default() }
}

/// Energi gradien horizontal rata-rata (ketajaman gambar).
fn gradien(img: &Image) -> f64 {
    let mut sum = 0.0;
    for y in 0..img.height {
        for x in 1..img.width {
            let a = img.pixel(x - 1, y);
            let b = img.pixel(x, y);
            sum += (a[0] - b[0]).abs() + (a[1] - b[1]).abs()
                + (a[2] - b[2]).abs();
        }
    }
    sum / (img.width * img.height) as f64
}

fn mean_region(img: &Image, x0: usize, x1: usize,
               y0: usize, y1: usize) -> [f64; 3] {
    let mut acc = [0.0; 3];
    let mut n = 0.0;
    for y in y0..y1 { for x in x0..x1 {
        let p = img.pixel(x, y);
        for k in 0..3 { acc[k] += p[k]; }
        n += 1.0;
    } }
    [acc[0] / n, acc[1] / n, acc[2] / n]
}

#[test]
fn coc_nol_di_fokus_tumbuh_di_luar() {
    let tan_v = (50f64.to_radians() / 2.0).tan();
    assert_eq!(coc_radius_px(6.0, 6.0, 0.3, tan_v, 480), 0.0);
    let dekat = coc_radius_px(3.0, 6.0, 0.3, tan_v, 480);
    let jauh = coc_radius_px(12.0, 6.0, 0.3, tan_v, 480);
    assert!(dekat > jauh && jauh > 2.0,
            "CoC depan {} belakang {}", dekat, jauh);
    // Bukaan 0 = pinhole, tidak ada blur di kedalaman mana pun.
    assert_eq!(coc_radius_px(12.0, 6.0, 0.0, tan_v, 480), 0.0);
}

#[test]
fn apply_dof_mengaburkan_latar_bukan_fokus() {
    // Kiri = bidang fokus, kanan = jauh; keduanya checker tajam.
    let (w, h) = (128, 64);
    let mut img = Image::new(w, h, [0.0; 3]);
    let mut depth = vec![6.0; w * h];
    for y in 0..h { for x in 0..w {
        let c = if (x / 4 + y / 4) % 2 == 0 { 1.0 } else { 0.0 };
        img.pixels[y * w + x] = [c, c, c];
        if x >= w / 2 { depth[y * w + x] = 18.0; }
    } }
    let tan_v = (50f64.to_radians() / 2.0).tan();
    let out = apply_dof(&img, &depth, 6.0, 0.6, tan_v);
    let fokus = mean_region(&out, 8, 24, 24, 40);
    let latar = mean_region(&out, 96, 120, 24, 40);
    // Rata-rata sama-sama ~0.5, tapi variasi checker latar runtuh.
    let var = |img: &Image, x0: usize, x1: usize| {
        let m = mean_region(img, x0, x1, 24, 40)[0];
        let mut s = 0.0;
        for y in 24..40 { for x in x0..x1 {
            s += (img.pixel(x, y)[0] - m).powi(2);
        } }
        s / ((x1 - x0) * 16) as f64
    };
    assert!((fokus[0] - 0.5).abs() < 0.1 && (latar[0] - 0.5).abs() < 0.1);
    assert!(var(&out, 8, 24) > 0.15,
            "fokus harus tetap tajam: {}", var(&out, 8, 24));
    assert!(var(&out, 96, 120) < 0.03,
            "latar harus blur: {}", var(&out, 96, 120));
}

const SCENE_DOF: &str = "\
sphere fokus 0.7 32 16 at 0 0 0.7
color fokus 0.9 0.25 0.2
sphere belakang 0.7 32 16 at -1.6 3.5 0.7
color belakang 0.2 0.4 0.95
sphere depan 0.7 32 16 at 1.6 -3.0 0.7
color depan 0.2 0.85 0.3
plane lantai 30 30
color lantai 0.75 0.75 0.75
texture lantai checker 2 0.15 0.15 0.15
camera 0 -7 1.6 look 0 0 0.7 fov 45
light sun -0.4 0.3 -1 energy 3
";

#[test]
fn dof_raster_mengurangi_ketajaman_luar_fokus() {
    let r = run_script(SCENE_DOF).unwrap();
    let tajam = render_raster(&r.scene, &settings(192, 144));
    let mut scene = r.scene.clone();
    scene.camera.focus_distance = 7.0;
    scene.camera.aperture = 0.35;
    let blur = render_raster(&scene, &settings(192, 144));
    assert!(gradien(&blur) < gradien(&tajam) * 0.8,
            "gradien DOF {} vs pinhole {}",
            gradien(&blur), gradien(&tajam));
    // Bola fokus di tengah tetap merah dominan.
    let c = blur.pixel(96, 72);
    assert!(c[0] > c[2] * 1.3, "bola fokus tetap tajam/merah: {:?}", c);
}

#[test]
fn dof_pathtrace_thin_lens_blur() {
    // Sampel banyak: noise Monte Carlo per piksel menutupi
    // perbedaan gradien blur pada sampel kecil.
    let s = RenderSettings { samples: 128, ..settings(128, 96) };
    let r = run_script(SCENE_DOF).unwrap();
    let tajam = render_pathtrace(&r.scene, &s);
    let mut scene = r.scene.clone();
    scene.camera.focus_distance = 7.0;
    scene.camera.aperture = 0.4;
    let blur = render_pathtrace(&scene, &s);
    assert!(gradien(&blur) < gradien(&tajam),
            "gradien PT DOF {} vs pinhole {}",
            gradien(&blur), gradien(&tajam));
    let c = mean_region(&blur, 58, 70, 42, 54);
    assert!(c[0] > c[2], "bola fokus PT tetap merah: {:?}", c);
}

#[test]
fn dsl_camera_dof_dan_material_sss() {
    let r = run_script(
        "sphere bola 1\n\
         camera 0 -6 1.5 look 0 0 1 fov 45 focus 6 aperture 0.2\n\
         material bola sss 0.8 ssscolor 1 0.4 0.2 \
         sssradius 1 0.6 0.4 sssscale 1.5\n").unwrap();
    assert_eq!(r.scene.camera.focus_distance, 6.0);
    assert_eq!(r.scene.camera.aperture, 0.2);
    let o = &r.scene.objects[0];
    assert_eq!(o.sss_strength, 0.8);
    assert_eq!(o.sss_color, [1.0, 0.4, 0.2]);
    assert_eq!(o.sss_radius, [1.0, 0.6, 0.4]);
    assert_eq!(o.sss_scale, 1.5);
    // fstop memetakan ke aperture 0.5/N.
    let r = run_script("box k 1 1 1\ncamera 0 -6 1 fstop 2\n").unwrap();
    assert!((r.scene.camera.aperture - 0.25).abs() < 1e-9);
    // Nilai tidak valid ditolak dengan nomor baris.
    assert!(run_script("box k 1 1 1\ncamera 0 -6 1 fstop 0\n").is_err());
    assert!(run_script("box k 1 1 1\ncamera 0 -6 1 aperture -1\n").is_err());
    assert!(run_script("sphere b 1\nmaterial b sssscale -1\n").is_err());
}

#[test]
fn sss_transmittance_dan_direct() {
    let r = run_script(
        "sphere bola 1\nmaterial bola sss 1 ssscolor 1 0.4 0.2 \
         sssradius 1 0.6 0.4 sssscale 1\n").unwrap();
    let o = &r.scene.objects[0];
    let tipis = sss_transmittance(o, 0.2);
    let tebal = sss_transmittance(o, 2.0);
    assert!(tipis[0] > tebal[0] && tebal[0] > tebal[2],
            "merah menembus lebih jauh dari biru: {:?} {:?}", tipis, tebal);
    // Cahaya dari belakang: tembus berwarna hamburan.
    let belakang = sss_direct(o, [0.9, 0.8, 0.7], [0.0, -1.0, 0.0],
                              [0.0, 1.0, 0.0], 1.0);
    assert!(belakang[0] > 0.1 && belakang[0] > belakang[2] * 2.0,
            "translucency belakang: {:?}", belakang);
    // Sangat tebal: hampir tidak tembus.
    let pekat = sss_direct(o, [0.9, 0.8, 0.7], [0.0, -1.0, 0.0],
                           [0.0, 1.0, 0.0], 30.0);
    assert!(pekat[0] < 1e-6, "tebal pekat: {:?}", pekat);
}

const SCENE_SSS: &str = "\
sphere bola 1 48 24 at 0 0 1
color bola 0.92 0.82 0.72
material bola roughness 0.55 sss 1 ssscolor 1 0.38 0.18 \
sssradius 1 0.6 0.4 sssscale 1.6
camera 0 -6 1.4 look 0 0 1 fov 42
light sun 0.15 -1 -0.25 energy 4
background 0.02 0.02 0.03
";

#[test]
fn sss_raster_cahaya_belakang_menembus() {
    let r = run_script(SCENE_SSS).unwrap();
    let sss = render_raster(&r.scene, &settings(160, 120));
    let mut scene = r.scene.clone();
    scene.objects[0].sss_strength = 0.0;
    let biasa = render_raster(&scene, &settings(160, 120));
    let a = mean_region(&sss, 68, 92, 48, 72);
    let b = mean_region(&biasa, 68, 92, 48, 72);
    assert!(a[0] > b[0] * 1.8 && a[0] > 0.08,
            "SSS raster harus bercahaya tembus: {:?} vs {:?}", a, b);
    assert!(a[0] > a[2] * 1.5, "warna hamburan kemerahan: {:?}", a);
}

#[test]
fn sss_pathtrace_cahaya_belakang_menembus() {
    let r = run_script(SCENE_SSS).unwrap();
    let sss = render_pathtrace(&r.scene, &settings(128, 96));
    let mut scene = r.scene.clone();
    scene.objects[0].sss_strength = 0.0;
    let biasa = render_pathtrace(&scene, &settings(128, 96));
    let a = mean_region(&sss, 54, 74, 38, 58);
    let b = mean_region(&biasa, 54, 74, 38, 58);
    assert!(a[0] > b[0] * 1.5 && a[0] > 0.05,
            "SSS PT harus bercahaya tembus: {:?} vs {:?}", a, b);
    assert!(a[0] > a[2] * 1.4, "warna hamburan PT kemerahan: {:?}", a);
}
