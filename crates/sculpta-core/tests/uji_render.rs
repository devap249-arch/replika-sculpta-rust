//! Uji eksternal render: noise shader 3D (tanpa seam UV), bump
//! strength 0,8 yang terlihat, pantulan lantai roughness 0,05,
//! dan denoise pathtrace yang mempertahankan kontras checker.
use sculpta_core::mesh::{len, Object, Texture};
use sculpta_core::perbaikan3::denoise_aov;
use sculpta_core::prim;
use sculpta_core::render::{base_color, denoise, render_pathtrace,
                           render_raster, specular_lobe_prob, Image,
                           RenderSettings};
use sculpta_core::run_script;
use sculpta_core::stage6::{ShadeCtx, ShaderGraph, ShaderNodeKind};

fn ctx(uv: [f64; 2], world: [f64; 3], normal: [f64; 3]) -> ShadeCtx {
    ShadeCtx { uv, world, normal, view: [0.0, -1.0, 0.3] }
}

fn lum(p: [f64; 3]) -> f64 { 0.3 * p[0] + 0.6 * p[1] + 0.1 * p[2] }

#[test]
fn noise_shader_3d_tanpa_seam_uv() {
    let mut g = ShaderGraph::default();
    g.set_node("n", ShaderNodeKind::Noise {
        scale: 4.0, color: [0.0; 3], color2: [1.0; 3] });
    g.output = Some("n".into());
    // Titik permukaan yang sama, UV beda jauh (seam u=0 vs u=1 dan
    // kutub): warna harus identik karena noise dari posisi 3D.
    let p = [0.37, -0.21, 0.83];
    let a = g.evaluate(&ctx([0.0, 0.5], p, p)).unwrap().base;
    let b = g.evaluate(&ctx([1.0, 0.5], p, p)).unwrap().base;
    let c = g.evaluate(&ctx([0.13, 0.97], p, p)).unwrap().base;
    assert_eq!(a, b, "seam UV mengubah noise: {a:?} vs {b:?}");
    assert_eq!(a, c, "UV mengubah noise: {a:?} vs {c:?}");
    // Tekstur noise material biasa juga dari posisi 3D.
    let mut obj = Object::new("bola", prim::sphere("bola", 1.0, 24, 16));
    obj.color = [0.0; 3];
    obj.texture = Texture::Noise { scale: 4.0, color2: [1.0; 3] };
    let t1 = base_color(&obj, Some([0.0, 0.5]), p, None, None);
    let t2 = base_color(&obj, Some([1.0, 0.5]), p, None, None);
    assert_eq!(t1, t2, "tekstur noise seam: {t1:?} vs {t2:?}");
    assert_eq!(t1, a, "shader & tekstur noise konsisten");
    // Variasi mengikuti posisi di permukaan bola + kontinu lokal.
    let mut vals = Vec::new();
    for i in 0..200 {
        let th = i as f64 * 2.399963; // sudut emas
        let z = 1.0 - 2.0 * (i as f64 + 0.5) / 200.0;
        let r = (1.0 - z * z).max(0.0).sqrt();
        let q = [r * th.cos(), r * th.sin(), z];
        vals.push(g.evaluate(&ctx([0.0, 0.0], q, q)).unwrap().base[0]);
    }
    let mean = vals.iter().sum::<f64>() / vals.len() as f64;
    let var = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>()
        / vals.len() as f64;
    assert!(var.sqrt() > 0.08, "noise bervariasi di bola, std {}",
            var.sqrt());
    let near = [p[0] + 1e-4, p[1], p[2]];
    let d = (g.evaluate(&ctx([0.0, 0.0], near, p)).unwrap().base[0]
        - a[0]).abs();
    assert!(d < 0.01, "noise kontinu, beda tetangga {d}");
}

fn bump_graph(strength: f64) -> ShaderGraph {
    let mut g = ShaderGraph::default();
    g.set_node("p", ShaderNodeKind::Principled {
        color: [0.7, 0.3, 0.2], roughness: 0.5, metallic: 0.0,
        emission: [0.0; 3] });
    g.set_node("b", ShaderNodeKind::Bump {
        input: "p".into(), strength, scale: 6.0 });
    g.output = Some("b".into());
    g
}

fn bump_rms(strength: f64) -> f64 {
    let g = bump_graph(strength);
    let mut acc = 0.0;
    let n = 300;
    for i in 0..n {
        let th = i as f64 * 2.399963;
        let z = 1.0 - 2.0 * (i as f64 + 0.5) / n as f64;
        let r = (1.0 - z * z).max(0.0).sqrt();
        let q = [r * th.cos(), r * th.sin(), z];
        let s = g.evaluate(&ctx([0.0, 0.0], q, q)).unwrap();
        acc += len(s.bump).powi(2);
    }
    (acc / n as f64).sqrt()
}

