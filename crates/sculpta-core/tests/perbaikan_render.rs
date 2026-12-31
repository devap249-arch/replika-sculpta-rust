//! Tes perbaikan render: denoiser à-trous, tekstur gambar PPM,
//! pantulan env map prosedural untuk logam, shadow_size & ao_radius
//! yang bisa diatur.
use sculpta_core::mesh::{Camera, Light, Object, Scene, Texture};
use sculpta_core::prim;
use sculpta_core::render::*;

fn settings(w: usize, h: usize) -> RenderSettings {
    RenderSettings { width: w, height: h, supersample: 1,
                     ..Default::default() }
}

fn lum(p: [f64; 3]) -> f64 { p[0] * 0.3 + p[1] * 0.6 + p[2] * 0.1 }

fn mean_region(img: &Image, x0: usize, x1: usize,
               y0: usize, y1: usize) -> f64 {
    let mut sum = 0.0;
    let mut n = 0usize;
    for y in y0..y1 {
        for x in x0..x1 { sum += lum(img.pixel(x, y)); n += 1; }
    }
    sum / n as f64
}

fn variance_region(img: &Image, x0: usize, x1: usize,
                   y0: usize, y1: usize) -> f64 {
    let m = mean_region(img, x0, x1, y0, y1);
    let mut sum = 0.0;
    let mut n = 0usize;
    for y in y0..y1 {
        for x in x0..x1 {
            sum += (lum(img.pixel(x, y)) - m).powi(2);
            n += 1;
        }
    }
    sum / n as f64
}

#[test]
fn denoise_variansi_turun_tepi_terjaga() {
    // Kiri gelap 0.2, kanan terang 0.8, tepi tajam di tengah,
    // noise seragam ±0.12 per kanal di mana-mana.
    let (w, h) = (96, 64);
    let mut img = Image::new(w, h, [0.0; 3]);
    let mut rng = Rng::seeded(42);
    for y in 0..h {
        for x in 0..w {
            let base = if x < w / 2 { 0.2 } else { 0.8 };
            let mut px = [0.0; 3];
            for k in 0..3 {
                px[k] = base + (rng.f64() * 2.0 - 1.0) * 0.12;
            }
            img.pixels[y * w + x] = px;
        }
    }
    let out = denoise(&img, 1.0);
    // Variansi interior jauh dari tepi turun signifikan.
    let var_before = variance_region(&img, 4, 40, 4, 60);
    let var_after = variance_region(&out, 4, 40, 4, 60);
    assert!(var_after < var_before * 0.25,
            "variansi {} -> {} harus turun >4x", var_before, var_after);
    // Kontras tepi terjaga: kolom-kolom dekat tepi tetap beda jauh.
    let left_edge = mean_region(&out, w / 2 - 4, w / 2, 4, 60);
    let right_edge = mean_region(&out, w / 2, w / 2 + 4, 4, 60);
    assert!(right_edge - left_edge > 0.45,
            "kontras tepi sesudah denoise {} (kiri {} kanan {}), \
             aslinya 0.6", right_edge - left_edge, left_edge, right_edge);
    // Rata-rata keseluruhan kurang lebih dipertahankan.
    assert!((lum(out.mean()) - lum(img.mean())).abs() < 0.02,
            "mean {} -> {}", lum(img.mean()), lum(out.mean()));
    // Strength 0 = salinan apa adanya; default settings mati.
    assert_eq!(denoise(&img, 0.0).pixels, img.pixels);
    let d = RenderSettings::default();
    assert!(!d.denoise && d.denoise_strength == 1.0);
}

