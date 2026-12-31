//! Karakter 2D di adegan 3D: subtitle berwaktu (.srt) dengan
//! font TTF ber-outline, dan signature scene untuk cache frame
//! renderanim (frame tidak berubah dipakai ulang).
//! Fitur pendampingnya (alpha cutout, unlit, billboard, fog,
//! DOF, SSS) ada di `render`/`dof_sss`/`mesh`.
use crate::mesh::*;
use crate::render::{unlit_linear, Image};

/// Parse daftar subtitle .srt: blok nomor, baris waktu
/// `HH:MM:SS,mmm --> HH:MM:SS,mmm`, lalu teks (boleh multi-baris,
/// digabung spasi). Hasil (mulai detik, selesai detik, teks).
pub fn parse_srt(src: &str) -> Result<Vec<(f64, f64, String)>, String> {
    fn waktu(s: &str) -> Option<f64> {
        let s = s.trim().replace(',', ".");
        let mut it = s.split(':');
        let h: f64 = it.next()?.parse().ok()?;
        let m: f64 = it.next()?.parse().ok()?;
        let sec: f64 = it.next()?.parse().ok()?;
        Some(h * 3600.0 + m * 60.0 + sec)
    }
    let mut out = Vec::new();
    for blok in src.replace("\r\n", "\n").split("\n\n") {
        let lines: Vec<&str> = blok.lines()
            .filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() { continue; }
        let ti = lines.iter().position(|l| l.contains("-->"))
            .ok_or_else(|| format!(
                "blok srt tanpa baris waktu: {:?}", lines[0]))?;
        let (a, b) = lines[ti].split_once("-->").unwrap();
        let mulai = waktu(a).ok_or_else(||
            format!("waktu srt tidak valid: {}", a.trim()))?;
        let selesai = waktu(b).ok_or_else(||
            format!("waktu srt tidak valid: {}", b.trim()))?;
        if selesai < mulai {
            return Err(format!(
                "srt selesai {} sebelum mulai {}", selesai, mulai));
        }
        let teks = lines[ti + 1..].join(" ");
        // Buang tag HTML sederhana (<i>, <b>, font).
        let mut bersih = String::new();
        let mut dalam_tag = false;
        for c in teks.chars() {
            match c {
                '<' => dalam_tag = true,
                '>' => dalam_tag = false,
                _ if !dalam_tag => bersih.push(c),
                _ => {}
            }
        }
        let bersih = bersih.trim().to_string();
        if !bersih.is_empty() {
            out.push((mulai, selesai, bersih));
        }
    }
    out.sort_by(|a, b| a.0.partial_cmp(&b.0)
        .unwrap_or(std::cmp::Ordering::Equal));
    Ok(out)
}

/// Teks subtitle aktif pada waktu `t` detik.
pub fn subtitle_at(scene: &Scene, t: f64) -> Option<&str> {
    scene.subtitles.iter()
        .find(|(a, b, _)| t >= *a && t < *b)
        .map(|(_, _, s)| s.as_str())
}

/// Gambar subtitle aktif di bagian bawah gambar: teks putih
/// dengan garis tepi (outline) hitam hasil dilasi mask font
/// TTF, di atas kotak gelap semi-transparan. Tanpa font TTF di
/// scene, tidak menggambar apa-apa (perintah DSL `subtitle`
/// mewajibkan/mencari font). Mengembalikan true bila digambar.
pub fn draw_subtitle(img: &mut Image, scene: &Scene, t: f64) -> bool {
    let Some(teks) = subtitle_at(scene, t) else { return false };
    let Some(font) = &scene.subtitle_font else { return false };
    let size = if scene.subtitle_size > 0.0 {
        scene.subtitle_size
    } else {
        (img.height as f64 / 14.0).max(14.0)
    };
    let Ok((tw, th, mask)) = crate::perbaikan2_media::
        rasterize_text_ttf(font, teks, size) else { return false };
    if tw == 0 || th == 0 { return false; }
    // Skala turun bila teks lebih lebar dari gambar (margin 4%).
    let max_w = (img.width as f64 * 0.92) as usize;
    let (tw, th, mask) = if tw > max_w && max_w > 0 {
        let s = max_w as f64 / tw as f64;
        let (nw, nh) = (max_w, ((th as f64 * s) as usize).max(1));
        let mut m = vec![0.0; nw * nh];
        for y in 0..nh { for x in 0..nw {
            m[y * nw + x] = mask[(y * th / nh) * tw + (x * tw / nw)];
        } }
        (nw, nh, m)
    } else { (tw, th, mask) };
    let outline = ((size / 14.0).round() as i64).clamp(1, 4);
    let x0 = (img.width as i64 - tw as i64) / 2;
    let margin = (img.height as f64 * 0.04) as i64;
    let y0 = img.height as i64 - margin - th as i64;
    // Kotak latar semi-transparan.
    let pad = outline + 6;
    for y in (y0 - pad)..(y0 + th as i64 + pad) {
        for x in (x0 - pad)..(x0 + tw as i64 + pad) {
            if x < 0 || y < 0 || x >= img.width as i64
                || y >= img.height as i64 { continue; }
            let p = &mut img.pixels[y as usize * img.width
                                    + x as usize];
            for k in 0..3 { p[k] *= 0.45; }
        }
    }
    let putih = unlit_linear([1.0, 1.0, 1.0]);
    // Outline: dilasi mask, gambar hitam dulu.
    for y in 0..th as i64 {
        for x in 0..tw as i64 {
            if mask[y as usize * tw + x as usize] <= 0.05 { continue; }
            for dy in -outline..=outline {
                for dx in -outline..=outline {
                    let (px, py) = (x0 + x + dx, y0 + y + dy);
                    if px < 0 || py < 0 || px >= img.width as i64
                        || py >= img.height as i64 { continue; }
                    img.pixels[py as usize * img.width
                               + px as usize] = [0.0; 3];
                }
            }
        }
    }
    // Isi putih sesuai coverage.
    for y in 0..th as i64 {
        for x in 0..tw as i64 {
            let c = mask[y as usize * tw + x as usize];
            if c <= 0.0 { continue; }
            let (px, py) = (x0 + x, y0 + y);
            if px < 0 || py < 0 || px >= img.width as i64
                || py >= img.height as i64 { continue; }
            let p = &mut img.pixels[py as usize * img.width
                                    + px as usize];
            for k in 0..3 {
                p[k] = p[k] * (1.0 - c) + putih[k] * c;
            }
        }
    }
    true
}