#[test]
fn bump_strength_08_mengubah_normal_dan_piksel() {
    let rms08 = bump_rms(0.8);
    let rms04 = bump_rms(0.4);
    println!("bump RMS |perturbasi| strength 0,4={rms04:.4} \
              0,8={rms08:.4} (tilt RMS ~{:.1} derajat)",
             rms08.atan().to_degrees());
    assert_eq!(bump_rms(0.0), 0.0);
    // Terlihat jelas (tilt RMS belasan derajat) tapi tidak rusak.
    assert!(rms08 > 0.10 && rms08 < 0.85,
            "RMS bump 0,8 harus terukur wajar: {rms08}");
    assert!(rms08 > rms04 * 1.5,
            "strength menaikkan bump: {rms04} -> {rms08}");
    // Piksel render beda terukur bump on vs off.
    let scene = |bump: bool| {
        let out = if bump { "b" } else { "p" };
        run_script(&format!(
            "sphere bola 1 48 32 at 0 0 1\n\
             shader bola node p principled color 0.75 0.35 0.2 \
             roughness 0.45\n\
             shader bola node b bump p strength 0.8 scale 6\n\
             shader bola output {out}\n\
             camera 0 -6 2.2 look 0 0 1 fov 40\n\
             light sun -0.4 0.3 -1 energy 3\n")).unwrap().scene
    };
    let mut st = RenderSettings::default();
    st.width = 160; st.height = 120; st.supersample = 1;
    st.ao = false;
    let on = render_raster(&scene(true), &st);
    let off = render_raster(&scene(false), &st);
    let mut diff = 0.0;
    let mut cnt = 0usize;
    for y in 30..90 {
        for x in 50..110 {
            diff += (lum(on.pixel(x, y)) - lum(off.pixel(x, y))).abs();
            cnt += 1;
        }
    }
    let mad = diff / cnt as f64;
    println!("bump on/off beda luminansi rata-rata area bola {mad:.4}");
    assert!(mad > 0.008, "bump mengubah piksel terukur: {mad}");
}

fn floor_scene(roughness: f64) -> sculpta_core::Scene {
    run_script(&format!(
        "plane lantai 24 24\n\
         color lantai 0.55 0.55 0.58\n\
         material lantai roughness {roughness} metallic 0\n\
         sphere bola 1 48 32 at 0 0 1.05\n\
         color bola 0.9 0.12 0.08\n\
         material bola roughness 0.35\n\
         camera 0 -7 3 look 0 0 0.8 fov 42\n\
         background 0.05 0.07 0.1\n\
         light sun -0.35 0.25 -1 energy 3.2\n")).unwrap().scene
}

/// Rata-rata "kemerahan" R-(G+B)/2 di pita lantai depan bola
/// (daerah pantulan cermin bola), baris bawah-tengah gambar.
fn floor_redness(img: &Image) -> f64 {
    let (w, h) = (img.width, img.height);
    let mut acc = 0.0;
    let mut cnt = 0usize;
    for y in (h * 62 / 100)..(h * 92 / 100) {
        for x in (w * 38 / 100)..(w * 62 / 100) {
            let p = img.pixel(x, y);
            acc += p[0] - 0.5 * (p[1] + p[2]);
            cnt += 1;
        }
    }
    acc / cnt as f64
}

#[test]
fn pantulan_lantai_roughness_rendah_lebih_terang_dan_tajam() {
    // Sampling pathtrace: lobus specular dielektrik licin tidak
    // boleh cuma 5% (pantulan tenggelam noise/diffuse).
    let p_lo = specular_lobe_prob(0.05, 0.0);
    let p_hi = specular_lobe_prob(0.9, 0.0);
    println!("p_spec roughness 0,05={p_lo:.3} 0,9={p_hi:.3}");
    assert!(p_lo > 0.35 && p_lo > p_hi * 4.0,
            "p_spec licin {p_lo} vs kasar {p_hi}");
    // Raster: pantulan bola merah di lantai roughness 0,05.
    let mut st = RenderSettings::default();
    st.width = 200; st.height = 150; st.supersample = 1;
    let r_lo = floor_redness(&render_raster(&floor_scene(0.05), &st));
    let r_hi = floor_redness(&render_raster(&floor_scene(0.9), &st));
    println!("raster kemerahan lantai roughness 0,05={r_lo:.4} \
              0,9={r_hi:.4}");
    assert!(r_lo > r_hi + 0.006,
            "pantulan raster 0,05 harus terlihat: {r_lo} vs {r_hi}");
    // Pathtrace: sama, sampel cukup supaya terukur.
    st.samples = 96; st.bounces = 4; st.caustic_photons = 0;
    let p_lo_img = render_pathtrace(&floor_scene(0.05), &st);
    let p_hi_img = render_pathtrace(&floor_scene(0.9), &st);
    let (pr_lo, pr_hi) = (floor_redness(&p_lo_img),
                          floor_redness(&p_hi_img));
    println!("pathtrace kemerahan lantai roughness 0,05={pr_lo:.4} \
              0,9={pr_hi:.4}");
    assert!(pr_lo > pr_hi + 0.006,
            "pantulan pathtrace 0,05 harus terlihat: {pr_lo} vs {pr_hi}");
}

