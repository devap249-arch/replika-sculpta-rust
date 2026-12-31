//! Tes perbaikan putaran 4 bagian A: MIS path tracer (NEE vs
//! BRDF, power heuristic), caustics 2 pantulan specular,
//! compositor chroma key + lens distortion, sequencer
//! wipe/slide + speed ramp.
use sculpta_core::mesh::{Camera, Light, Object, Scene};
use sculpta_core::prim;
use sculpta_core::render::*;
use sculpta_core::stage6::*;

fn settings(w: usize, h: usize) -> RenderSettings {
    RenderSettings { width: w, height: h, supersample: 1,
                     caustic_photons: 0, ..Default::default() }
}

fn lum(p: [f64; 3]) -> f64 { p[0] * 0.3 + p[1] * 0.6 + p[2] * 0.1 }

/// Lantai diffuse + panel beremisi melayang; tanpa lampu delta,
/// latar hitam. Panel kecil = kasus sulit sampling BRDF saja.
fn scene_panel(panel: f64, emission: f64) -> Scene {
    let mut scene = Scene::default();
    scene.background = [0.0; 3];
    let mut floor = Object::new("lantai",
                                prim::plane("lantai", 14.0, 14.0));
    floor.color = [0.9, 0.9, 0.9];
    floor.roughness = 1.0;
    scene.objects.push(floor);
    let mut pm = prim::plane("panel", panel, panel);
    pm.translate([0.0, 0.5, 3.2]);
    let mut panel_obj = Object::new("panel", pm);
    panel_obj.emission = [emission; 3];
    panel_obj.roughness = 1.0;
    scene.objects.push(panel_obj);
    scene.camera = Camera { position: [0.0, -6.5, 3.4],
                            target: [0.0, 0.3, 0.4],
                            up: [0.0, 0.0, 1.0], fov_deg: 50.0, ..Camera::default() };
    scene
}

fn mean_lum_seeds(scene: &Scene, mis: bool, samples: usize,
                  seeds: &[u64]) -> Vec<f64> {
    seeds.iter().map(|&seed| {
        let mut s = settings(48, 36);
        s.samples = samples;
        s.bounces = 2;
        s.mis = mis;
        s.seed = seed;
        lum(render_pathtrace(scene, &s).mean())
    }).collect()
}

fn variance(v: &[f64]) -> f64 {
    let m = v.iter().sum::<f64>() / v.len() as f64;
    v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / v.len() as f64
}

#[test]
fn mis_power_heuristic_dan_pdf_konsisten() {
    // Bobot dua teknik berjumlah 1; delta menang penuh; nol kalah.
    for (a, b) in [(0.3, 0.7), (2.0, 0.5), (1.0, 1.0)] {
        let (wa, wb) = (mis_power_heuristic(a, b),
                        mis_power_heuristic(b, a));
        assert!((wa + wb - 1.0).abs() < 1e-12, "{a} {b}: {wa}+{wb}");
    }
    assert_eq!(mis_power_heuristic(f64::INFINITY, 0.4), 1.0);
    assert_eq!(mis_power_heuristic(0.4, f64::INFINITY), 0.0);
    assert_eq!(mis_power_heuristic(0.0, 0.0), 0.0);
    assert_eq!(mis_power_heuristic(0.0, 1.0), 0.0);
    // PDF BRDF diffuse murni di normal: (1-p_spec)/pi + specular
    // GGX alpha=1 di h=n: p_spec/(4pi), p_spec=0.05.
    let pdf = brdf_pdf(1.0, 0.0, [0.0, 0.0, 1.0], [0.0, 0.0, 1.0],
                       [0.0, 0.0, 1.0]);
    let expect = 0.9625 / std::f64::consts::PI;
    assert!((pdf - expect).abs() < 1e-9, "pdf {pdf} != {expect}");
    // Arah di bawah permukaan pdf nol; logam licin pdf specular
    // jauh lebih besar di arah cermin daripada diffuse.
    assert_eq!(brdf_pdf(0.5, 0.0, [0.0, 0.0, 1.0],
                        [0.0, 0.0, -1.0], [0.0, 0.0, 1.0]), 0.0);
    let mirror = brdf_pdf(0.05, 1.0, [0.0, 0.0, 1.0],
                          [0.0, 0.0, 1.0], [0.0, 0.0, 1.0]);
    assert!(mirror > 10.0, "pdf cermin {mirror}");
    // PDF area light: pick * d^2 / (area * cos).
    assert!((area_light_pdf(0.5, 2.0, 3.0, 0.5) - 4.5).abs() < 1e-12);
    assert_eq!(area_light_pdf(0.5, 2.0, 3.0, 0.0), 0.0);
}