/// Signature isi scene terevaluasi untuk cache frame renderanim:
/// hash FNV-1a atas kamera, lampu, fog, dan tiap objek (nama,
/// terlihat, warna/material/unlit/billboard, tekstur, vertex
/// tersample). Frame berurutan dengan signature sama persis
/// menghasilkan gambar sama, jadi hasil render sebelumnya aman
/// dipakai ulang. Subtitle tidak ikut (digambar setelah cache).
pub fn scene_signature(scene: &Scene) -> u64 {
    fn mix(h: &mut u64, v: u64) {
        *h ^= v;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    fn mixf(h: &mut u64, v: f64) { mix(h, v.to_bits()); }
    fn mixs(h: &mut u64, s: &str) {
        for b in s.bytes() { mix(h, b as u64); }
    }
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for v in scene.camera.position { mixf(&mut h, v); }
    for v in scene.camera.target { mixf(&mut h, v); }
    mixf(&mut h, scene.camera.fov_deg);
    mixf(&mut h, scene.camera.focus_distance);
    mixf(&mut h, scene.camera.aperture);
    for v in scene.background { mixf(&mut h, v); }
    mixf(&mut h, scene.fog_start);
    mixf(&mut h, scene.fog_end);
    for v in scene.fog_color { mixf(&mut h, v); }
    mixf(&mut h, scene.volume_density);
    for l in &scene.lights {
        mix(&mut h, l.kind as u64);
        for v in l.position { mixf(&mut h, v); }
        for v in l.direction { mixf(&mut h, v); }
        for v in l.color { mixf(&mut h, v); }
        mixf(&mut h, l.energy);
        mixf(&mut h, l.angle_deg);
    }
    for o in &scene.objects {
        mixs(&mut h, &o.name);
        mix(&mut h, o.visible as u64);
        mix(&mut h, o.unlit as u64);
        mix(&mut h, o.billboard as u64);
        for v in o.color { mixf(&mut h, v); }
        mixf(&mut h, o.roughness);
        mixf(&mut h, o.metallic);
        for v in o.emission { mixf(&mut h, v); }
        mixf(&mut h, o.sss_strength);
        match &o.texture {
            Texture::None => mix(&mut h, 0),
            Texture::Checker { scale, color2 } => {
                mix(&mut h, 1); mixf(&mut h, *scale);
                for v in color2 { mixf(&mut h, *v); }
            }
            Texture::Noise { scale, color2 } => {
                mix(&mut h, 2); mixf(&mut h, *scale);
                for v in color2 { mixf(&mut h, *v); }
            }
            Texture::Image { width, height, pixels, scale } => {
                mix(&mut h, 3);
                mix(&mut h, *width as u64);
                mix(&mut h, *height as u64);
                mixf(&mut h, *scale);
                // Hash SEMUA piksel terkuantisasi: beda kecil
                // (kedip/mulut) tidak boleh lolos cache.
                for p in pixels {
                    for v in p {
                        mix(&mut h, (v.clamp(0.0, 1.0) * 255.0)
                            as u64);
                    }
                }
            }
            Texture::ImageAlpha { width, height, pixels, scale } => {
                mix(&mut h, 4);
                mix(&mut h, *width as u64);
                mix(&mut h, *height as u64);
                mixf(&mut h, *scale);
                for p in pixels {
                    for v in p {
                        mix(&mut h, (v.clamp(0.0, 1.0) * 255.0)
                            as u64);
                    }
                }
            }
        }
        mix(&mut h, o.mesh.vertices.len() as u64);
        mix(&mut h, o.mesh.faces.len() as u64);
        for v in &o.mesh.vertices {
            for c in v { mixf(&mut h, *c); }
        }
        // Centroid persis menangkap geseran kecil antar frame.
        for c in o.mesh.centroid() { mixf(&mut h, c); }
    }
    h
}
