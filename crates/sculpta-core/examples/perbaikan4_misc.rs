//! Contoh keluaran perbaikan putaran 4 bagian D:
//! out/perbaikan4-grease-onion.png, out/perbaikan4-usd/*.usda
//! (references + variant set), out/perbaikan4-teks-shaped.obj,
//! out/perbaikan4-bundle.txt. Jalankan dari root repo:
//! cargo run -p sculpta-core --example perbaikan4_misc
use sculpta_core::export::to_obj;
use sculpta_core::mesh::{Object, Scene};
use sculpta_core::perbaikan2::{bundle_adjust_distorted,
                               project_distorted};
use sculpta_core::perbaikan2_media::text_ttf_mesh_shaped;
use sculpta_core::perbaikan3::BundleCamera;
use sculpta_core::prim::box_mesh;
use sculpta_core::stage6::{
    draw_grease_onion, to_usda, to_usda_variant_set,
    to_usda_with_references, CompImage, Stroke, UsdReference,
};

fn main() {
    std::fs::create_dir_all("out/perbaikan4-usd").unwrap();

    // Grease onion skin + tween di frame 2 (keyframe 1 & 3).
    let mk = |points: Vec<[f64; 2]>, frame: f64, color: [f64; 3]| {
        Stroke { points, width: 10.0, color, frame: Some(frame),
                 ..Default::default() }
    };
    let strokes = vec![
        mk(vec![[0.1, 0.6], [0.5, 0.6], [0.9, 0.6]], 1.0,
           [1.0, 1.0, 1.0]),
        mk(vec![[0.1, 0.3], [0.5, 0.75], [0.9, 0.3]], 3.0,
           [1.0, 1.0, 1.0]),
    ];
    let mut ci = CompImage::solid(640, 640, [0.08, 0.09, 0.12], 1.0);
    draw_grease_onion(&mut ci, &strokes, 2.0, 1, 1, 0.5);
    ci.img.save_png("out/perbaikan4-grease-onion.png", 1.0).unwrap();

    // USDA references: kursi.usda direferensikan utama.usda.
    let mut kursi = Scene::default();
    let mut kursi_obj = Object::new(
        "Kursi", box_mesh("Kursi", 0.5, 0.5, 1.0));
    kursi_obj.color = [0.8, 0.3, 0.2];
    kursi.objects.push(kursi_obj);
    std::fs::write("out/perbaikan4-usd/kursi.usda",
                   to_usda(&kursi)).unwrap();
    let mut utama = Scene::default();
    utama.objects.push(Object::new(
        "Meja", box_mesh("Meja", 2.0, 1.0, 0.1)));
    let mut r1 = UsdReference::new("KursiKiri", "./kursi.usda");
    r1.prim_path = Some("/World/Kursi".to_string());
    r1.translate = [-1.5, 0.0, 0.5];
    let mut r2 = UsdReference::new("KursiKanan", "./kursi.usda");
    r2.prim_path = Some("/World/Kursi".to_string());
    r2.translate = [1.5, 0.0, 0.5];
    r2.rotate_deg = [0.0, 0.0, 180.0];
    std::fs::write("out/perbaikan4-usd/utama.usda",
                   to_usda_with_references(&utama, &[r1, r2])).unwrap();

    // USDA variant set ukuran kecil/besar, terpilih besar.
    let mut kecil = Scene::default();
    kecil.objects.push(Object::new(
        "Kubus", box_mesh("Kubus", 1.0, 1.0, 1.0)));
    let mut besar = Scene::default();
    let mut besar_obj = Object::new(
        "Kubus", box_mesh("Kubus", 2.0, 2.0, 2.0));
    besar_obj.color = [0.2, 0.6, 0.9];
    besar.objects.push(besar_obj);
    std::fs::write("out/perbaikan4-usd/variant.usda",
        to_usda_variant_set("Hero", "ukuran",
            &[("kecil".to_string(), kecil),
              ("besar".to_string(), besar)], "besar")).unwrap();

    // Teks shaped GSUB/GPOS DejaVu -> OBJ.
    let font = std::fs::read(
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf").unwrap();
    let (mesh, stats) = text_ttf_mesh_shaped(
        "teks", &font, "ffi AV To", 1.0, 0.2).unwrap();
    let mut scene = Scene::default();
    scene.objects.push(Object::new("teks", mesh));
    std::fs::write("out/perbaikan4-teks-shaped.obj",
                   to_obj(&scene, "perbaikan4-teks-shaped.mtl"))
        .unwrap();
    println!("teks shaped: ligature {} gpos {} glyphs {:?}",
             stats.ligatures_applied, stats.gpos_pairs_applied,
             stats.glyphs);

    // Bundle distorsi+Huber ringkas (data sintetik sama seperti tes).
    let (focal, cx, cy) = (800.0, 320.0, 240.0);
    let cam_pos = [[-3.5, -4.5, 2.0], [3.5, -4.5, 1.5],
                   [-4.5, 3.5, 2.5], [4.5, 4.0, 2.0]];
    let true_cams: Vec<BundleCamera> = cam_pos.iter()
        .map(|&p| BundleCamera::from_look_at(p, [0.0; 3])).collect();
    let mut st = 0x1234_5678u64;
    let mut lcg = move || {
        st = st.wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((st >> 33) as f64) / (1u64 << 31) as f64 - 1.0
    };
    let true_points: Vec<[f64; 3]> = (0..40).map(|_| {
        [lcg() * 2.0, lcg() * 2.0, lcg() * 1.4]
    }).collect();
    let mut obs = Vec::new();
    for (ci, cam) in true_cams.iter().enumerate() {
        for (pi, p) in true_points.iter().enumerate() {
            let mut uv = project_distorted(cam, *p, focal, cx, cy,
                                           -0.16, 0.04);
            if (ci * 40 + pi) % 17 == 5 {
                uv[0] += 55.0;
                uv[1] -= 40.0;
            }
            obs.push((ci, pi, uv));
        }
    }
    let mut guess_cams = true_cams.clone();
    for (i, cam) in guess_cams.iter_mut().enumerate().skip(1) {
        *cam = BundleCamera::from_look_at(
            [cam_pos[i][0] + 0.05, cam_pos[i][1] - 0.05,
             cam_pos[i][2] + 0.04], [0.03, -0.02, 0.0]);
    }
    let guess_points: Vec<[f64; 3]> = true_points.iter()
        .map(|p| [p[0] + 0.03, p[1] - 0.02, p[2] + 0.02]).collect();
    let r = bundle_adjust_distorted(&guess_cams, &guess_points, &obs,
                                    focal, cx, cy, 0.0, 0.0, 0.3, 40)
        .unwrap();
    let report = format!(
        "bundle distorsi+Huber (sintetik, k1=-0.16 k2=0.04, \
         outlier tiap 17 observasi)\n\
         k1 hasil {:.4}\nk2 hasil {:.4}\n\
         rms sebelum {:.3} px\nrms inlier sesudah {:.3} px\n",
        r.k1, r.k2, r.rms_before, r.rms_inlier_after);
    std::fs::write("out/perbaikan4-bundle.txt", &report).unwrap();
    print!("{}", report);
    println!("contoh tertulis di out/perbaikan4-*");
}