#[test]
fn mis_panel_kecil_variansi_turun_energi_stabil() {
    let scene = scene_panel(0.7, 8.0);
    let seeds: Vec<u64> = (0..12).map(|i| 1000 + i * 7919).collect();
    let on = mean_lum_seeds(&scene, true, 16, &seeds);
    let off = mean_lum_seeds(&scene, false, 16, &seeds);
    let (von, voff) = (variance(&on), variance(&off));
    assert!(von < voff * 0.5,
            "variansi mean antar-seed MIS {von:e} vs tanpa {voff:e}");
    // Referensi sampel tinggi dua-duanya: energi sama (tidak
    // double-count), dan rata-rata MIS sampel rendah dekat ke sana.
    let ref_on = mean_lum_seeds(&scene, true, 384, &[42])[0];
    let ref_off = mean_lum_seeds(&scene, false, 384, &[43])[0];
    assert!(ref_on > 0.01, "scene terang {ref_on}");
    assert!((ref_on - ref_off).abs() < ref_on * 0.12,
            "energi MIS {ref_on} vs tanpa {ref_off} (double-count?)");
    let mean_on = on.iter().sum::<f64>() / on.len() as f64;
    assert!((mean_on - ref_on).abs() < ref_on * 0.15,
            "mean MIS 16spp {mean_on} vs referensi {ref_on}");
    // Deterministik untuk seed sama.
    let mut s = settings(32, 24);
    s.samples = 8; s.bounces = 2; s.seed = 777;
    assert_eq!(render_pathtrace(&scene, &s).pixels,
               render_pathtrace(&scene, &s).pixels);
}

#[test]
fn mis_panel_besar_energi_stabil() {
    let scene = scene_panel(5.0, 2.0);
    let ref_on = mean_lum_seeds(&scene, true, 256, &[7])[0];
    let ref_off = mean_lum_seeds(&scene, false, 256, &[8])[0];
    assert!(ref_on > 0.05, "scene terang {ref_on}");
    assert!((ref_on - ref_off).abs() < ref_on * 0.10,
            "panel besar: MIS {ref_on} vs tanpa {ref_off}");
}

#[test]
fn mis_lampu_delta_point_sun_spot_tidak_double() {
    // Tanpa permukaan beremisi, lampu delta berbobot MIS 1 dan
    // tidak ada rng tambahan: hasil identik MIS on/off.
    for light in [Light::point([2.0, -1.0, 4.0]),
                  Light::sun([-0.4, 0.2, -1.0]),
                  Light::spot([0.0, -2.0, 5.0], [0.0, 0.3, -1.0],
                              40.0)] {
        let mut scene = Scene::default();
        scene.background = [0.0; 3];
        let mut floor = Object::new("lantai",
                                    prim::plane("lantai", 12.0, 12.0));
        floor.color = [0.85; 3];
        floor.roughness = 0.7;
        scene.objects.push(floor);
        let mut sm = prim::sphere("bola", 1.0, 24, 16);
        sm.translate([0.0, 0.0, 1.0]);
        let mut bola = Object::new("bola", sm);
        bola.color = [0.8, 0.3, 0.2];
        bola.roughness = 0.35;
        scene.objects.push(bola);
        scene.lights.push(light);
        let mut s = settings(48, 36);
        s.samples = 16; s.bounces = 3; s.seed = 99;
        s.mis = true;
        let on = render_pathtrace(&scene, &s);
        s.mis = false;
        let off = render_pathtrace(&scene, &s);
        assert_eq!(on.pixels, off.pixels,
                   "lampu delta harus identik MIS on/off");
        assert!(lum(on.mean()) > 0.02, "terang {:?}", on.mean());
    }
}