#[test]
fn denoise_terintegrasi_pathtrace() {
    // Panel emisi menerangi lantai: cahaya tidak langsung = noise
    // Monte Carlo nyata pada sampel sedikit.
    let mut scene = Scene::default();
    let mut floor = Object::new("lantai", prim::plane("lantai", 10.0, 10.0));
    floor.color = [0.9, 0.9, 0.9];
    scene.objects.push(floor);
    let mut panel_mesh = prim::box_mesh("panel", 3.0, 0.2, 3.0);
    panel_mesh.translate([0.0, 2.5, 1.5]);
    let mut panel = Object::new("panel", panel_mesh);
    panel.emission = [4.0, 3.6, 3.0];
    panel.roughness = 1.0;
    scene.objects.push(panel);
    scene.camera = Camera { position: [0.0, -7.0, 4.0],
                            target: [0.0, 0.0, 0.8],
                            up: [0.0, 0.0, 1.0], fov_deg: 50.0, ..Camera::default() };
    let mut s = settings(64, 48);
    s.samples = 8;
    s.bounces = 5;
    let noisy = render_pathtrace(&scene, &s);
    s.denoise = true;
    let clean = render_pathtrace(&scene, &s);
    assert_ne!(noisy.pixels, clean.pixels);
    // Beda antar-piksel bertetangga (proksi noise) turun.
    let neighbor_diff = |img: &Image| {
        let mut sum = 0.0;
        let mut n = 0usize;
        for y in 0..img.height {
            for x in 0..img.width - 1 {
                sum += (lum(img.pixel(x, y))
                        - lum(img.pixel(x + 1, y))).abs();
                n += 1;
            }
        }
        sum / n as f64
    };
    assert!(neighbor_diff(&clean) < neighbor_diff(&noisy) * 0.8,
            "beda tetangga {} -> {} harus turun",
            neighbor_diff(&noisy), neighbor_diff(&clean));
    // Rata-rata tidak berubah drastis (denoise bukan menggelapkan).
    assert!((lum(clean.mean()) - lum(noisy.mean())).abs()
            < lum(noisy.mean()) * 0.15,
            "mean {} -> {}", lum(noisy.mean()), lum(clean.mean()));
}

fn temp_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "sculpta-perbaikan-render-{}-{}", std::process::id(), name))
}

/// PPM 2x2: baris atas merah|hijau, baris bawah biru|putih.
fn ppm_2x2_p6() -> Vec<u8> {
    let mut data = b"P6\n# komentar header\n2 2\n255\n".to_vec();
    data.extend_from_slice(&[255, 0, 0, 0, 255, 0,
                             0, 0, 255, 255, 255, 255]);
    data
}

#[test]
fn ppm_p6_p3_dan_base_color() {
    let p6 = temp_path("2x2.ppm");
    std::fs::write(&p6, ppm_2x2_p6()).unwrap();
    let tex = load_ppm(p6.to_str().unwrap()).unwrap();
    match &tex {
        Texture::Image { width, height, pixels, scale } => {
            assert_eq!((*width, *height, pixels.len()), (2, 2, 4));
            assert_eq!(*scale, 1.0);
            assert_eq!(pixels[0], [1.0, 0.0, 0.0]);
        }
        other => panic!("harusnya Texture::Image, dapat {:?}", other),
    }
    let mut obj = Object::new("kotak", prim::plane("kotak", 2.0, 2.0));
    obj.color = [1.0, 0.0, 1.0]; // magenta: harus digantikan gambar
    obj.texture = tex;
    let at = |u: f64, v: f64| base_color(&obj, Some([u, v]),
                                          [0.0; 3], None, None);
    // Pusat texel: v=0.75 baris atas, v=0.25 baris bawah.
    assert_eq!(at(0.25, 0.75), [1.0, 0.0, 0.0], "kiri-atas merah");
    assert_eq!(at(0.75, 0.75), [0.0, 1.0, 0.0], "kanan-atas hijau");
    assert_eq!(at(0.25, 0.25), [0.0, 0.0, 1.0], "kiri-bawah biru");
    assert_eq!(at(0.75, 0.25), [1.0, 1.0, 1.0], "kanan-bawah putih");
    // Wrap repeat & bilinear di perbatasan dua texel.
    assert_eq!(at(1.25, 1.75), [1.0, 0.0, 0.0], "wrap repeat");
    assert_eq!(at(-0.75, 0.75), [1.0, 0.0, 0.0], "wrap negatif");
    assert_eq!(at(0.5, 0.75), [0.5, 0.5, 0.0], "bilinear tengah");
    // Tanpa UV: fallback koordinat dunia XY.
    assert_eq!(base_color(&obj, None, [0.25, 0.75, 9.0], None, None),
               [1.0, 0.0, 0.0]);
    // Scale 2: UV separuh menunjuk texel yang sama.
    if let Texture::Image { scale, .. } = &mut obj.texture {
        *scale = 2.0;
    }
    assert_eq!(base_color(&obj, Some([0.125, 0.375]), [0.0; 3],
                          None, None),
               [1.0, 0.0, 0.0], "scale 2");
    let _ = std::fs::remove_file(&p6);

    // P3 ASCII dengan isi sama menghasilkan warna sama.
    let p3 = temp_path("2x2-ascii.ppm");
    std::fs::write(&p3, "P3\n2 2\n255\n255 0 0  0 255 0\n\
                          0 0 255  255 255 255\n").unwrap();
    let mut obj3 = Object::new("kotak", prim::plane("kotak", 2.0, 2.0));
    obj3.texture = load_ppm(p3.to_str().unwrap()).unwrap();
    assert_eq!(base_color(&obj3, Some([0.75, 0.25]), [0.0; 3],
                          None, None),
               [1.0, 1.0, 1.0]);
    let _ = std::fs::remove_file(&p3);
}