#[test]
fn denoise_aov_mempertahankan_kontras_checker() {
    // Sintetis: checker sel 4px hitam/putih + noise; AOV albedo
    // persis pola, normal rata. Bandingkan denoiser lama
    // (image-space) vs AOV: kontras sel terang-gelap.
    let (w, h, cell) = (128usize, 96usize, 4usize);
    let mut img = Image::new(w, h, [0.0; 3]);
    let mut albedo = vec![[0.0; 3]; w * h];
    let normal = vec![[0.0, 0.0, 1.0]; w * h];
    let mut seed = 987_654_321u64;
    let mut rnd = move || {
        seed = seed.wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) % 10000) as f64 / 10000.0 - 0.5
    };
    let bright = |x: usize, y: usize| ((x / cell) + (y / cell)) % 2 == 0;
    for y in 0..h {
        for x in 0..w {
            let base = if bright(x, y) { 0.75 } else { 0.08 };
            albedo[y * w + x] = [base; 3];
            let n = rnd() * 0.22;
            img.pixels[y * w + x] = [base + n, base + rnd() * 0.22,
                                     base + rnd() * 0.22];
        }
    }
    let contrast = |im: &Image| -> f64 {
        let (mut sb, mut nb, mut sd, mut nd) = (0.0, 0usize, 0.0, 0usize);
        for y in 2..h - 2 {
            for x in 2..w - 2 {
                // Hanya piksel yang tetangganya sekelas (bukan tepi
                // persis) supaya yang diukur kontras pola, bukan
                // aliasing satu piksel.
                if bright(x, y) != bright(x + 1, y)
                    || bright(x, y) != bright(x, y + 1) { continue; }
                if bright(x, y) { sb += lum(im.pixel(x, y)); nb += 1; }
                else { sd += lum(im.pixel(x, y)); nd += 1; }
            }
        }
        sb / nb as f64 - sd / nd as f64
    };
    let lama = denoise(&img, 1.0);
    let aov = denoise_aov(&img, &albedo, &normal, 1.0);
    let (c_raw, c_lama, c_aov) =
        (contrast(&img), contrast(&lama), contrast(&aov));
    println!("kontras checker mentah={c_raw:.3} denoise-lama={c_lama:.3} \
              denoise-aov={c_aov:.3}");
    assert!(c_aov > c_lama + 0.08,
            "AOV mempertahankan checker: {c_aov} vs lama {c_lama}");
    assert!(c_aov > 0.55, "kontras AOV dekat pola asli 0,67: {c_aov}");
}

#[test]
fn denoise_pathtrace_default_memakai_aov_checker() {
    // Lantai checker: settings.denoise (tanpa denoise_aov eksplisit)
    // harus memakai jalur AOV sehingga kontras pola bertahan lebih
    // baik daripada denoiser image-space lama atas render mentah
    // yang sama (seed/sampel sama).
    let scene = run_script(
        "plane lantai 10 10\n\
         color lantai 0.65 0.65 0.65\n\
         material lantai roughness 0.9\n\
         uv lantai planar 1\n\
         texture lantai checker 6 0.35 0.35 0.35\n\
         camera 0 -5.5 5.5 look 0 0 0 fov 42\n\
         background 0.04 0.05 0.08\n\
         light sun -0.3 0.2 -1 energy 1.2\n").unwrap().scene;
    let mut st = RenderSettings::default();
    st.width = 160; st.height = 120; st.samples = 16;
    st.bounces = 3; st.caustic_photons = 0; st.supersample = 1;
    let raw = render_pathtrace(&scene, &st);
    st.denoise = true; // denoise_aov tetap false: default baru
    assert!(!st.denoise_aov);
    let baru = render_pathtrace(&scene, &st);
    let lama = denoise(&raw, 1.0);
    // Mask pola dari raster tajam adegan sama.
    let mut rst = RenderSettings::default();
    rst.width = 160; rst.height = 120; rst.supersample = 1;
    rst.ao = false;
    let refr = render_raster(&scene, &rst);
    let (w, h) = (160usize, 120usize);
    let bright = |x: usize, y: usize| lum(refr.pixel(x, y)) > 0.30;
    let contrast = |im: &Image| -> f64 {
        let (mut sb, mut nb, mut sd, mut nd) = (0.0, 0usize, 0.0, 0usize);
        for y in 8..h - 8 {
            for x in 8..w - 8 {
                if bright(x, y) != bright(x + 1, y)
                    || bright(x, y) != bright(x, y + 1)
                    || bright(x, y) != bright(x - 1, y)
                    || bright(x, y) != bright(x, y - 1) { continue; }
                if bright(x, y) { sb += lum(im.pixel(x, y)); nb += 1; }
                else { sd += lum(im.pixel(x, y)); nd += 1; }
            }
        }
        assert!(nb > 200 && nd > 200, "mask checker {nb}/{nd}");
        sb / nb as f64 - sd / nd as f64
    };
    let (c_raw, c_lama, c_baru) =
        (contrast(&raw), contrast(&lama), contrast(&baru));
    println!("pathtrace checker kontras mentah={c_raw:.3} \
              lama={c_lama:.3} denoise-default(aov)={c_baru:.3}");
    assert!(c_baru > c_lama + 0.02,
            "denoise default mempertahankan checker: {c_baru} \
             vs lama {c_lama}");
}