/// Lantai + bola di atasnya + sun miring, untuk caustics.
fn scene_caustic(bola: Object) -> Scene {
    let mut scene = Scene::default();
    scene.background = [0.0; 3];
    let mut floor = Object::new("lantai",
                                prim::plane("lantai", 14.0, 14.0));
    floor.color = [0.9; 3];
    floor.roughness = 1.0;
    scene.objects.push(floor);
    scene.objects.push(bola);
    let mut sun = Light::sun([-0.35, 0.15, -1.0]);
    sun.energy = 4.0;
    scene.lights.push(sun);
    scene.camera = Camera { position: [4.5, -6.0, 3.6],
                            target: [0.0, 0.0, 0.7],
                            up: [0.0, 0.0, 1.0], fov_deg: 50.0, ..Camera::default() };
    scene
}

#[test]
fn caustics_dua_pantulan_kaca_dan_logam() {
    // Bola kaca (dielektrik licin): refraksi masuk + keluar =
    // 2 pantulan specular sebelum deposit di lantai.
    let mut gm = prim::sphere("kaca", 1.0, 32, 24);
    gm.translate([0.0, 0.0, 1.7]);
    let mut kaca = Object::new("kaca", gm);
    kaca.color = [1.0; 3];
    kaca.roughness = 0.05;
    kaca.metallic = 0.0;
    let scene = scene_caustic(kaca);
    let photons = build_caustic_photon_map(&scene, 20000, 2);
    let two: Vec<_> = photons.iter()
        .filter(|p| p.specular_bounces == 2).collect();
    assert!(two.len() > 50,
            "photon 2 pantulan kaca hanya {}", two.len());
    let power2: f64 = two.iter().map(|p| lum(p.power)).sum();
    assert!(power2 > 0.0 && power2.is_finite());
    // Tidak meledak: daya per photon terbatas normalisasi lama
    // 3*energi/n_rays (atenuasi tiap pantulan <= 1).
    let max_p = photons.iter().map(|p| lum(p.power))
        .fold(0.0f64, f64::max);
    assert!(max_p <= 3.0 * 4.0 / 20000.0 * 1.01,
            "daya photon maksimum {max_p:e}");
    assert!(photons.iter().all(|p| p.power.iter()
                .all(|v| v.is_finite() && *v >= 0.0)));
    // Batas 1 pantulan: tidak ada deposit 2 pantulan.
    let one = build_caustic_photon_map(&scene, 20000, 1);
    assert!(!one.is_empty());
    assert!(one.iter().all(|p| p.specular_bounces == 1));
    assert!(build_caustic_photon_map(&scene, 20000, 0).is_empty());

    // Dua bola logam melengkung: specular->specular->diffuse
    // dan/atau specular->diffuse->specular->diffuse harus ada.
    let mut scene2 = scene_caustic(Object::new(
        "dummy", prim::plane("dummy", 0.01, 0.01)));
    scene2.objects.retain(|o| o.name != "dummy");
    for (nama, x) in [("logam1", -1.3), ("logam2", 1.3)] {
        let mut m = prim::sphere(nama, 1.1, 32, 24);
        m.translate([x, 0.0, 1.8]);
        let mut o = Object::new(nama, m);
        o.color = [0.9, 0.85, 0.7];
        o.roughness = 0.05;
        o.metallic = 1.0;
        scene2.objects.push(o);
    }
    let ph2 = build_caustic_photon_map(&scene2, 40000, 2);
    let n_two = ph2.iter()
        .filter(|p| p.specular_bounces == 2).count();
    let n_via = ph2.iter().filter(|p| p.via_diffuse).count();
    assert!(n_two > 0,
            "logam melengkung: photon 2 pantulan {n_two}, via diffuse {n_via}");
    let power_tot: f64 = ph2.iter().map(|p| lum(p.power)).sum();
    assert!(power_tot.is_finite() && power_tot < 12.0,
            "total daya caustics {power_tot}");

    // Render: caustics 2 pantulan menambah cahaya vs mati,
    // hasil hingga dan deterministik.
    let mut s = settings(64, 48);
    s.samples = 8; s.bounces = 3; s.seed = 5;
    s.caustic_photons = 20000; s.caustic_bounces = 2;
    let with = render_pathtrace(&scene, &s);
    s.caustic_bounces = 0;
    let without = render_pathtrace(&scene, &s);
    assert!(lum(with.mean()) > lum(without.mean()),
            "caustics menambah cahaya: {:?} vs {:?}",
            with.mean(), without.mean());
    assert!(with.pixels.iter().all(|p| p.iter().all(|v| v.is_finite())));
    s.caustic_bounces = 2;
    assert_eq!(with.pixels, render_pathtrace(&scene, &s).pixels);
}