#[test]
fn ppm_rusak_memberi_error_jelas() {
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("png.ppm", vec![137, 80, 78, 71, 13, 10, 26, 10, 0, 0]),
        ("potong.ppm", b"P6\n2 2\n255\n\xff\x00\x00".to_vec()),
        ("maxval.ppm", b"P6\n1 1\n65535\n\x00\x00\x00\x00\x00\x00"
            .to_vec()),
        ("p3-besar.ppm", b"P3\n1 1\n255\n300 0 0\n".to_vec()),
        ("kosong.ppm", Vec::new()),
        ("dimensi.ppm", b"P6\n0 2\n255\n".to_vec()),
    ];
    for (name, data) in cases {
        let path = temp_path(name);
        std::fs::write(&path, &data).unwrap();
        let err = load_ppm(path.to_str().unwrap())
            .expect_err("PPM rusak harus error");
        assert!(err.contains("PPM"), "pesan error jelas: {}", err);
        let _ = std::fs::remove_file(&path);
    }
    // File tidak ada juga error, bukan panik.
    assert!(load_ppm("/tidak/ada/file-ini.ppm").is_err());
}

#[test]
fn tekstur_gambar_raster_dan_pathtrace() {
    // Bidang ber-UV penuh menghadap kamera dari atas; kuadran
    // kiri-atas merah, kanan-atas hijau (tekstur 2x2 di atas).
    let path = temp_path("bidang.ppm");
    std::fs::write(&path, ppm_2x2_p6()).unwrap();
    let mut mesh = prim::plane("bidang", 4.0, 4.0);
    mesh.uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let mut obj = Object::new("bidang", mesh);
    obj.texture = load_ppm(path.to_str().unwrap()).unwrap();
    obj.roughness = 0.9;
    let mut scene = Scene::default();
    scene.objects.push(obj);
    scene.camera = Camera { position: [0.0, 0.0, 7.0],
                            target: [0.0, 0.0, 0.0],
                            up: [0.0, 1.0, 0.0], fov_deg: 40.0, ..Camera::default() };
    let mut sun = Light::sun([0.0, 0.0, -1.0]);
    sun.energy = 3.0;
    scene.lights = vec![sun];
    let mut s = settings(80, 60);
    s.shadows = false;
    s.ao = false;
    let raster = render_raster(&scene, &s);
    let (rl, rr) = (raster.pixel(28, 18), raster.pixel(52, 18));
    assert!(rl[0] > rl[1] * 2.0, "raster kiri-atas merah: {:?}", rl);
    assert!(rr[1] > rr[0] * 2.0, "raster kanan-atas hijau: {:?}", rr);
    s.samples = 16;
    s.bounces = 3;
    let traced = render_pathtrace(&scene, &s);
    let (tl, tr) = (traced.pixel(28, 18), traced.pixel(52, 18));
    assert!(tl[0] > tl[1] * 2.0, "pathtrace kiri-atas merah: {:?}", tl);
    assert!(tr[1] > tr[0] * 2.0, "pathtrace kanan-atas hijau: {:?}", tr);
    let _ = std::fs::remove_file(&path);
}

