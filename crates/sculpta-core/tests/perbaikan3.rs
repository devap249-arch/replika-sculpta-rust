//! Tes perbaikan kekurangan putaran 3: volumetrik heterogen,
//! denoise AOV, caustics adaptif, thicken, fluid skala besar,
//! uvpack/paint3d/fcurve/shadergroup, bundle adjustment, GLB
//! TANGENT/KHR_animation_pointer/skin+parenting, TTF kern+
//! ligature, USD animasi penuh, boolean fitur tipis.
use sculpta_core::anim::{self, Bone, Ease};
use sculpta_core::mesh::*;
use sculpta_core::perbaikan3::*;
use sculpta_core::render::*;
use sculpta_core::{export, run_script, sim, stage6};

fn settings(w: usize, h: usize) -> RenderSettings {
    RenderSettings { width: w, height: h, supersample: 1,
                     ..Default::default() }
}

#[test]
fn noise3_deterministik_dan_densitas_heterogen() {
    let p = [0.37, -1.2, 2.5];
    assert_eq!(noise3(p), noise3(p));
    assert!((0.0..=1.0).contains(&noise3(p)));
    // Kontinuitas: geser kecil -> nilai berubah kecil.
    assert!((noise3(p) - noise3([p[0] + 0.01, p[1], p[2]])).abs()
            < 0.05);
    // amp 0 = homogen persis; amp 1 bervariasi antar titik.
    assert_eq!(volume_density_at(0.3, p, 1.5, 0.0), 0.3);
    let vals: Vec<f64> = (0..20).map(|i| {
        volume_density_at(0.3, [i as f64 * 0.7, 0.0, 0.0], 1.5, 1.0)
    }).collect();
    let (lo, hi) = vals.iter().fold((f64::INFINITY, f64::NEG_INFINITY),
        |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    assert!(hi - lo > 0.15, "densitas heterogen bervariasi {lo}..{hi}");
    // Transmittance homogen eksak; heterogen beda antar sinar.
    let tr_h = volume_transmittance(0.3, [0.0; 3], [1.0, 0.0, 0.0],
                                    0.0, 2.0, 1.5, 0.0);
    assert!((tr_h - (-0.6f64).exp()).abs() < 1e-12);
    let trs: Vec<f64> = (0..8).map(|i| {
        volume_transmittance(0.3, [0.0, i as f64 * 0.9, 0.0],
                             [1.0, 0.0, 0.0], 0.0, 3.0, 1.5, 1.0)
    }).collect();
    let spread = trs.iter().fold(0.0f64, |a, v| a.max(*v))
        - trs.iter().fold(1.0f64, |a, v| a.min(*v));
    assert!(spread > 0.03, "transmittance heterogen menyebar {trs:?}");
}

#[test]
fn volumetrik_noise_render_beda_dari_homogen() {
    let script = "plane lantai 12 12\ncolor lantai 0.85 0.85 0.85\n\
                  box kotak 1.6 1.6 1.6 at 0 0 0.8\n\
                  color kotak 0.85 0.25 0.2\n\
                  camera 5 -6 3.5 look 0 0 0.8 fov 45\n\
                  light sun -0.4 0.3 -1 energy 3\n\
                  volume 0.16 color 0.85 0.9 0.95 min -4 -4 0 max 4 4 3.5\n";
    let scene = run_script(script).unwrap().scene;
    let mut st = settings(96, 72);
    let homogen = render_raster(&scene, &st);
    st.volume_noise_scale = 1.4;
    st.volume_noise_amp = 1.0;
    let heterogen = render_raster(&scene, &st);
    let beda: f64 = homogen.pixels.iter().zip(&heterogen.pixels)
        .map(|(a, b)| (a[0] - b[0]).abs()).sum::<f64>()
        / homogen.pixels.len() as f64;
    assert!(beda > 0.005, "noise mengubah gambar, beda rata {beda}");
    // DSL volume ... noise + render denoise-aov jalan.
    let dir = std::env::temp_dir().join("sculpta-p3-vol.png");
    let script2 = format!(
        "{}volume 0.16 noise 1.4 1.0\n\
         render {} pathtrace 64 48 samples 4 denoise-aov caustics 4000\n",
        script, dir.display());
    let r = run_script(&script2).unwrap();
    assert!(r.log.iter().any(|l| l.contains("noise skala=1.4")));
    assert!(std::path::Path::new(&dir).exists());
}

#[test]
fn denoise_aov_meratakan_tanpa_mengaburkan_tepi_albedo() {
    // Gambar noisy: kiri merah, kanan biru, noise deterministik.
    let (w, h) = (64usize, 48usize);
    let mut img = Image::new(w, h, [0.0; 3]);
    let mut albedo = vec![[0.0; 3]; w * h];
    let normal = vec![[0.0, 0.0, 1.0]; w * h];
    let mut seed = 12345u64;
    let mut rnd = move || {
        seed = seed.wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((seed >> 33) % 1000) as f64 / 1000.0 - 0.5
    };
    for y in 0..h {
        for x in 0..w {
            let base = if x < w / 2 { [0.8, 0.1, 0.1] }
                       else { [0.1, 0.1, 0.8] };
            albedo[y * w + x] = base;
            img.pixels[y * w + x] = [base[0] + rnd() * 0.3,
                                     base[1] + rnd() * 0.3,
                                     base[2] + rnd() * 0.3];
        }
    }
    let out = denoise_aov(&img, &albedo, &normal, 1.0);
    let var = |im: &Image, x0: usize, x1: usize| -> f64 {
        let mut vals = Vec::new();
        for y in 4..h - 4 {
            for x in x0..x1 { vals.push(im.pixels[y * w + x][0]); }
        }
        let mean = vals.iter().sum::<f64>() / vals.len() as f64;
        vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>()
            / vals.len() as f64
    };
    assert!(var(&out, 4, 24) < var(&img, 4, 24) * 0.35,
            "varians area rata turun kuat");
    // Tepi albedo tetap tajam: piksel tepat kiri tepi tetap merah,
    // tepat kanan tetap biru.
    let kiri = out.pixels[(h / 2) * w + w / 2 - 2];
    let kanan = out.pixels[(h / 2) * w + w / 2 + 1];
    assert!(kiri[0] > 0.6 && kiri[2] < 0.3, "kiri merah {kiri:?}");
    assert!(kanan[2] > 0.6 && kanan[0] < 0.3, "kanan biru {kanan:?}");
}

#[test]
fn photon_grid_gather_radius_adaptif() {
    // 30 photon rapat di origin + 1 jauh.
    let mut photons: Vec<(V3, [f64; 3])> = (0..30).map(|i| {
        ([(i % 5) as f64 * 0.05, (i / 5) as f64 * 0.05, 0.0],
         [0.01, 0.008, 0.004])
    }).collect();
    photons.push(([10.0, 10.0, 0.0], [1.0, 1.0, 1.0]));
    let grid = PhotonGrid::new(photons);
    let dekat = grid.gather([0.1, 0.1, 0.0]);
    assert!(dekat[0] > 0.05, "caustics terkumpul {dekat:?}");
    assert_eq!(grid.gather([5.0, 5.0, 0.0]), [0.0; 3]);
    // Photon jarang: radius membesar sampai menemukan.
    let jarang = PhotonGrid::new(vec![
        ([0.9, 0.0, 0.0], [0.05, 0.05, 0.05])]);
    assert!(jarang.gather([0.0; 3])[0] > 0.0,
            "radius adaptif menjangkau photon jarang");
}

#[test]
fn thicken_cloth_bake_jadi_manifold_dan_animasi_jalan() {
    let r = run_script(
        "cloth kain 3 2.4 10 8 at 0 0 3 pin top wind 1 0 0 \
         floor 0 frames 1 13 sciter 3\n\
         thicken kain 0.04\ncheck kain\n").unwrap();
    let obj = r.scene.get("kain").unwrap();
    let aud = audit(&obj.mesh);
    assert!(aud.is_closed_manifold(), "thicken manifold: {}",
            aud.summary());
    assert!(aud.volume.abs() > 0.05, "volume kain tebal {}",
            aud.volume);
    // Bake shape key ikut menebal: frame akhir tetap manifold.
    let ev = anim::evaluate(&r.scene, 13.0);
    let aud2 = audit(&ev.get("kain").unwrap().mesh);
    assert!(aud2.is_closed_manifold(),
            "frame bake tebal manifold: {}", aud2.summary());
    assert_eq!(obj.mesh.vertices.len(),
               ev.get("kain").unwrap().mesh.vertices.len());
}

#[test]
fn thicken_softbody_berongga() {
    let r = run_script(
        "sphere bola 1 at 0 0 1.2\nsubdivide bola 1\n\
         softbody bola frames 1 7 floor 0\nthicken bola 0.08\n")
        .unwrap();
    let aud = audit(&r.scene.get("bola").unwrap().mesh);
    assert!(aud.is_closed_manifold(), "{}", aud.summary());
    // Volume kulit berongga jauh lebih kecil dari bola penuh 4,19.
    assert!(aud.volume > 0.1 && aud.volume < 2.0,
            "volume berongga {}", aud.volume);
    assert!(thicken_mesh(&r.scene.get("bola").unwrap().mesh, 0.0)
            .is_err());
}

#[test]
fn fluid_fast_9000_partikel_dan_permukaan_halus() {
    let params = sim::FluidParams {
        count: 9000, origin: [0.0, 0.0, 1.6], size: [2.2, 2.2, 2.2],
        gravity: -9.8, floor: 0.0, bounds: [2.6, 2.6],
        viscosity: 0.5, fps: 24.0, seed: 777,
    };
    let t0 = std::time::Instant::now();
    let frames = simulate_fluid_fast(6, &params);
    let elapsed = t0.elapsed();
    assert_eq!(frames.len(), 6);
    assert!(frames[0].len() >= 8000,
            "partikel terisi {}", frames[0].len());
    for fr in &frames {
        for p in fr {
            assert!(p.iter().all(|v| v.is_finite()));
            assert!(p[2] >= -0.01 && p[0].abs() <= 2.61
                    && p[1].abs() <= 2.61, "dalam domain {p:?}");
        }
    }
    // Batas longgar anti-O(n^2): versi lama 9000 partikel akan
    // jauh di atas ini.
    assert!(elapsed.as_secs_f64() < 30.0,
            "fluid fast 9000x6 frame {:?} ", elapsed);
    // Permukaan halus: smoothing medan menurunkan kekasaran
    // Laplacian vertex dibanding tanpa smoothing.
    let spacing = (2.2f64.powi(3) / 9000.0).cbrt();
    let centers = &frames[5];
    let rough = |smooth: usize| -> f64 {
        let mut p = sim::FluidSurfaceParams::auto(spacing);
        p.smooth = smooth;
        let mesh = sim::fluid_surface_mesh_ex("air", centers,
                                              spacing, &p).unwrap();
        assert!(audit(&mesh).is_closed_manifold());
        // Kekasaran: rata-rata jarak vertex ke centroid tetangga.
        let mut adj: Vec<Vec<u32>> =
            vec![Vec::new(); mesh.vertices.len()];
        for f in &mesh.faces {
            for i in 0..3 {
                adj[f[i] as usize].push(f[(i + 1) % 3]);
            }
        }
        let mut total = 0.0;
        for (i, v) in mesh.vertices.iter().enumerate() {
            if adj[i].is_empty() { continue; }
            let mut c = [0.0; 3];
            for &j in &adj[i] { c = add(c, mesh.vertices[j as usize]); }
            c = scale(c, 1.0 / adj[i].len() as f64);
            total += len(sub(*v, c));
        }
        total / mesh.vertices.len() as f64
    };
    assert!(rough(6) < rough(0), "smoothing medan menghaluskan");
    // DSL fluid fast count besar diterima.
    let r = run_script(
        "fluid air count 8000 at 0 0 1.6 size 2.2 2.2 2.2 \
         bounds 2.6 2.6 floor 0 frames 1 3 fast\n").unwrap();
    assert!(r.log.iter().any(|l| l.contains("spatial-hash")));
}

#[test]
fn uvpack_paint3d_fcurve_shadergroup() {
    // UV pack: dua komponen terpisah dengan UV di luar 0..1.
    let mut r = run_script(
        "box a 1 1 1\nuv a box 3\nbox b 1 1 1 at 3 0 0\nuv b box 2\n")
        .unwrap();
    // Gabung manual jadi satu mesh dua island.
    let mut mesh = r.scene.get("a").unwrap().mesh.clone();
    mesh.merge(&r.scene.get("b").unwrap().mesh.clone());
    let islands = uv_pack(&mut mesh, 0.01).unwrap();
    // UV per-corner (putaran 4): tiap kubus box-unwrap = 6 island
    // muka berseam, dua kubus = 12 island (dulu per-vertex: 2).
    assert_eq!(islands, 12);
    for uv in &mesh.uvs {
        assert!((0.0..=1.0).contains(&uv[0])
                && (0.0..=1.0).contains(&uv[1]),
                "UV dalam 0..1 {uv:?}");
    }
    // DSL uvpack + paint3d.
    let r2 = run_script(
        "sphere bola 1 at 0 0 1\nsubdivide bola 2\nuv bola box 2\n\
         uvpack bola\npaint3d bola 0 0 2 0.7 1 0 0\n").unwrap();
    // Per-corner: bola box-unwrap terpecah jadi banyak island seam.
    assert!(r2.log.iter().any(|l| l.contains("uvpack bola:")
        && l.contains("island dipack")));
    let bola = r2.scene.get("bola").unwrap();
    assert_eq!(bola.mesh.vertex_colors.len(),
               bola.mesh.vertices.len());
    // Vertex teratas (dekat titik paint) kemerahan.
    let top = bola.mesh.vertices.iter().enumerate()
        .max_by(|a, b| a.1[2].partial_cmp(&b.1[2]).unwrap())
        .unwrap().0;
    assert!(bola.mesh.vertex_colors[top][0] > 0.9,
            "paint3d mewarnai titik permukaan {:?}",
            bola.mesh.vertex_colors[top]);

    // F-curve copy antar target + offset, mirror antar frame.
    let r3 = run_script(
        "box a 1 1 1\nbox b 1 1 1 at 3 0 0\nanim range 1 25 fps 24\n\
         keyframe a 1 loc 0 0 0\nkeyframe a 13 loc 0 0 1\n\
         keyframe a 25 loc 0 0 0\n\
         fcurve a copy b loc offset 2\n").unwrap();
    let track = r3.scene.anim.track("b", "loc").unwrap();
    assert_eq!(track.keys.len(), 3);
    assert!((track.keys[1].frame - 15.0).abs() < 1e-9);
    let mut anim2 = r3.scene.anim.clone();
    let n = fcurve_mirror(&mut anim2, "a", Some("loc"), 1.0, 13.0)
        .unwrap();
    assert_eq!(n, 2);
    let ta = anim2.track("a", "loc").unwrap();
    // Key frame 1 (z=0) <-> 13 (z=1) bertukar tempat.
    let at1 = ta.keys.iter().find(|k| k.frame == 1.0).unwrap();
    let at13 = ta.keys.iter().find(|k| k.frame == 13.0).unwrap();
    assert_eq!(at1.values[2], 1.0);
    assert_eq!(at13.values[2], 0.0);
    assert!(fcurve_copy(&mut anim2, "tidakada", "b", None, 0.0)
            .is_err());

    // Shader group simpan + pakai ulang ke objek lain.
    let r4 = run_script(
        "box a 1 1 1\nbox b 1 1 1 at 3 0 0\n\
         shader a node dasar principled color 0.9 0.2 0.2 roughness 0.3\n\
         shader a output dasar\n\
         shadergroup save merah a\nshadergroup apply merah b\n\
         shadergroup list\n").unwrap();
    assert!(r4.scene.get("b").unwrap().shader.is_some());
    assert_eq!(r4.scene.get("a").unwrap().shader,
               r4.scene.get("b").unwrap().shader);
    let _ = &mut r;
}

#[test]
fn bundle_adjustment_rms_turun() {
    // Scene sintetik: 3 kamera, 14 titik, observasi eksak.
    let focal = 800.0;
    let (cx, cy) = (320.0, 240.0);
    let true_cams = vec![
        BundleCamera::from_look_at([-4.0, -6.0, 3.0], [0.0, 0.0, 1.0]),
        BundleCamera::from_look_at([0.0, -7.0, 4.0], [0.0, 0.0, 1.0]),
        BundleCamera::from_look_at([4.0, -6.0, 2.5], [0.0, 0.0, 1.0]),
    ];
    let mut true_points = Vec::new();
    for i in 0..14 {
        true_points.push([
            (i % 5) as f64 * 0.8 - 1.6,
            (i / 5) as f64 * 0.9 - 0.9,
            0.4 + (i % 3) as f64 * 0.7,
        ]);
    }
    let mut obs = Vec::new();
    for (ci, cam) in true_cams.iter().enumerate() {
        for (pi, p) in true_points.iter().enumerate() {
            obs.push((ci, pi, cam.project(*p, focal, cx, cy)));
        }
    }
    // Tebakan awal terganggu: kamera 1-2 geser, titik acak kasar.
    let mut guess_cams = true_cams.clone();
    guess_cams[1] = BundleCamera::from_look_at(
        [0.35, -6.6, 4.3], [0.1, 0.0, 0.9]);
    guess_cams[2] = BundleCamera::from_look_at(
        [3.6, -6.4, 2.9], [-0.1, 0.1, 1.1]);
    let guess_points: Vec<V3> = true_points.iter().enumerate()
        .map(|(i, p)| [p[0] + 0.08 * ((i % 3) as f64 - 1.0),
                       p[1] - 0.06, p[2] + 0.05])
        .collect();
    let result = bundle_adjust(&guess_cams, &guess_points, &obs,
                               focal, cx, cy, 30).unwrap();
    assert!(result.rms_before > 2.0,
            "rms awal besar {:.3}", result.rms_before);
    assert!(result.rms_after < result.rms_before * 0.1,
            "rms turun {:.3} -> {:.3}",
            result.rms_before, result.rms_after);
    assert!(result.rms_after < 0.5,
            "rms akhir kecil {:.3}px", result.rms_after);
    // Titik hasil dekat titik benar (gauge kamera 0 ditahan).
    let err: f64 = result.points.iter().zip(&true_points)
        .map(|(a, b)| len(sub(*a, *b))).sum::<f64>()
        / true_points.len() as f64;
    assert!(err < 0.05, "titik pulih, err rata {err:.4}");

    // Lewat DSL: bangun script dari observasi yang sama.
    let mut script = String::new();
    for (i, p) in guess_points.iter().enumerate() {
        script.push_str(&format!("bundle_point p{} {} {} {}\n",
                                 i, p[0], p[1], p[2]));
    }
    let cam_pos = [[-4.0, -6.0, 3.0], [0.35, -6.6, 4.3],
                   [3.6, -6.4, 2.9]];
    let cam_look = [[0.0, 0.0, 1.0], [0.1, 0.0, 0.9],
                    [-0.1, 0.1, 1.1]];
    for i in 0..3 {
        script.push_str(&format!(
            "bundle_cam {} {} {} {} look {} {} {}\n", i + 1,
            cam_pos[i][0], cam_pos[i][1], cam_pos[i][2],
            cam_look[i][0], cam_look[i][1], cam_look[i][2]));
    }
    for (ci, pi, uv) in &obs {
        script.push_str(&format!("bundle_obs {} p{} {} {}\n",
                                 ci + 1, pi, uv[0], uv[1]));
    }
    script.push_str("bundle_solve 800 320 240 rounds 30 apply\n");
    let r = run_script(&script).unwrap();
    let log = r.log.iter().find(|l| l.contains("bundle_solve"))
        .unwrap();
    assert!(log.contains("rms"), "{log}");
    assert!(r.scene.anim.track("camera", "loc").is_some());
}

#[test]
fn glb_morph_tangent_dan_khr_animation_pointer() {
    let r = run_script(
        "box kotak 1.6 1.6 1.6 at 0 0 0.8\nuv kotak box\n\
         shapekey kotak gepeng\nscale kotak 1.4 1 0.5\n\
         shapekey kotak gepeng\n\
         anim range 1 25 fps 24\n\
         keyframe camera 1 loc 6 -6 4 look 0 0 0.8 fov 50\n\
         keyframe camera 25 loc 5 -6 4 look 0 0 0.8 fov 35\n")
        .unwrap();
    let glb = export::to_glb(&r.scene);
    let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap())
        as usize;
    let json = String::from_utf8_lossy(&glb[20..20 + json_len])
        .to_string();
    assert!(json.contains("\"TANGENT\""), "atribut+target TANGENT");
    assert!(json.matches("\"TANGENT\"").count() >= 2,
            "TANGENT atribut dan morph delta");
    assert!(json.contains("KHR_animation_pointer"));
    assert!(json.contains("/cameras/0/perspective/yfov"));
    assert!(json.contains("\"extensionsUsed\""));
    assert!(json.contains("sculpta_fov_track"),
            "extras lama tetap ada");
}