#[test]
fn chroma_key_alpha_feather_dan_spill() {
    let mut img = Image::new(4, 1, [0.0; 3]);
    img.pixels = vec![
        [0.0, 1.0, 0.0],    // hijau kunci persis
        [0.1, 0.85, 0.1],   // dekat kunci: zona feather
        [0.2, 0.85, 0.25],  // foreground kehijauan (spill)
        [0.9, 0.2, 0.2],    // merah foreground
    ];
    let out = chroma_key(&img, [0.0, 1.0, 0.0], 0.10, 0.20, 1.0);
    assert_eq!(out.alpha[0], 0.0);
    assert!(out.alpha[1] > 0.0 && out.alpha[1] < 1.0,
            "feather alpha {}", out.alpha[1]);
    assert_eq!(out.alpha[2], 1.0);
    assert_eq!(out.alpha[3], 1.0);
    // Spill penuh: kanal hijau foreground diturunkan ke kanal
    // lain terbesar (0.25); merah tidak berubah.
    assert!((out.img.pixels[2][1] - 0.25).abs() < 1e-9,
            "despill {:?}", out.img.pixels[2]);
    assert_eq!(out.img.pixels[3], [0.9, 0.2, 0.2]);
    // Spill mati = warna apa adanya; feather 0 = tepi keras.
    let raw = chroma_key(&img, [0.0, 1.0, 0.0], 0.10, 0.0, 0.0);
    assert_eq!(raw.img.pixels[2], [0.2, 0.85, 0.25]);
    assert!(raw.alpha.iter().all(|a| *a == 0.0 || *a == 1.0));
    // Node graph + parse helper.
    let kind = parse_comp_node_kind(
        &["chromakey", "r", "key", "0", "1", "0",
          "tolerance", "0.5", "feather", "0.1", "spill", "0.5"])
        .unwrap();
    assert_eq!(kind, CompNodeKind::ChromaKey {
        input: "r".into(), key: [0.0, 1.0, 0.0],
        tolerance: 0.5, feather: 0.1, spill: 0.5 });
    let mut scene = Scene::default();
    scene.background = [0.0, 1.0, 0.0];
    let mut g = CompGraph::default();
    g.set_node("r", CompNodeKind::Render { pathtrace: false,
                                           width: 16, height: 12,
                                           samples: 1 });
    g.set_node("k", kind);
    g.output = Some("k".into());
    let ci = g.evaluate(&scene, &[]).unwrap();
    assert!(ci.alpha.iter().all(|a| *a == 0.0),
            "latar hijau ter-key habis: {:?}", &ci.alpha[..4]);
}

