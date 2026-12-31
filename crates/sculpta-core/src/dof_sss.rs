//! Blur kedalaman (depth of field / DOF) + subsurface scattering
//! (SSS). Clean-room, std saja.
//!
//! DOF dua jalur, parameter kamera sama (`Camera::focus_distance`
//! + `Camera::aperture`, lihat mesh.rs):
//! - Path tracer: sampel lensa tipis (thin-lens) di
//!   `render::render_pathtrace` — blur/bokeh alami dari geometri.
//! - Raster: pasca-proses gather berbasis depth pass
//!   ([`apply_dof`]) memakai radius circle-of-confusion per piksel.
//!
//! SSS dua komponen, parameter material di `Object`
//! (`sss_strength`, `sss_color`, `sss_radius`, `sss_scale`):
//! - Translucency langsung ([`sss_direct`]): cahaya dari belakang
//!   menembus ketebalan objek (diukur sinar masuk permukaan) dan
//!   keluar berwarna hamburan, plus wrap diffuse lembut di
//!   terminator. Dipakai raster + NEE path tracer. Ini pendekatan
//!   dipole/translucency sederhana, bukan BSSRDF penuh.
//! - Random walk di path tracer (`render::trace_path`): sinar
//!   masuk material, berjalan acak dengan langkah eksponensial
//!   (mean free path per kanal), keluar di titik lain lalu
//!   menyebar diffuse — cahaya benar-benar berpindah tempat di
//!   dalam material seperti kulit/lilin/marmer.
use crate::mesh::*;
use crate::render::Image;

/// Radius circle-of-confusion (piksel) untuk titik sedalam `depth`
/// (jarak view sepanjang sumbu kamera). 0 di bidang fokus, tumbuh
/// sebanding bukaan dan selisih kedalaman relatif. `tan_v` =
/// tan(fov vertikal/2), `height` = tinggi gambar piksel.
pub fn coc_radius_px(depth: f64, focus: f64, aperture: f64,
                     tan_v: f64, height: usize) -> f64 {
    if aperture <= 0.0 || focus <= 0.0 || tan_v <= 0.0
        || !depth.is_finite() || depth <= 0.0 {
        return 0.0;
    }
    // Cakram blur di bidang fokus (satuan dunia) diproyeksikan ke
    // piksel: setengah tinggi bidang fokus = focus * tan_v.
    let blur_world = aperture * (focus - depth).abs() / depth;
    blur_world / (focus * tan_v) * (height as f64 / 2.0)
}

/// DOF pasca-proses untuk raster: gather tetangga yang cakram
/// blur-nya menutupi piksel ini, dibobot cakupan + perbandingan
/// radius (piksel tajam menolak tetangga blur supaya tepi fokus
/// tidak berhalo; piksel blur menerima tetangga tajam supaya
/// latar tertutup bokeh latar depan). `depth` = kedalaman view
/// per piksel keluaran (INFINITY = latar, diperlakukan jauh).
/// Radius dibatasi 18 piksel; kernel besar disample langkah 2.
pub fn apply_dof(img: &Image, depth: &[f64], focus: f64,
                 aperture: f64, tan_v: f64) -> Image {
    let (w, h) = (img.width, img.height);
    if aperture <= 0.0 || depth.len() < w * h || w == 0 || h == 0 {
        return img.clone();
    }
    let far = focus.max(0.1) * 8.0;
    let radii: Vec<f64> = depth[..w * h].iter().map(|&z| {
        let z = if z.is_finite() && z > 0.0 { z.min(far) } else { far };
        coc_radius_px(z, focus, aperture, tan_v, h).min(18.0)
    }).collect();
    let mut out = img.clone();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let r_i = radii[i];
            let reach = (r_i.ceil() as i64 + 1).min(18);
            if reach <= 1 && r_i < 0.5 { continue; }
            let step: i64 = if reach > 9 { 2 } else { 1 };
            let mut acc = [0.0; 3];
            let mut wsum = 0.0;
            let mut dy = -reach;
            while dy <= reach {
                let ny = y as i64 + dy;
                if ny >= 0 && ny < h as i64 {
                    let mut dx = -reach;
                    while dx <= reach {
                        let nx = x as i64 + dx;
                        if nx >= 0 && nx < w as i64 {
                            let j = ny as usize * w + nx as usize;
                            let dist = ((dx * dx + dy * dy) as f64).sqrt();
                            // Gather radius sendiri (Gaussian):
                            // piksel fokus radius ~0 tetap tajam,
                            // piksel luar fokus merata-rata area
                            // sebesar cakram blur-nya. Memakai
                            // radius tetangga menimbulkan ghost
                            // duplikat objek fokus di latar blur.
                            if dist <= r_i + 0.5 {
                                let s = (r_i + 0.5).max(0.5);
                                // Tolak sumber jauh lebih tajam
                                // dari piksel ini: objek fokus tidak
                                // boleh bocor ke latar blur di
                                // belakangnya (oklusi). Sumber blur
                                // (latar depan) tetap menyebar.
                                let gate = ((radii[j] + 1.5)
                                    / (r_i + 1.5)).min(1.0).powi(2);
                                let wgt = (-(dist / s).powi(2)).exp()
                                    * gate;
                                for k in 0..3 {
                                    acc[k] += img.pixels[j][k] * wgt;
                                }
                                wsum += wgt;
                            }
                        }
                        dx += step;
                    }
                }
                dy += step;
            }
            if wsum > 0.0 {
                // Di dekat fokus hasil gather dibaur balik ke
                // piksel asli supaya bidang fokus tetap tajam
                // (permukaan depan objek fokus sedikit di depan
                // bidang fokus tidak ikut blur).
                let blend = ((r_i - 1.0) / 2.5).clamp(0.0, 1.0);
                for k in 0..3 {
                    out.pixels[i][k] = img.pixels[i][k] * (1.0 - blend)
                        + (acc[k] / wsum) * blend;
                }
            }
        }
    }
    out
}