#[test]
fn glb_skin_parenting_wrapper() {
    // Satu objek ber-skin dengan induk + anak + transform sendiri.
    let mut r = run_script(
        "box induk 1 1 1 at 0 0 0.5\n\
         box lengan 0.6 0.6 4 at 0 0 2\n\
         box ujung 0.4 0.4 0.4 at 0 0 4.2\n\
         parent lengan induk\nparent ujung lengan\n\
         anim range 1 11 fps 24\n\
         keyframe induk 1 loc 0 0 0\nkeyframe induk 11 loc 1 0 0\n\
         keyframe lengan 1 loc 0 0 0\nkeyframe lengan 11 loc 0 0.5 0\n")
        .unwrap();
    let anim = &mut r.scene.anim;
    anim.bones.push(Bone { name: "bahu".into(), head: [0.0, 0.0, 0.0],
                           tail: [0.0, 0.0, 2.0], parent: None });
    anim.bones.push(Bone { name: "siku".into(), head: [0.0, 0.0, 2.0],
                           tail: [0.0, 0.0, 4.0],
                           parent: Some("bahu".into()) });
    let weights: Vec<f64> = r.scene.objects[1].mesh.vertices.iter()
        .map(|v| if v[2] > 2.0 { 1.0 } else { 0.0 }).collect();
    anim.weights.push(("lengan".into(), "siku".into(), weights));
    anim.set_key("bone:bahu", "rot", 1.0, vec![0.0, 0.0, 0.0],
                 Ease::Linear);
    anim.set_key("bone:bahu", "rot", 11.0, vec![45.0, 0.0, 0.0],
                 Ease::Linear);
    let glb = export::to_glb(&r.scene);
    let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap())
        as usize;
    let json = String::from_utf8_lossy(&glb[20..20 + json_len])
        .to_string();
    // Node lengan: skin + translation (wrapper), anak-anaknya
    // memuat ujung + joint bahu (+dummy).
    let lengan_at = json.find("\"name\":\"lengan\"").unwrap();
    let lengan_json = &json[lengan_at..(lengan_at + 260)
        .min(json.len())];
    assert!(lengan_json.contains("\"skin\":0"), "{lengan_json}");
    assert!(lengan_json.contains("\"translation\""), "{lengan_json}");
    assert!(lengan_json.contains("\"children\""), "{lengan_json}");
    // Induk memuat lengan sebagai anak; joint bahu bukan root scene.
    let induk_at = json.find("\"name\":\"induk\"").unwrap();
    let induk_json = &json[induk_at..(induk_at + 200).min(json.len())];
    assert!(induk_json.contains("\"children\":[1]"), "{induk_json}");
    // Urutan node: induk0 lengan1 ujung2 kamera3 bahu4 siku5 dummy6.
    assert!(lengan_json.contains('2') && lengan_json.contains('4'),
            "anak ujung+bahu di node lengan: {lengan_json}");
    let roots_at = json.find("\"scenes\":[{\"nodes\":[").unwrap();
    let roots = &json[roots_at..(roots_at + 60).min(json.len())];
    assert!(!roots.contains(",4") && !roots.contains("[4"),
            "joint bahu bukan root: {roots}");
}