#[test]
fn lens_distortion_barrel_pincushion() {
    let (w, h) = (65, 65);
    let mut img = Image::new(w, h, [0.0; 3]);
    img.pixels[32 * w + 48] = [1.0; 3]; // titik kanan dari pusat
    let centroid_x = |im: &Image| {
        let (mut sx, mut sw) = (0.0, 0.0);
        for y in 0..h { for x in 0..w {
            let v = lum(im.pixel(x, y));
            sx += x as f64 * v; sw += v;
        } }
        sx / sw
    };
    // Identitas.
    assert_eq!(lens_distortion(&img, 0.0, 0.0).pixels, img.pixels);
    // Barrel k1>0: titik tertarik ke pusat; pincushion k1<0:
    // terdorong ke tepi; k2 saja juga barrel.
    let barrel = centroid_x(&lens_distortion(&img, 0.5, 0.0));
    let pincushion = centroid_x(&lens_distortion(&img, -0.3, 0.0));
    let barrel_k2 = centroid_x(&lens_distortion(&img, 0.0, 2.0));
    assert!(barrel > 32.0 && barrel < 47.0, "barrel cx {barrel}");
    assert!(pincushion > 49.0, "pincushion cx {pincushion}");
    assert!(barrel_k2 > 32.0 && barrel_k2 < 47.5, "barrel k2 cx {barrel_k2}");
    // Barrel kuat pada gambar penuh: sudut menyampling keluar
    // gambar (alpha 0), pusat tetap alpha 1.
    let solid = Image::new(w, h, [0.8; 3]);
    let d = lens_distortion(&solid, 1.0, 0.0);
    assert_eq!(d.alpha[0], 0.0);
    assert_eq!(d.alpha[32 * w + 32], 1.0);
    // Parse helper + node.
    assert_eq!(parse_comp_node_kind(
                   &["lensdistortion", "r", "k1", "-0.2", "k2", "0.05"])
                   .unwrap(),
               CompNodeKind::LensDistortion { input: "r".into(),
                                              k1: -0.2, k2: 0.05 });
    assert!(parse_comp_node_kind(&["ngawur", "r"]).is_err());
}

fn seq_dua_klip() -> Sequencer {
    let mut seq = Sequencer::default();
    seq.clips.push(SeqClip { path: "a.mp4".into(), trim_start: 0.0,
                             duration: Some(2.0) });
    seq.clips.push(SeqClip { path: "b.mp4".into(), trim_start: 0.0,
                             duration: Some(2.0) });
    seq
}

#[test]
fn sequencer_wipe_slide_dan_speed_ramp_filter() {
    assert_eq!(SeqTransition::parse("wipe").unwrap(),
               SeqTransition::WipeLeft);
    assert_eq!(SeqTransition::parse("slideright").unwrap()
                   .xfade_name(), "slideright");
    assert!(SeqTransition::parse("zoom").is_err());

    let mut seq = seq_dua_klip();
    seq.set_transition(SeqTransition::WipeLeft, 0.4);
    seq.set_speed(0, 2.0); // klip 0: 2s -> 1s
    let f = sequencer_filter_complex(&seq, 24.0, 160, 120).unwrap();
    assert!(f.contains("xfade=transition=wipeleft:duration=0.400:\
                        offset=0.600"), "filter: {f}");
    assert!(f.contains("setpts=PTS/2.000000"), "filter: {f}");
    assert!((seq.clip_output_duration(0) - 1.0).abs() < 1e-9);
    assert!((seq.total_duration() - (1.0 + 2.0 - 0.4)).abs() < 1e-9);

    seq.set_transition(SeqTransition::SlideUp, 0.5);
    let f = sequencer_filter_complex(&seq, 24.0, 160, 120).unwrap();
    assert!(f.contains("xfade=transition=slideup"), "filter: {f}");

    // Ramp 0.5 -> 2 sepanjang 2 detik sumber:
    // durasi = 2*ln(4)/1.5 = 1.848..., filter setpts log.
    let ramp = SeqClipSpeed::ramp(0, 0.5, 2.0);
    assert!((ramp.output_duration(2.0)
             - 2.0 * 4.0f64.ln() / 1.5).abs() < 1e-9);
    seq.set_speed_ramp(0, 0.5, 2.0);
    let f = sequencer_filter_complex(&seq, 24.0, 160, 120).unwrap();
    assert!(f.contains("log(") && f.contains("/TB'"),
            "filter ramp: {f}");
    // Kecepatan tak valid / klip tak ada = error jelas.
    seq.set_speed(1, 0.0);
    assert!(sequencer_filter_complex(&seq, 24.0, 160, 120).is_err());
    seq.set_speed(9, 1.5);
    assert!(sequencer_filter_complex(&seq, 24.0, 160, 120).is_err());
}