fn metal_scene(roughness: f64, with_sun: bool) -> Scene {
    let mut scene = Scene::default();
    let mut ball = Object::new("bola", prim::sphere("bola", 1.0, 48, 24));
    ball.color = [1.0, 0.71, 0.29];
    ball.metallic = 1.0;
    ball.roughness = roughness;
    scene.objects.push(ball);
    scene.camera = Camera { position: [0.0, -5.0, 1.5],
                            target: [0.0, 0.0, 0.0],
                            up: [0.0, 0.0, 1.0], fov_deg: 40.0, ..Camera::default() };
    if with_sun {
        let mut sun = Light::sun([0.3, 0.8, -0.55]);
        sun.energy = 3.0;
        scene.lights = vec![sun];
    }
    scene
}

fn lum_stddev(img: &Image) -> f64 {
    let m = lum(img.mean());
    let var: f64 = img.pixels.iter()
        .map(|p| (lum(*p) - m).powi(2)).sum::<f64>()
        / img.pixels.len() as f64;
    var.sqrt()
}

#[test]
fn logam_env_map_highlight_terang_dan_bervariasi() {
    let mut s = settings(160, 120);
    s.shadows = false;
    s.ao = false;
    let licin = render_raster(&metal_scene(0.08, true), &s);
    let kasar = render_raster(&metal_scene(0.9, true), &s);
    let max_lum = |img: &Image| img.pixels.iter()
        .map(|p| lum(*p)).fold(0.0f64, f64::max);
    // Highlight pantulan (cakram matahari env + specular GGX)
    // jauh lebih terang daripada permukaan rata-rata.
    assert!(max_lum(&licin) > 2.0,
            "highlight logam licin harus terang: {}", max_lum(&licin));
    assert!(max_lum(&licin) > lum(licin.mean()) * 4.0,
            "highlight {} vs mean {}", max_lum(&licin),
            lum(licin.mean()));
    // Roughness rendah = pantulan tajam bervariasi; roughness
    // tinggi membaur ke rata-rata hemisphere (lebih rata & redup
    // puncaknya).
    assert!(lum_stddev(&licin) > lum_stddev(&kasar) * 1.3,
            "stddev licin {} vs kasar {}",
            lum_stddev(&licin), lum_stddev(&kasar));
    assert!(max_lum(&licin) > max_lum(&kasar) * 1.5,
            "maks licin {} vs kasar {}",
            max_lum(&licin), max_lum(&kasar));

    // Tanpa lampu sama sekali pun env map terlihat: bagian atas
    // bola memantulkan langit, bagian bawah tanah yang gelap.
    let env_only = render_raster(&metal_scene(0.08, false), &s);
    let atas = mean_region(&env_only, 70, 90, 32, 44);
    let bawah = mean_region(&env_only, 70, 90, 76, 88);
    assert!(atas > bawah * 1.4,
            "pantulan langit {} harus > tanah {}", atas, bawah);
    assert!(lum_stddev(&env_only) > 0.03,
            "pantulan env harus bervariasi, stddev {}",
            lum_stddev(&env_only));
}

fn shadow_scene(light: Light) -> Scene {
    let mut scene = Scene::default();
    let mut floor = Object::new("lantai", prim::plane("lantai", 16.0, 16.0));
    floor.color = [0.9, 0.9, 0.9];
    scene.objects.push(floor);
    let mut box_mesh = prim::box_mesh("balok", 3.5, 3.5, 2.0);
    box_mesh.translate([0.0, 0.0, 2.2]);
    scene.objects.push(Object::new("balok", box_mesh));
    scene.camera = Camera { position: [0.0, -9.0, 7.0],
                            target: [0.0, 0.0, 0.0],
                            up: [0.0, 0.0, 1.0], fov_deg: 50.0, ..Camera::default() };
    scene.lights = vec![light];
    scene
}

