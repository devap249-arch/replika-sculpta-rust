//! Tes tahap 3: material PBR, kamera/lampu, raster+shadow+AO,
//! path tracer, PNG, UV editor, texture painting, orbit camera.
use sculpta_core::mesh::{Camera, Light, Scene};
use sculpta_core::render::*;
use sculpta_core::{export, run_script};

fn settings(w: usize, h: usize) -> RenderSettings {
    RenderSettings { width: w, height: h, supersample: 1,
                     ..Default::default() }
}

fn lum(p: [f64; 3]) -> f64 { p[0] * 0.3 + p[1] * 0.6 + p[2] * 0.1 }

#[test]
fn png_valid_dan_terkompresi() {
    let img = Image::new(64, 48, [0.5, 0.25, 0.1]);
    let png = img.to_png_bytes(1.0);
    assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    assert_eq!(&png[12..16], b"IHDR");
    // IDAT ada dan jauh lebih kecil dari data mentah (deflate jalan).
    assert!(png.windows(4).any(|w| w == b"IDAT"));
    assert!(png.len() < 64 * 48, "PNG {} byte, deflate tidak jalan", png.len());
}

#[test]
fn raster_menghasilkan_piksel_objek() {
    let r = run_script(
        "sphere bola 1 32 16\ncolor bola 0.9 0.2 0.2\n\
         camera 4 -4 3 look 0 0 0 fov 45\n\
         light sun -0.4 0.3 -1 energy 3\n").unwrap();
    let img = render_raster(&r.scene, &settings(160, 120));
    let center = img.pixel(80, 60);
    assert!(center[0] > center[1] * 1.5,
            "tengah gambar harusnya bola merah: {:?}", center);
    let corner = img.pixel(2, 2);
    assert!(lum(corner) < lum(center), "sudut = latar gelap");
}

#[test]
fn shadow_menggelapkan_area_di_bawah_objek() {
    let script = "plane lantai 16 16\ncolor lantai 0.9 0.9 0.9\n\
        box balok 3.5 3.5 2 at 0 0 2.2\n\
        camera 0 -9 7 look 0 0 0 fov 50\n\
        light sun 0.3 0.2 -1 energy 3\n";
    let r = run_script(script).unwrap();
    let mut on = settings(200, 150);
    on.ao = false;
    let mut off = on.clone();
    off.shadows = false;
    let img_on = render_raster(&r.scene, &on);
    let img_off = render_raster(&r.scene, &off);
    // Rata-rata keseluruhan: dengan shadow harus lebih gelap,
    // dan bedanya nyata (bukan noise).
    assert!(lum(img_on.mean()) < lum(img_off.mean()) * 0.98,
            "shadow on {:?} vs off {:?}", img_on.mean(), img_off.mean());
}

#[test]
fn ao_menggelapkan_sudut() {
    // Bola menempel lantai: area kontak harus lebih gelap dengan AO.
    let r = run_script(
        "plane lantai 12 12\ncolor lantai 0.9 0.9 0.9\n\
         sphere bola 1.2 32 16 at 0 0 1.2\n\
         camera 5 -5 4 look 0 0 0.6 fov 45\n\
         light sun -0.4 0.3 -1 energy 2.5\n").unwrap();
    let mut on = settings(200, 150);
    on.shadows = false;
    let mut off = on.clone();
    off.ao = false;
    let a = render_raster(&r.scene, &on);
    let b = render_raster(&r.scene, &off);
    assert!(lum(a.mean()) < lum(b.mean()),
            "AO on {:?} harus lebih gelap dari off {:?}", a.mean(), b.mean());
}

#[test]
fn pbr_metallic_vs_rough_berbeda() {
    let mk = |mat: &str| {
        let script = format!(
            "sphere bola 1 48 24\ncolor bola 1 0.71 0.29\nmaterial bola {}\n\
             camera 0 -5 1.5 look 0 0 0 fov 40\n\
             light point 2.5 -3 3 energy 60\n", mat);
        let r = run_script(&script).unwrap();
        let mut s = settings(160, 120);
        s.shadows = false;
        s.ao = false;
        render_raster(&r.scene, &s)
    };
    let metal = mk("roughness 0.12 metallic 1");
    let rough = mk("roughness 0.95 metallic 0");
    // Logam licin: highlight specular jauh lebih terang (piksel maks).
    let max_lum = |img: &Image| img.pixels.iter()
        .map(|p| lum(*p)).fold(0.0f64, f64::max);
    assert!(max_lum(&metal) > max_lum(&rough) * 1.8,
            "highlight logam {} vs kasar {}",
            max_lum(&metal), max_lum(&rough));
    // Dan rata-ratanya berbeda nyata.
    assert!((lum(metal.mean()) - lum(rough.mean())).abs() > 0.01);
}