#[test]
fn ttf_kerning_dan_ligature() {
    let path = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf";
    let Ok(font) = std::fs::read(path) else {
        eprintln!("font DejaVu tidak ada, tes TTF dilewati");
        return;
    };
    // "AV" punya kern negatif besar di DejaVu: lebar kerned lebih
    // sempit dari layout tanpa kern (advance mentah).
    let (mesh, stats) = text_ttf_mesh_kerned("teks", &font, "AV To",
                                             1.0, 0.2).unwrap();
    assert!(stats.kern_pairs_applied >= 2,
            "pasangan kern terpakai {}", stats.kern_pairs_applied);
    assert!(audit(&mesh).bad_edges == 0);
    let plain = sculpta_core::perbaikan2_media::text_ttf_mesh(
        "teks", &font, "AV To", 1.0, 0.2).unwrap();
    let plain_w = plain.bbox().1[0] - plain.bbox().0[0];
    let kerned_w = mesh.bbox().1[0] - mesh.bbox().0[0];
    assert!(kerned_w < plain_w - 0.05,
            "kerning menyempitkan: {kerned_w:.3} vs {plain_w:.3}");
    // Ligature fi/fl tersedia di cmap DejaVu (U+FB01/FB02).
    let (mesh2, stats2) = text_ttf_mesh_kerned(
        "teks", &font, "fi fl ffi", 1.0, 0.2).unwrap();
    assert_eq!(stats2.ligatures_applied, 3);
    assert!(!mesh2.faces.is_empty());
    // DSL textttfkern.
    let r = run_script(&format!(
        "textttfkern judul {} 0.9 0.18 AV fi\n", path)).unwrap();
    assert!(r.log.iter().any(|l| l.contains("textttfkern judul kern=")));
    assert!(r.scene.get("judul").is_some());
}