#[test]
fn shadow_size_dipakai_semua_lampu_dan_di_clamp() {
    let mut spot = Light::spot([3.0, -2.0, 8.0], [-0.3, 0.2, -1.0], 35.0);
    spot.energy = 200.0;
    let mut point = Light::point([3.0, -2.0, 6.0]);
    point.energy = 200.0;
    let mut sun = Light::sun([0.3, 0.2, -1.0]);
    sun.energy = 3.0;
    for (nama, light) in [("sun", sun), ("spot", spot), ("point", point)] {
        let scene = shadow_scene(light);
        let mut s = settings(160, 120);
        s.ao = false;
        s.shadow_size = 256;
        let kecil = render_raster(&scene, &s);
        s.shadow_size = 1024;
        let besar = render_raster(&scene, &s);
        for img in [&kecil, &besar] {
            assert!(img.pixels.iter().all(|p| p.iter()
                    .all(|v| v.is_finite())));
            assert!(lum(img.mean()) > 0.01, "{}: scene tidak hitam", nama);
        }
        let beda = kecil.pixels.iter().zip(&besar.pixels)
            .filter(|(a, b)| (lum(**a) - lum(**b)).abs() > 1e-6)
            .count();
        assert!(beda > 0,
                "{}: shadow 256 vs 1024 harus mengubah hasil", nama);
    }
    // Clamp wajar: di bawah 256 berperilaku seperti 256, di atas
    // 4096 seperti 4096 (hasil identik persis).
    let scene = shadow_scene(Light::sun([0.3, 0.2, -1.0]));
    let mut s = settings(80, 60);
    s.ao = false;
    s.shadow_size = 16;
    let di_bawah = render_raster(&scene, &s);
    s.shadow_size = 256;
    assert_eq!(di_bawah.pixels, render_raster(&scene, &s).pixels,
               "shadow_size 16 harus di-clamp ke 256");
    s.shadow_size = 100_000;
    let di_atas = render_raster(&scene, &s);
    s.shadow_size = 4096;
    assert_eq!(di_atas.pixels, render_raster(&scene, &s).pixels,
               "shadow_size 100000 harus di-clamp ke 4096");
}

#[test]
fn ao_radius_mengubah_hasil() {
    assert_eq!(RenderSettings::default().ao_radius, 0.55);
    let mut scene = Scene::default();
    let mut floor = Object::new("lantai", prim::plane("lantai", 12.0, 12.0));
    floor.color = [0.9, 0.9, 0.9];
    scene.objects.push(floor);
    let mut ball_mesh = prim::sphere("bola", 1.2, 32, 16);
    ball_mesh.translate([0.0, 0.0, 1.2]);
    scene.objects.push(Object::new("bola", ball_mesh));
    scene.camera = Camera { position: [5.0, -5.0, 4.0],
                            target: [0.0, 0.0, 0.6],
                            up: [0.0, 0.0, 1.0], fov_deg: 45.0, ..Camera::default() };
    let mut sun = Light::sun([-0.4, 0.3, -1.0]);
    sun.energy = 2.5;
    scene.lights = vec![sun];
    let mut s = settings(200, 150);
    s.shadows = false;
    s.ao = true;
    s.ao_radius = 0.05;
    let sempit = render_raster(&scene, &s);
    s.ao_radius = 1.4;
    let lebar = render_raster(&scene, &s);
    for img in [&sempit, &lebar] {
        assert!(img.pixels.iter().all(|p| p.iter().all(|v| v.is_finite())));
    }
    let beda = sempit.pixels.iter().zip(&lebar.pixels)
        .filter(|(a, b)| (lum(**a) - lum(**b)).abs() > 1e-4)
        .count();
    assert!(beda > 100,
            "ao_radius 0.05 vs 1.4 harus mengubah banyak piksel: {}",
            beda);
    assert!((lum(sempit.mean()) - lum(lebar.mean())).abs() > 0.0002,
            "mean AO sempit {} vs lebar {}",
            lum(sempit.mean()), lum(lebar.mean()));
    // Radius NaN tidak panik dan jatuh ke default 0.55.
    s.ao_radius = f64::NAN;
    let nan = render_raster(&scene, &s);
    s.ao_radius = 0.55;
    assert_eq!(nan.pixels, render_raster(&scene, &s).pixels);
}