#[test]
fn kamera_fov_mengubah_ukuran_objek() {
    let coverage = |fov: f64| {
        let script = format!(
            "box kotak 2 2 2\ncolor kotak 1 0 0\n\
             camera 0 -7 0 look 0 0 0 fov {}\n\
             light sun 0 1 -0.5 energy 3\n", fov);
        let r = run_script(&script).unwrap();
        let mut s = settings(160, 120);
        s.shadows = false;
        s.ao = false;
        let img = render_raster(&r.scene, &s);
        img.pixels.iter().filter(|p| p[0] > 0.25 && p[0] > p[2] * 2.0)
            .count()
    };
    assert!(coverage(25.0) > coverage(70.0) * 2,
            "fov kecil = objek lebih besar di layar");
}

#[test]
fn spot_dan_point_berbeda_dari_sun() {
    let mk = |light: &str| {
        let script = format!(
            "plane lantai 14 14\ncolor lantai 0.9 0.9 0.9\n{}\n\
             camera 0 -8 8 look 0 0 0 fov 50\n", light);
        let r = run_script(&script).unwrap();
        let mut s = settings(160, 120);
        s.ao = false;
        render_raster(&r.scene, &s)
    };
    let spot = mk("light spot 0 0 8 dir 0 0 -1 angle 18 energy 200");
    let sun = mk("light sun 0 0 -1 energy 2");
    // Spot sempit: tengah terang, tepi gelap. Sun: merata.
    let ratio = |img: &Image| lum(img.pixel(80, 70))
        / lum(img.pixel(8, 110)).max(1e-9);
    assert!(ratio(&spot) > ratio(&sun) * 1.5,
            "spot {} vs sun {}", ratio(&spot), ratio(&sun));
}

#[test]
fn pathtrace_cahaya_tidak_langsung_dan_konvergen() {
    // Dinding emisi menerangi lantai tanpa lampu langsung.
    let script = "plane lantai 10 10\ncolor lantai 0.9 0.9 0.9\n\
        box panel 3 0.2 3 at 0 2.5 1.5\n\
        material panel emission 4 3.6 3 roughness 1\n\
        camera 0 -7 4 look 0 0 0.8 fov 50\n";
    let r = run_script(script).unwrap();
    let mut s = settings(80, 60);
    s.samples = 48;
    s.bounces = 5;
    let img = render_pathtrace(&r.scene, &s);
    let floor = img.pixel(40, 48);
    assert!(lum(floor) > 0.03,
            "lantai harus kena cahaya tidak langsung panel: {:?}", floor);
    // Konvergensi kasar: rata-rata 16 vs 64 sampel dekat.
    let mut s16 = s.clone();
    s16.samples = 16;
    let mut s64 = s.clone();
    s64.samples = 64;
    let m16 = lum(render_pathtrace(&r.scene, &s16).mean());
    let m64 = lum(render_pathtrace(&r.scene, &s64).mean());
    assert!((m16 - m64).abs() / m64 < 0.25,
            "mean 16 sampel {} vs 64 {}", m16, m64);
}

#[test]
fn pathtrace_deterministik_dan_shadow() {
    let r = run_script(
        "plane lantai 12 12\nsphere bola 1 24 12 at 0 0 1\n\
         camera 4 -5 3.5 look 0 0 0.7 fov 45\n\
         light sun -0.5 0.3 -1 energy 3\n").unwrap();
    let mut s = settings(64, 48);
    s.samples = 24;
    let a = render_pathtrace(&r.scene, &s);
    let b = render_pathtrace(&r.scene, &s);
    assert_eq!(a.pixels, b.pixels, "seed sama = hasil sama");
    assert!(lum(a.mean()) > 0.05, "scene tidak boleh hitam: {:?}", a.mean());
}