#[test]
fn usd_animasi_material_dan_kamera_lengkap() {
    let dir = std::env::temp_dir().join("sculpta-p3-scene.usda");
    let script = format!(
        "box kotak 1.6 1.6 1.6 at 0 0 0.8\ncolor kotak 0.2 0.4 0.9\n\
         anim range 1 25 fps 24\n\
         keyframe kotak 1 loc 0 0 0 color 0.2 0.4 0.9 roughness 0.8\n\
         keyframe kotak 25 loc 0 0 1 color 0.9 0.2 0.2 roughness 0.2 \
         metallic 0.9 emission 0.5 0.1 0\n\
         keyframe camera 1 loc 6 -6 4 look 0 0 0.8 fov 50\n\
         keyframe camera 25 loc 4 -5 3 look 0 0 1.2 fov 35\n\
         exportusd {}\n", dir.display());
    let r = run_script(&script).unwrap();
    let usda = std::fs::read_to_string(&dir).unwrap();
    for needle in ["inputs:diffuseColor.timeSamples",
                   "inputs:roughness.timeSamples",
                   "inputs:metallic.timeSamples",
                   "inputs:emissiveColor.timeSamples",
                   "xformOp:translate.timeSamples",
                   "xformOp:rotateXYZ.timeSamples",
                   "focalLength.timeSamples",
                   "startTimeCode", "def Camera"] {
        assert!(usda.contains(needle), "USDA memuat {needle}");
    }
    // Roundtrip parser USDA sendiri tetap membaca mesh+material.
    let (objects, camera) = stage6::from_usda(&usda).unwrap();
    assert_eq!(objects.len(), 1);
    assert!(camera.is_some());
    // Animasi material diterapkan renderanim (evaluate + apply).
    let mut ev = anim::evaluate(&r.scene, 25.0);
    apply_material_anim(&mut ev, &r.scene, 25.0);
    let o = ev.get("kotak").unwrap();
    assert!((o.color[0] - 0.9).abs() < 1e-9);
    assert!((o.roughness - 0.2).abs() < 1e-9);
    assert!((o.metallic - 0.9).abs() < 1e-9);
    // USDC ditolak jelas, bukan ditulis pura-pura.
    let err = run_script("box a 1 1 1\nexportusd /tmp/x.usdc\n")
        .err().unwrap();
    assert!(err.contains("USDC"), "{err}");
}