#[test]
fn sequencer_wipe_speed_ramp_mp4_nyata() {
    use std::process::Command;
    let dir = std::env::temp_dir()
        .join(format!("perbaikan4-seq-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mk = |name: &str, color: &str| -> Option<String> {
        let path = dir.join(name).to_string_lossy().into_owned();
        let ok = Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-f", "lavfi", "-i",
                   &format!("color=c={color}:s=160x120:r=24:d=1"),
                   "-c:v", "libx264", "-pix_fmt", "yuv420p", &path])
            .status().map(|s| s.success()).unwrap_or(false);
        if ok { Some(path) } else { None }
    };
    let (Some(red), Some(blue)) = (mk("red.mp4", "red"),
                                   mk("blue.mp4", "blue")) else {
        return; // ffmpeg tidak ada: filter sudah dites di atas
    };
    let mut seq = Sequencer::default();
    seq.clips.push(SeqClip { path: red, trim_start: 0.0,
                             duration: Some(1.0) });
    seq.clips.push(SeqClip { path: blue, trim_start: 0.0,
                             duration: Some(1.0) });
    // Klip merah ramp 0.5->1 (1s sumber -> 1.386s), biru 2x
    // (1s -> 0.5s), wipe 0.3s: total ~1.586s.
    seq.set_speed_ramp(0, 0.5, 1.0);
    seq.set_speed(1, 2.0);
    seq.set_transition(SeqTransition::WipeLeft, 0.3);
    let out = dir.join("wipe.mp4").to_string_lossy().into_owned();
    let msg = render_sequencer(&seq, &out, 24.0, 160, 120).unwrap();
    assert!(msg.contains("wipeleft"), "{msg}");
    assert!(std::fs::metadata(&out).unwrap().len() > 1000);
    // Durasi nyata via ffprobe bila ada.
    if let Ok(probe) = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format=duration",
               "-of", "csv=p=0", &out]).output() {
        let dur: f64 = String::from_utf8_lossy(&probe.stdout)
            .trim().parse().unwrap_or(0.0);
        assert!((dur - seq.total_duration()).abs() < 0.3,
                "durasi MP4 {dur} vs hitungan {}",
                seq.total_duration());
    }
    // Frame tengah transisi (offset 1.086 + 0.15) harus memuat
    // merah dan biru sekaligus (wipe, bukan potong/fade penuh).
    let frame = dir.join("frame.png").to_string_lossy().into_owned();
    let t = format!("{:.3}", seq.clip_output_duration(0) - 0.15);
    let ok = Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-ss", &t, "-i", &out,
               "-frames:v", "1", &frame])
        .status().map(|s| s.success()).unwrap_or(false);
    if ok {
        let bytes = std::fs::read(&frame).unwrap();
        let (_, _, px) = sculpta_core::perbaikan2_media::decode_png_rgb(
            &bytes).unwrap();
        let has_red = px.iter().any(|p| p[0] > 0.5 && p[2] < 0.3);
        let has_blue = px.iter().any(|p| p[2] > 0.5 && p[0] < 0.3);
        assert!(has_red && has_blue,
                "frame wipe memuat merah {has_red} biru {has_blue}");
    }
    // Slide juga render nyata.
    seq.set_transition(SeqTransition::SlideLeft, 0.3);
    let out2 = dir.join("slide.mp4").to_string_lossy().into_owned();
    render_sequencer(&seq, &out2, 24.0, 160, 120).unwrap();
    assert!(std::fs::metadata(&out2).unwrap().len() > 1000);
    let _ = std::fs::remove_dir_all(&dir);
}