#[test]
fn uv_editor_dan_paint_dan_texture() {
    let r = run_script(
        "box kotak 2 2 2\ncolor kotak 0.2 0.2 0.8\nuv kotak box\n\
         uvtransform kotak scale 2 2 offset 0.1 0 rotate 0\n\
         paint kotak face top 1 0 0\n\
         texture kotak checker 4 0.1 0.1 0.1\n").unwrap();
    let o = &r.scene.objects[0];
    assert!(o.mesh.uvs.iter().any(|uv| uv[0] > 1.0),
            "uvtransform scale 2 harus memperluas rentang UV");
    assert_eq!(o.mesh.face_colors.len(), o.mesh.faces.len());
    assert!(o.mesh.face_colors.iter().any(|c| *c == [1.0, 0.0, 0.0]),
            "face atas harus tercat merah");
    // Render dari atas: merah cat terlihat (checker mengalikan,
    // jadi sebagian sel gelap, tapi merah tetap dominan di atas).
    let mut scene = r.scene.clone();
    scene.camera = Camera { position: [0.0, -0.01, 7.0],
                            target: [0.0, 0.0, 0.0],
                            up: [0.0, 0.0, 1.0], fov_deg: 40.0, ..Camera::default() };
    scene.lights = vec![Light::sun([0.2, 0.2, -1.0])];
    let mut s = settings(120, 90);
    s.shadows = false;
    s.ao = false;
    let img = render_raster(&scene, &s);
    // UV per-corner atlas mengubah fase checker di piksel tengah;
    // yang diuji: ada sel checker merah dominan di muka atas.
    let mut merah = 0;
    for y in 25..65 {
        for x in 40..80 {
            let p = img.pixel(x, y);
            if p[0] > p[2] + 0.15 { merah += 1; }
        }
    }
    assert!(merah > 100, "atas kotak merah cat: {merah} piksel merah");
}

#[test]
fn glb_memuat_pbr_dan_roundtrip() {
    let r = run_script(
        "sphere bola 1\ncolor bola 1 0.71 0.29\n\
         material bola roughness 0.15 metallic 1 emission 0.1 0.05 0\n")
        .unwrap();
    let glb = export::to_glb(&r.scene);
    let text = String::from_utf8_lossy(&glb);
    assert!(text.contains("\"metallicFactor\":1.0000"), "{}", text);
    assert!(text.contains("\"roughnessFactor\":0.1500"));
    assert!(text.contains("\"emissiveFactor\""));
    // Import balik: material PBR terbaca.
    let dir = std::env::temp_dir().join("sculpta-tahap3-test.glb");
    std::fs::write(&dir, &glb).unwrap();
    let objs = sculpta_core::import::from_file(dir.to_str().unwrap())
        .unwrap();
    assert!((objs[0].metallic - 1.0).abs() < 1e-6);
    assert!((objs[0].roughness - 0.15).abs() < 1e-6);
    assert!((objs[0].emission[0] - 0.1).abs() < 1e-6);
    let _ = std::fs::remove_file(&dir);
}

#[test]
fn orbit_camera_dan_turntable() {
    let mut oc = OrbitCamera::new([0.0, 0.0, 1.0], 8.0);
    let p0 = oc.to_camera().position;
    oc.orbit(90.0, 0.0);
    let p1 = oc.to_camera().position;
    let moved = ((p0[0]-p1[0]).powi(2) + (p0[1]-p1[1]).powi(2)).sqrt();
    assert!(moved > 1.0, "orbit harus memindah kamera");
    let d0 = oc.distance;
    oc.zoom(0.5);
    assert!(oc.distance < d0);
    oc.pan(1.0, 0.0);
    assert!(oc.target != [0.0, 0.0, 1.0]);

    let r = run_script(
        "box kotak 2 1 3\ncolor kotak 0.9 0.3 0.2\n\
         light sun -0.4 0.3 -1 energy 3\n").unwrap();
    let frames = render_turntable(&r.scene, &settings(80, 60), 4,
                                  &OrbitCamera::new([0.0, 0.0, 1.0], 8.0));
    assert_eq!(frames.len(), 4);
    assert!(frames[0].pixels != frames[1].pixels,
            "frame turntable harus berbeda (kamera bergerak)");
    // GPU renderer menolak jujur.
    let err = GpuRenderer.render(&r.scene, &settings(16, 16)).unwrap_err();
    assert!(err.contains("wgpu"));
}

#[test]
fn dsl_render_menulis_png() {
    let dir = std::env::temp_dir().join("sculpta-tahap3-render.png");
    let script = format!(
        "sphere bola 1\ncamera 4 -4 3 look 0 0 0\n\
         light point 3 -3 5 energy 50\n\
         render {} raster 120 90 aa 2\n", dir.display());
    let r = run_script(&script).unwrap();
    assert_eq!(r.renders.len(), 1);
    let bytes = std::fs::read(&dir).unwrap();
    assert_eq!(&bytes[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    assert!(bytes.len() > 1000);
    let _ = std::fs::remove_file(&dir);
    // Scene kosong tetap render latar, tidak panik.
    let img = render_raster(&Scene::default(), &settings(32, 24));
    assert!(lum(img.mean()) > 0.0);
}