#[test]
fn boolean_fitur_tipis_dan_jauh_dari_origin() {
    // Dinding sisa 1e-5 (di atas eps ~3,5e-8): volume persis.
    let r = run_script(
        "box a 2 2 2\nbox b 2 2 2 at 0.00001 0 0\n\
         difference hasil a b\ncheck hasil\n").unwrap();
    let aud = audit(&r.scene.get("hasil").unwrap().mesh);
    assert!(aud.is_closed_manifold(), "{}", aud.summary());
    assert!((aud.volume - 4e-5).abs() < 4e-6,
            "volume dinding tipis {}", aud.volume);
    // Model jauh dari origin: dinding 1e-7 di x=1e6. Tanpa
    // pemusatan, eps magnitudo koordinat (~1e-6) menelan dinding;
    // boolean_thin memusatkan operan sehingga dinding bertahan.
    let r2 = run_script(
        "box a 2 2 2 at 1000000 0 0\n\
         box b 2 2 2 at 1000000.0000001 0 0\n\
         difference hasil a b\ncheck hasil\n").unwrap();
    let aud2 = audit(&r2.scene.get("hasil").unwrap().mesh);
    assert!(aud2.is_closed_manifold(), "{}", aud2.summary());
    assert!(aud2.volume > 1e-7 && aud2.volume < 1e-6,
            "dinding 1e-7 jauh dari origin bertahan, vol {}",
            aud2.volume);
    assert!((aud2.bbox_min[0] - 999_999.0).abs() < 1e-3,
            "posisi dunia dipertahankan {:?}", aud2.bbox_min);
    // Di bawah eps diagonal (1e-9): ter-snap, tetapi hasil tetap
    // manifold tertutup (batas jujur, bukan mesh rusak).
    let a = sculpta_core::prim::box_mesh("a", 2.0, 2.0, 2.0);
    let mut b = sculpta_core::prim::box_mesh("b", 2.0, 2.0, 2.0);
    b.translate([1e-9, 0.0, 0.0]);
    let out = boolean_thin(&a, &b, sculpta_core::csg::BoolOp::Difference,
                           "hasil");
    let aud3 = audit(&out);
    assert!(aud3.is_closed_manifold() || out.faces.is_empty(),
            "hasil sub-eps manifold/kosong: {}", aud3.summary());
    // Intersect irisan tipis 1e-6.
    let r3 = run_script(
        "box a 2 2 2\nbox b 2 2 2 at 1.999999 0 0\n\
         intersect hasil a b\n").unwrap();
    let aud4 = audit(&r3.scene.get("hasil").unwrap().mesh);
    assert!(aud4.is_closed_manifold(), "{}", aud4.summary());
    assert!((aud4.volume - 4e-6).abs() < 1e-6,
            "volume irisan tipis {}", aud4.volume);
}