/// Mean free path per kanal: jarak rata-rata cahaya berjalan di
/// dalam material sebelum terserap. Dibatasi bawah supaya tidak
/// nol/negatif.
pub fn sss_mfp(obj: &Object) -> [f64; 3] {
    let scale = if obj.sss_scale.is_finite() {
        obj.sss_scale.max(0.0)
    } else { 0.0 };
    [0, 1, 2].map(|k| (obj.sss_radius[k].max(0.0) * scale).max(1e-4))
}

/// Transmitansi Beer-Lambert per kanal menembus `thickness`
/// satuan dunia material SSS: exp(-thickness / mfp).
pub fn sss_transmittance(obj: &Object, thickness: f64) -> [f64; 3] {
    let mfp = sss_mfp(obj);
    let t = thickness.max(0.0);
    [0, 1, 2].map(|k| (-t / mfp[k]).exp())
}

/// Faktor SSS langsung (kalikan radiansi lampu): cahaya dari
/// belakang (`dot(-n, l)` besar) menembus ketebalan penuh dan
/// keluar berwarna `base * sss_color`; cahaya samping memberi
/// wrap diffuse lembut melewati terminator dengan jalur efektif
/// lebih pendek. Hasil sudah termasuk `sss_strength`.
/// `thickness` = jarak masuk permukaan sampai keluar sisi lain
/// (diukur pemanggil dengan sinar); tak hingga = sangat tebal.
pub fn sss_direct(obj: &Object, base: [f64; 3], n: V3, l: V3,
                  thickness: f64) -> [f64; 3] {
    let strength = obj.sss_strength.clamp(0.0, 1.0);
    if strength <= 0.0 { return [0.0; 3]; }
    let ndl = dot(n, l);
    let through = (-ndl).clamp(0.0, 1.0).powf(1.5);
    // Wrap: diffuse diperluas 0.6 melewati terminator, dikurangi
    // bagian diffuse biasa (yang sudah dihitung BRDF) supaya
    // hanya tambahan lembutnya yang muncul.
    let wrap = (((ndl + 0.6) / 1.6).clamp(0.0, 1.0).powi(2)
        - ndl.clamp(0.0, 1.0)).max(0.0);
    if through <= 0.0 && wrap <= 0.0 { return [0.0; 3]; }
    let t_full = sss_transmittance(obj, thickness);
    let t_wrap = sss_transmittance(obj, thickness * 0.25);
    [0, 1, 2].map(|k| {
        strength * base[k] * obj.sss_color[k]
            * (through * t_full[k] + wrap * 0.6 * t_wrap[k])
    })
}
