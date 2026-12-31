//! Render tahap 3: rasterizer CPU (z-buffer, shadow map PCF, SSAO,
//! supersampling, pantulan env map prosedural), path tracer Monte
//! Carlo (fondasi Cycles-like) + denoiser à-trous, material PBR
//! GGX, tekstur gambar PPM, kamera/lampu, PNG encoder sendiri.
//! Full Rust, std saja, clean-room.
//!
//! Keterbatasan jujur: viewport GUI interaktif belum ada (VM tanpa
//! display) — fondasinya berupa [`OrbitCamera`] + trait [`Renderer`]
//! + render headless/turntable. Render GPU wgpu belum ada (tidak ada
//! GPU di VM, wgpu = dependensi eksternal) — [`GpuRenderer`] menolak
//! dengan pesan jelas, bukan pura-pura jalan.
use crate::mesh::*;
use std::f64::consts::PI;

// ---------------------------------------------------------------- gambar

/// Gambar HDR linear (RGB f64 per piksel, baris dari atas).
#[derive(Clone, Debug)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[f64; 3]>,
    /// Alpha cakupan sejati per piksel (1 = tertutup objek,
    /// 0 = latar). Render raster/path tracer mengisinya dari
    /// hit/coverage, bukan tebakan beda-latar.
    pub alpha: Vec<f64>,
}

impl Image {
    pub fn new(width: usize, height: usize, fill: [f64; 3]) -> Self {
        Image { width, height, pixels: vec![fill; width * height],
                alpha: vec![1.0; width * height] }
    }
    pub fn pixel(&self, x: usize, y: usize) -> [f64; 3] {
        self.pixels[y * self.width + x]
    }
    pub fn mean(&self) -> [f64; 3] {
        let mut m = [0.0; 3];
        for p in &self.pixels { for k in 0..3 { m[k] += p[k]; } }
        let n = self.pixels.len().max(1) as f64;
        [m[0] / n, m[1] / n, m[2] / n]
    }
    /// Tonemap ACES aproksimasi + gamma, jadi byte sRGB 8-bit.
    pub fn to_srgb_bytes(&self, exposure: f64) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.pixels.len() * 3);
        for p in &self.pixels {
            for k in 0..3 {
                let x = (p[k] * exposure).max(0.0);
                let t = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
                let g = t.clamp(0.0, 1.0).powf(1.0 / 2.2);
                out.push((g * 255.0).round() as u8);
            }
        }
        out
    }
    pub fn to_png_bytes(&self, exposure: f64) -> Vec<u8> {
        encode_png(self.width, self.height, &self.to_srgb_bytes(exposure))
    }
    /// PNG RGBA dengan alpha cakupan sejati.
    pub fn to_png_rgba_bytes(&self, exposure: f64) -> Vec<u8> {
        let rgb = self.to_srgb_bytes(exposure);
        let mut rgba = Vec::with_capacity(self.pixels.len() * 4);
        for (i, px) in rgb.chunks_exact(3).enumerate() {
            rgba.extend_from_slice(px);
            let a = self.alpha.get(i).copied().unwrap_or(1.0);
            rgba.push((a.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        encode_png_rgba(self.width, self.height, &rgba)
    }
    pub fn save_png_rgba(&self, path: &str, exposure: f64)
        -> Result<(), String> {
        std::fs::write(path, self.to_png_rgba_bytes(exposure))
            .map_err(|e| format!("gagal tulis PNG {}: {}", path, e))
    }
    pub fn save_png(&self, path: &str, exposure: f64) -> Result<(), String> {
        std::fs::write(path, self.to_png_bytes(exposure))
            .map_err(|e| format!("gagal tulis PNG {}: {}", path, e))
    }
}

// ---------------------------------------------------------- PNG + deflate

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

struct BitWriter { out: Vec<u8>, acc: u32, nbits: u32 }
impl BitWriter {
    fn new() -> Self { BitWriter { out: Vec::new(), acc: 0, nbits: 0 } }
    fn bits(&mut self, value: u32, n: u32) {
        self.acc |= value << self.nbits;
        self.nbits += n;
        while self.nbits >= 8 {
            self.out.push((self.acc & 0xFF) as u8);
            self.acc >>= 8;
            self.nbits -= 8;
        }
    }
    /// Kode Huffman ditulis MSB-first: balik bit-nya dulu.
    fn huff(&mut self, code: u32, n: u32) {
        let mut rev = 0u32;
        for i in 0..n { if code >> i & 1 != 0 { rev |= 1 << (n - 1 - i); } }
        self.bits(rev, n);
    }
    fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 { self.out.push((self.acc & 0xFF) as u8); }
        self.out
    }
}

fn fixed_lit_code(sym: u32) -> (u32, u32) {
    match sym {
        0..=143 => (0x30 + sym, 8),
        144..=255 => (0x190 + (sym - 144), 9),
        256..=279 => (sym - 256, 7),
        _ => (0xC0 + (sym - 280), 8),
    }
}

const LEN_BASE: [usize; 29] = [3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,
    51,59,67,83,99,115,131,163,195,227,258];
const LEN_EXTRA: [u32; 29] = [0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0];
const DIST_BASE: [usize; 30] = [1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,
    385,513,769,1025,1537,2049,3073,4097,6145,8193,12289,16385,24577];
const DIST_EXTRA: [u32; 30] = [0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13];

/// Deflate (RFC 1951) fixed-Huffman + LZ77 greedy hash-chain,
/// dibungkus zlib (RFC 1950). Ditulis dari nol.
fn zlib_deflate(data: &[u8]) -> Vec<u8> {
    let mut w = BitWriter::new();
    w.bits(1, 1); // BFINAL
    w.bits(1, 2); // BTYPE=01 fixed Huffman
    let n = data.len();
    let hash = |i: usize| -> usize {
        let v = (data[i] as usize) << 16 | (data[i + 1] as usize) << 8
            | data[i + 2] as usize;
        (v.wrapping_mul(0x9E37_79B1) >> 17) & 0x7FFF
    };
    let mut head = vec![-1i64; 0x8000];
    let mut prev = vec![-1i64; n];
    let mut i = 0usize;
    while i < n {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if i + 3 <= n {
            let mut cand = head[hash(i)];
            let mut tries = 0;
            while cand >= 0 && tries < 8 {
                let c = cand as usize;
                let dist = i - c;
                if dist > 32768 { break; }
                let max_len = (n - i).min(258);
                let mut l = 0;
                while l < max_len && data[c + l] == data[i + l] { l += 1; }
                if l >= 3 && l > best_len { best_len = l; best_dist = dist; }
                cand = prev[c];
                tries += 1;
            }
        }
        if best_len >= 3 {
            let li = (0..29).rev().find(|&k| LEN_BASE[k] <= best_len).unwrap();
            let (code, bits) = fixed_lit_code(257 + li as u32);
            w.huff(code, bits);
            if LEN_EXTRA[li] > 0 {
                w.bits((best_len - LEN_BASE[li]) as u32, LEN_EXTRA[li]);
            }
            let di = (0..30).rev().find(|&k| DIST_BASE[k] <= best_dist).unwrap();
            w.huff(di as u32, 5);
            if DIST_EXTRA[di] > 0 {
                w.bits((best_dist - DIST_BASE[di]) as u32, DIST_EXTRA[di]);
            }
            for j in i..(i + best_len).min(n.saturating_sub(2)) {
                let h = hash(j);
                prev[j] = head[h];
                head[h] = j as i64;
            }
            i += best_len;
        } else {
            let (code, bits) = fixed_lit_code(data[i] as u32);
            w.huff(code, bits);
            if i + 3 <= n {
                let h = hash(i);
                prev[i] = head[h];
                head[h] = i as i64;
            }
            i += 1;
        }
    }
    let (code, bits) = fixed_lit_code(256);
    w.huff(code, bits);
    let mut out = vec![0x78, 0x9C];
    out.extend_from_slice(&w.finish());
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

/// Encode PNG RGB 8-bit (filter Sub per baris).
pub fn encode_png(width: usize, height: usize, rgb: &[u8]) -> Vec<u8> {
    encode_png_channels(width, height, rgb, 3)
}
/// PNG RGBA 8-bit (color type 6).
pub fn encode_png_rgba(width: usize, height: usize, rgba: &[u8]) -> Vec<u8> {
    encode_png_channels(width, height, rgba, 4)
}
fn encode_png_channels(width: usize, height: usize, rgb: &[u8],
                       ch: usize) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width * ch + 1) * height);
    for y in 0..height {
        raw.push(1); // filter Sub
        let row = &rgb[y * width * ch..(y + 1) * width * ch];
        for x in 0..width * ch {
            let left = if x >= ch { row[x - ch] } else { 0 };
            raw.push(row[x].wrapping_sub(left));
        }
    }
    let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let chunk = |out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let mut crc_data = kind.to_vec();
        crc_data.extend_from_slice(data);
        out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, if ch == 4 { 6 } else { 2 }, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &zlib_deflate(&raw));
    chunk(&mut out, b"IEND", &[]);
    out
}

// ------------------------------------------------------------------- RNG

/// RNG deterministik xoshiro256** sederhana (seed per piksel/sampel).
pub struct Rng(pub [u64; 4]);
impl Rng {
    pub fn seeded(seed: u64) -> Self {
        let mut s = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut next = || {
            s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = s;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        Rng([next(), next(), next(), next()])
    }
    pub fn next_u64(&mut self) -> u64 {
        let r = (self.0[1].wrapping_mul(5)).rotate_left(7).wrapping_mul(9);
        let t = self.0[1] << 17;
        self.0[2] ^= self.0[0];
        self.0[3] ^= self.0[1];
        self.0[1] ^= self.0[2];
        self.0[0] ^= self.0[3];
        self.0[2] ^= t;
        self.0[3] = self.0[3].rotate_left(45);
        r
    }
    /// f64 di [0,1).
    pub fn f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

// ------------------------------------------------------- material & BRDF

#[derive(Clone, Debug)]
pub struct RenderSettings {
    pub width: usize,
    pub height: usize,
    /// Supersampling anti-aliasing raster (1, 2, 4).
    pub supersample: usize,
    pub smooth: bool,
    pub shadows: bool,
    /// Resolusi shadow map (sisi, piksel) untuk semua jenis lampu:
    /// sun & spot memakai nilai ini penuh, point memakai setengahnya
    /// per muka kubus (6 muka). Di-clamp ke 256..=4096 saat render.
    pub shadow_size: usize,
    pub ao: bool,
    pub ao_strength: f64,
    /// Radius SSAO dalam satuan dunia (jarak sampel oklusi dari
    /// titik permukaan). Kecil = oklusi kontak sempit, besar =
    /// oklusi menyebar lebih jauh. Di-clamp ke 0.01..=10 saat
    /// render; nilai tak hingga/NaN diganti default 0.55.
    pub ao_radius: f64,
    pub exposure: f64,
    /// Sampel per piksel path tracer.
    pub samples: usize,
    pub bounces: usize,
    pub seed: u64,
    /// Denoise hasil path tracer. Perilaku default: berbasis AOV
    /// albedo+normal hit pertama (tepi checker/tekstur terjaga),
    /// jatuh kembali ke denoiser image-space [`denoise`] hanya
    /// bila buffer AOV tidak tersedia. Hanya `render_pathtrace`;
    /// raster tidak terpengaruh.
    pub denoise: bool,
    /// Kekuatan denoise: 1.0 = normal, <1 lebih lembut (tepi lebih
    /// aman, noise lebih tersisa), >1 lebih agresif.
    pub denoise_strength: f64,
    /// Volumetrik heterogen perbaikan3: skala noise 3D (frekuensi
    /// per satuan dunia) untuk modulasi densitas volume scene.
    pub volume_noise_scale: f64,
    /// Amplitudo modulasi noise densitas: 0 = homogen (lama),
    /// 1 = densitas bervariasi 0..2x dasar (gumpalan).
    pub volume_noise_amp: f64,
    /// Alias eksplisit denoise berbasis AOV albedo+normal
    /// (perbaikan3); `denoise` biasa kini juga memakai jalur ini
    /// di path tracer.
    pub denoise_aov: bool,
    /// Jumlah sinar photon caustics per lampu (gather radius
    /// adaptif via grid spasial perbaikan3).
    pub caustic_photons: usize,
    /// Multiple importance sampling (perbaikan4) antara NEE dan
    /// sampling BRDF, power heuristic beta=2. Lampu point/sun/
    /// spot adalah lampu delta (pdf NEE tak hingga, bobot MIS
    /// NEE = 1, kontribusi BRDF ke lampu itu = 0); permukaan
    /// beremisi disampling sebagai area light di NEE dan
    /// dibobot MIS dua arah supaya tidak double-count. Mati =
    /// perilaku lama (emisi hanya dari sampling BRDF).
    pub mis: bool,
    /// Maksimum pantulan specular photon caustics sebelum
    /// deposit di permukaan diffuse (perbaikan4): 1 = perilaku
    /// lama (specular->diffuse), 2 = juga specular->specular->
    /// diffuse dan specular->diffuse->specular->diffuse.
    /// 0 = caustics mati. Di-clamp ke 0..=4 saat render.
    pub caustic_bounces: usize,
}

impl Default for RenderSettings {
    fn default() -> Self {
        RenderSettings { width: 800, height: 600, supersample: 2,
            smooth: true, shadows: true, shadow_size: 512,
            ao: true, ao_strength: 0.85, ao_radius: 0.55,
            exposure: 1.0,
            samples: 32, bounces: 6, seed: 12345,
            denoise: false, denoise_strength: 1.0,
            volume_noise_scale: 1.5, volume_noise_amp: 0.0,
            denoise_aov: false, caustic_photons: 24000,
            mis: true, caustic_bounces: 2 }
    }
}

/// Noise permukaan 3D untuk shader/tekstur noise: fBm posisi
/// permukaan dengan kontras diregangkan (nilai fBm mentah
/// terkonsentrasi di sekitar 0,5 sehingga pola terlihat pudar
/// tanpa peregangan). Hasil 0..1, tanpa seam UV.
pub fn surface_noise(world: V3, scale: f64) -> f64 {
    ((crate::perbaikan3::fbm3(world, scale) - 0.5) * 1.7 + 0.5)
        .clamp(0.0, 1.0)
}

/// Warna dasar efektif: cat face/vertex menggantikan base color,
/// tekstur prosedural bekerja di atasnya, tekstur gambar
/// ([`Texture::Image`], mis. dari [`load_ppm`]) menggantikannya.
/// Tanpa UV, koordinat dunia XY dipakai sebagai (u, v). Dipakai
/// raster maupun path tracer, jadi tekstur berlaku di keduanya.
pub fn base_color(obj: &Object, uv: Option<[f64; 2]>, world: V3,
                  vcol: Option<[f64; 3]>, fcol: Option<[f64; 3]>) -> [f64; 3] {
    let mut c = fcol.or(vcol).unwrap_or(obj.color);
    let (u, v) = match uv {
        Some(uv) => (uv[0], uv[1]),
        None => (world[0], world[1]),
    };
    match &obj.texture {
        Texture::None => {}
        Texture::Checker { scale, color2 } => {
            let s = scale.max(0.01);
            let cell = (u * s).floor() as i64 + (v * s).floor() as i64;
            if cell.rem_euclid(2) == 1 { c = *color2; }
        }
        Texture::Noise { scale, color2 } => {
            // Noise 3D posisi permukaan, bukan UV 2D (seam +
            // pemadatan kutub UV bola membuat pola bergaris).
            // `scale` = frekuensi per satuan dunia, sama seperti
            // node noise shader graph.
            let t = surface_noise(world, *scale);
            for k in 0..3 { c[k] = c[k] * (1.0 - t) + color2[k] * t; }
        }
        Texture::Image { width, height, pixels, scale } => {
            // Gambar menggantikan warna dasar/cat sepenuhnya.
            if let Some(s) = sample_image_texture(
                *width, *height, pixels, u * scale, v * scale) {
                c = s;
            }
        }
        Texture::ImageAlpha { width, height, pixels, scale } => {
            if let Some(s) = sample_image_alpha(
                *width, *height, pixels, u * scale, v * scale) {
                c = [s[0], s[1], s[2]];
            }
        }
    }
    c
}

/// Faktor kabut jarak: 0 di `fog_start`, 1 di `fog_end`
/// (linear, smoothstep di antaranya). `fog_end <= 0` = mati.
pub fn fog_factor(scene: &Scene, dist: f64) -> f64 {
    if scene.fog_end <= 0.0 { return 0.0; }
    let t = ((dist - scene.fog_start)
        / (scene.fog_end - scene.fog_start).max(1e-6))
        .clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Campur warna ke warna kabut menurut jarak.
pub fn apply_fog(scene: &Scene, color: [f64; 3], dist: f64)
    -> [f64; 3] {
    let f = fog_factor(scene, dist);
    if f <= 0.0 { return color; }
    [0, 1, 2].map(|k| color[k] * (1.0 - f) + scene.fog_color[k] * f)
}

/// Alpha tekstur di titik permukaan (1 = pekat). Hanya
/// `Texture::ImageAlpha` yang bisa < 1; tekstur lain selalu 1.
pub fn texture_alpha(obj: &Object, uv: Option<[f64; 2]>,
                     world: V3) -> f64 {
    match &obj.texture {
        Texture::ImageAlpha { width, height, pixels, scale } => {
            let (u, v) = match uv {
                Some(uv) => (uv[0], uv[1]),
                None => (world[0], world[1]),
            };
            sample_image_alpha(*width, *height, pixels,
                               u * scale, v * scale)
                .map(|s| s[3]).unwrap_or(1.0)
        }
        _ => 1.0,
    }
}

/// Warna unlit: nilai sRGB yang diinginkan di PNG hasil,
/// dikonversi balik melewati tonemap ACES + gamma output
/// (`Image::to_srgb_bytes`) supaya byte PNG = warna asli
/// persis, tidak peduli lampu. Bisection monoton.
pub fn unlit_linear(srgb: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|k| {
        let target = srgb[k].clamp(0.0, 1.0);
        if target <= 0.0 { return 0.0; }
        let (mut lo, mut hi) = (0.0f64, 16.0f64);
        for _ in 0..48 {
            let mid = (lo + hi) / 2.0;
            let t = (mid * (2.51 * mid + 0.03))
                / (mid * (2.43 * mid + 0.59) + 0.14);
            if t.clamp(0.0, 1.0).powf(1.0 / 2.2) < target {
                lo = mid;
            } else { hi = mid; }
        }
        (lo + hi) / 2.0
    })
}


/// Permukaan efektif tahap 6: bila objek punya shader node graph,
/// hasilnya menggantikan base/roughness/metallic/emisi material
/// biasa dan normal diperturbasi node bump. Tanpa graph, sama
/// seperti material PBR tahap 3.
pub fn surface_of(obj: &Object, uv: Option<[f64; 2]>, world: V3,
                  n: V3, view: V3, vcol: Option<[f64; 3]>,
                  fcol: Option<[f64; 3]>)
    -> ([f64; 3], f64, f64, [f64; 3], V3) {
    if let Some(g) = &obj.shader {
        let ctx = crate::stage6::ShadeCtx {
            uv: uv.unwrap_or([world[0], world[1]]),
            world, normal: n, view,
        };
        if let Some(s) = g.evaluate(&ctx) {
            let nn = norm(add(n, s.bump));
            return (s.base, s.roughness.clamp(0.0, 1.0),
                    s.metallic.clamp(0.0, 1.0), s.emission,
                    if len(nn) > 0.0 { nn } else { n });
        }
    }
    (base_color(obj, uv, world, vcol, fcol), obj.roughness,
     obj.metallic, obj.emission, n)
}

/// Sample tekstur gambar bilinear dengan wrap repeat di kedua sumbu.
/// `u`/`v` sudah termasuk scale; v=0 = tepi bawah gambar (baris
/// terakhir `pixels`), v=1 = tepi atas (baris pertama). None bila
/// gambar kosong/tidak konsisten (pemanggil memakai warna dasar).
/// Sample tekstur RGBA bilinear, konvensi sama seperti
/// [`sample_image_texture`].
fn sample_image_alpha(width: usize, height: usize,
                      pixels: &[[f64; 4]], u: f64, v: f64)
                      -> Option<[f64; 4]> {
    if width == 0 || height == 0
        || pixels.len() < width.checked_mul(height)? {
        return None;
    }
    if !u.is_finite() || !v.is_finite() { return None; }
    let x = u.rem_euclid(1.0) * width as f64 - 0.5;
    let y = v.rem_euclid(1.0) * height as f64 - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let texel = |i: i64, j: i64| -> [f64; 4] {
        let ix = i.rem_euclid(width as i64) as usize;
        let jy = j.rem_euclid(height as i64) as usize;
        pixels[(height - 1 - jy) * width + ix]
    };
    let (i0, j0) = (x0 as i64, y0 as i64);
    let mut out = [0.0; 4];
    for (di, dj, w) in [(0, 0, (1.0 - fx) * (1.0 - fy)),
                        (1, 0, fx * (1.0 - fy)),
                        (0, 1, (1.0 - fx) * fy),
                        (1, 1, fx * fy)] {
        let t = texel(i0 + di, j0 + dj);
        for k in 0..4 { out[k] += t[k] * w; }
    }
    Some(out)
}

fn sample_image_texture(width: usize, height: usize,
                        pixels: &[[f64; 3]], u: f64, v: f64)
                        -> Option<[f64; 3]> {
    if width == 0 || height == 0
        || pixels.len() < width.checked_mul(height)? {
        return None;
    }
    if !u.is_finite() || !v.is_finite() { return None; }
    // Koordinat texel kontinu; pusat texel (i,j) di (i+0.5, j+0.5)
    // dengan j dihitung dari bawah, jadi baris pixels = height-1-j.
    let x = u.rem_euclid(1.0) * width as f64 - 0.5;
    let y = v.rem_euclid(1.0) * height as f64 - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let texel = |i: i64, j: i64| -> [f64; 3] {
        let ix = i.rem_euclid(width as i64) as usize;
        let jy = j.rem_euclid(height as i64) as usize;
        pixels[(height - 1 - jy) * width + ix]
    };
    let (i0, j0) = (x0 as i64, y0 as i64);
    let mut out = [0.0; 3];
    for (di, dj, w) in [(0, 0, (1.0 - fx) * (1.0 - fy)),
                        (1, 0, fx * (1.0 - fy)),
                        (0, 1, (1.0 - fx) * fy),
                        (1, 1, fx * fy)] {
        let t = texel(i0 + di, j0 + dj);
        for k in 0..3 { out[k] += t[k] * w; }
    }
    Some(out)
}

/// Muat tekstur gambar dari file PPM (P6 biner atau P3 ASCII,
/// maxval harus 255) menjadi [`Texture::Image`] dengan scale 1.0.
/// Komentar `#` di header didukung. Nilai piksel disimpan apa
/// adanya sebagai byte/255 (tanpa konversi sRGB→linear), baris
/// pertama file = tepi atas gambar. Format lain (termasuk PNG —
/// decoder PNG belum ada, proyek ini std saja dan inflate+unfilter
/// penuh di luar cakupan perbaikan ini) ditolak dengan pesan jelas.
pub fn load_ppm(path: &str) -> Result<Texture, String> {
    let data = std::fs::read(path)
        .map_err(|e| format!("gagal baca PPM {}: {}", path, e))?;
    parse_ppm(&data).map_err(|e| format!("PPM {} rusak: {}", path, e))
}

fn parse_ppm(data: &[u8]) -> Result<Texture, String> {
    // Pemindai token header: lewati whitespace & komentar `#...`.
    let mut pos = 0usize;
    let next_token = |pos: &mut usize| -> Option<String> {
        loop {
            while *pos < data.len() && data[*pos].is_ascii_whitespace() {
                *pos += 1;
            }
            if *pos < data.len() && data[*pos] == b'#' {
                while *pos < data.len() && data[*pos] != b'\n' {
                    *pos += 1;
                }
            } else { break; }
        }
        if *pos >= data.len() { return None; }
        let start = *pos;
        while *pos < data.len() && !data[*pos].is_ascii_whitespace()
            && data[*pos] != b'#' {
            *pos += 1;
        }
        Some(String::from_utf8_lossy(&data[start..*pos]).into_owned())
    };
    let magic = next_token(&mut pos)
        .ok_or("file kosong, magic number P6/P3 tidak ada")?;
    if magic != "P6" && magic != "P3" {
        return Err(format!(
            "magic number {:?} bukan PPM P6/P3 (format lain, mis. PNG, \
             belum didukung)", magic));
    }
    let parse_usize = |tok: Option<String>, what: &str|
        -> Result<usize, String> {
        tok.ok_or_else(|| format!("header terpotong, {} tidak ada", what))?
            .parse::<usize>()
            .map_err(|_| format!("{} bukan bilangan bulat valid", what))
    };
    let width = parse_usize(next_token(&mut pos), "lebar")?;
    let height = parse_usize(next_token(&mut pos), "tinggi")?;
    let maxval = parse_usize(next_token(&mut pos), "maxval")?;
    if width == 0 || height == 0 {
        return Err(format!("dimensi {}x{} tidak valid", width, height));
    }
    if maxval != 255 {
        return Err(format!(
            "maxval {} tidak didukung, harus 255", maxval));
    }
    let count = width.checked_mul(height)
        .filter(|&n| n <= 1 << 26)
        .ok_or_else(|| format!("dimensi {}x{} terlalu besar",
                                width, height))?;
    let mut pixels = Vec::with_capacity(count);
    if magic == "P6" {
        // Satu byte whitespace memisahkan header dari data biner
        // (CRLF dihitung satu pemisah).
        if pos >= data.len() || !data[pos].is_ascii_whitespace() {
            return Err("data biner P6 tidak ada setelah header".into());
        }
        pos += if data[pos] == b'\r'
            && data.get(pos + 1) == Some(&b'\n') { 2 } else { 1 };
        let need = count * 3;
        if data.len() - pos < need {
            return Err(format!(
                "data biner terpotong: butuh {} byte, ada {}",
                need, data.len() - pos));
        }
        for i in 0..count {
            let b = &data[pos + i * 3..pos + i * 3 + 3];
            pixels.push([b[0] as f64 / 255.0, b[1] as f64 / 255.0,
                         b[2] as f64 / 255.0]);
        }
    } else {
        for _ in 0..count {
            let mut px = [0.0; 3];
            for k in 0..3 {
                let v = parse_usize(next_token(&mut pos),
                                    "nilai piksel P3")?;
                if v > 255 {
                    return Err(format!(
                        "nilai piksel P3 {} melebihi maxval 255", v));
                }
                px[k] = v as f64 / 255.0;
            }
            pixels.push(px);
        }
    }
    Ok(Texture::Image { width, height, pixels, scale: 1.0 })
}

fn hash2(x: i64, y: i64) -> f64 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B97F4A7C15)
        ^ (y as u64).wrapping_mul(0xC2B2AE3D27D4EB4F);
    h ^= h >> 29;
    h = h.wrapping_mul(0xBF58476D1CE4E5B9);
    h ^= h >> 32;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Value noise 2D halus (2 oktaf), hasil 0..1.
pub fn value_noise(x: f64, y: f64) -> f64 {
    let one = |x: f64, y: f64| {
        let (xi, yi) = (x.floor() as i64, y.floor() as i64);
        let (xf, yf) = (x - xi as f64, y - yi as f64);
        let (sx, sy) = (xf * xf * (3.0 - 2.0 * xf), yf * yf * (3.0 - 2.0 * yf));
        let a = hash2(xi, yi) * (1.0 - sx) + hash2(xi + 1, yi) * sx;
        let b = hash2(xi, yi + 1) * (1.0 - sx) + hash2(xi + 1, yi + 1) * sx;
        a * (1.0 - sy) + b * sy
    };
    (one(x, y) * 0.65 + one(x * 2.13 + 7.3, y * 2.13 + 3.1) * 0.35).clamp(0.0, 1.0)
}

fn fresnel_schlick(cos_t: f64, f0: [f64; 3]) -> [f64; 3] {
    let m = (1.0 - cos_t.clamp(0.0, 1.0)).powi(5);
    [f0[0] + (1.0 - f0[0]) * m,
     f0[1] + (1.0 - f0[1]) * m,
     f0[2] + (1.0 - f0[2]) * m]
}

fn ggx_d(ndh: f64, alpha: f64) -> f64 {
    let a2 = alpha * alpha;
    let d = ndh * ndh * (a2 - 1.0) + 1.0;
    a2 / (PI * d * d)
}

fn smith_g1(ndx: f64, alpha: f64) -> f64 {
    let a2 = alpha * alpha;
    2.0 * ndx / (ndx + (a2 + (1.0 - a2) * ndx * ndx).sqrt())
}

/// BRDF PBR GGX: diffuse Lambert (dimatikan metallic) + specular GGX.
/// `l` = arah ke lampu, `v` = arah ke kamera, semua ternormalisasi.
pub fn brdf(base: [f64; 3], roughness: f64, metallic: f64,
            n: V3, l: V3, v: V3) -> [f64; 3] {
    let ndl = dot(n, l);
    let ndv = dot(n, v);
    if ndl <= 0.0 || ndv <= 0.0 { return [0.0; 3]; }
    let h = norm(add(l, v));
    let ndh = dot(n, h).max(0.0);
    let vdh = dot(v, h).max(0.0);
    let alpha = (roughness.clamp(0.03, 1.0)).powi(2);
    let f0 = [0.04 + (base[0] - 0.04) * metallic,
              0.04 + (base[1] - 0.04) * metallic,
              0.04 + (base[2] - 0.04) * metallic];
    let f = fresnel_schlick(vdh, f0);
    let d = ggx_d(ndh, alpha);
    let g = smith_g1(ndl, alpha) * smith_g1(ndv, alpha);
    let spec = d * g / (4.0 * ndv * ndl);
    let mut out = [0.0; 3];
    for k in 0..3 {
        // Diffuse hanya dari cahaya yang TIDAK dipantulkan
        // specular: faktor (1-F). Tanpa ini lantai dielektrik
        // roughness 0,05 tetap diffuse penuh di sudut miring
        // (F->1) sehingga pantulan cerminnya tenggelam dan
        // total reflektansi melebihi energi masuk.
        let diffuse = base[k] * (1.0 - metallic) * (1.0 - f[k]) / PI;
        out[k] = diffuse + f[k] * spec;
    }
    out
}

/// Probabilitas memilih lobus specular pada sampling BRDF path
/// tracer (campuran specular GGX / diffuse kosinus). Satu
/// definisi dipakai sampling maupun [`brdf_pdf`] supaya pdf
/// MIS konsisten dengan arah yang benar-benar disampling.
pub fn specular_lobe_prob(roughness: f64, metallic: f64) -> f64 {
    // Dulu dielektrik selalu p_spec=0,05 berapa pun roughness-nya:
    // pantulan lantai roughness 0,05 hanya disampling 5% jalur
    // (varians besar, tenggelam diffuse) walau GGX-nya tajam.
    // Sekarang peluang lobus specular naik kuat saat permukaan
    // licin (gloss=(1-r)^2): dielektrik r=0,05 -> ~0,50, r=0,9 ->
    // ~0,06; logam r=0,05 -> ~0,88. Ini pilihan estimator (pdf
    // di brdf_pdf memakai fungsi yang sama), bukan mengubah
    // energi BRDF: bobot tiap lobus tetap dibagi peluangnya.
    let r = roughness.clamp(0.0, 1.0);
    let m = metallic.clamp(0.0, 1.0);
    let gloss = (1.0 - r) * (1.0 - r);
    (0.05 + 0.85 * m * (1.0 - 0.4 * r)
        + (1.0 - m) * 0.5 * gloss).clamp(0.02, 0.98)
}

/// PDF (per satuan solid angle) arah `l` pada campuran sampling
/// BRDF path tracer: (1-p_spec)*kosinus diffuse + p_spec*GGX.
/// `l` = arah keluar menuju lampu/titik berikutnya, `v` = arah
/// ke kamera/vertex sebelumnya, semua ternormalisasi. Nol bila
/// `l` atau `v` di bawah permukaan.
pub fn brdf_pdf(roughness: f64, metallic: f64, n: V3, l: V3,
                v: V3) -> f64 {
    let ndl = dot(n, l);
    let ndv = dot(n, v);
    if ndl <= 0.0 || ndv <= 0.0 { return 0.0; }
    let p_spec = specular_lobe_prob(roughness, metallic);
    let mut pdf = (1.0 - p_spec) * ndl / PI;
    let h = norm(add(l, v));
    let ndh = dot(n, h);
    let vdh = dot(v, h);
    if ndh > 0.0 && vdh > 0.0 {
        let alpha = roughness.clamp(0.03, 1.0).powi(2);
        // pdf half-vector D*ndh, Jacobian h->l adalah 1/(4*vdh).
        pdf += p_spec * ggx_d(ndh, alpha) * ndh / (4.0 * vdh);
    }
    pdf
}

/// Bobot multiple importance sampling power heuristic (beta=2)
/// untuk teknik dengan `pdf_a` melawan teknik `pdf_b`:
/// pdf_a^2 / (pdf_a^2 + pdf_b^2). Pdf tak hingga (lampu delta
/// point/sun/spot pada NEE) memberi bobot 1; pdf nol memberi 0;
/// dua-duanya nol memberi 0 (tidak ada kontribusi sah).
pub fn mis_power_heuristic(pdf_a: f64, pdf_b: f64) -> f64 {
    if pdf_a.is_infinite() && pdf_a > 0.0 { return 1.0; }
    if pdf_b.is_infinite() && pdf_b > 0.0 { return 0.0; }
    let a = if pdf_a.is_finite() { pdf_a.max(0.0) } else { 0.0 };
    let b = if pdf_b.is_finite() { pdf_b.max(0.0) } else { 0.0 };
    let (a2, b2) = (a * a, b * b);
    if a2 + b2 <= 0.0 { 0.0 } else { a2 / (a2 + b2) }
}

/// PDF solid-angle sampling titik pada segitiga area light:
/// `pick_prob` (probabilitas memilih segitiga itu) dikonversi
/// dari pdf luas (1/area) ke pdf solid angle di titik shading.
/// `cos_light` = |cos sudut antara arah ke titik shading dan
/// normal segitiga| (emisi dua sisi, sama seperti emisi yang
/// ditambahkan path tracer dari sisi mana pun).
pub fn area_light_pdf(pick_prob: f64, area: f64, dist: f64,
                      cos_light: f64) -> f64 {
    if area <= 0.0 || dist <= 0.0 || cos_light <= 0.0
        || pick_prob <= 0.0 {
        return 0.0;
    }
    pick_prob * dist * dist / (area * cos_light)
}

/// Radiansi lampu di titik `p`: (arah ke lampu, radiansi RGB,
/// jarak ke lampu). None bila di luar kerucut spot.
fn light_radiance(light: &Light, p: V3) -> Option<(V3, [f64; 3], f64)> {
    match light.kind {
        LightKind::Sun => {
            let l = norm(scale(light.direction, -1.0));
            Some((l, [light.color[0] * light.energy,
                      light.color[1] * light.energy,
                      light.color[2] * light.energy], f64::INFINITY))
        }
        LightKind::Point | LightKind::Spot => {
            let to = sub(light.position, p);
            let dist = len(to);
            if dist < 1e-9 { return None; }
            let l = scale(to, 1.0 / dist);
            let mut att = light.energy / (dist * dist);
            if light.kind == LightKind::Spot {
                let cosang = dot(scale(l, -1.0), norm(light.direction));
                let outer = light.angle_deg.to_radians().cos();
                let inner = (light.angle_deg * 0.75).to_radians().cos();
                if cosang < outer { return None; }
                let t = ((cosang - outer) / (inner - outer).max(1e-9))
                    .clamp(0.0, 1.0);
                att *= t * t * (3.0 - 2.0 * t);
            }
            Some((l, [light.color[0] * att, light.color[1] * att,
                      light.color[2] * att], dist))
        }
    }
}

fn background_color(scene: &Scene, dir: V3) -> [f64; 3] {
    let t = (dir[2] * 0.5 + 0.5).clamp(0.0, 1.0);
    let bg = scene.background;
    [bg[0] * (0.55 + 0.9 * t), bg[1] * (0.55 + 0.9 * t),
     bg[2] * (0.55 + 1.05 * t)]
}

// ------------------------------------------------------- segitiga & BVH

#[derive(Clone)]
struct Tri {
    v: [V3; 3],
    n: [V3; 3],
    face_n: V3,
    uv: Option<[[f64; 2]; 3]>,
    vcol: Option<[[f64; 3]; 3]>,
    fcol: Option<[f64; 3]>,
    obj: usize,
}

fn scene_triangles(scene: &Scene) -> Vec<Tri> {
    let mut tris = Vec::new();
    for (oi, o) in scene.objects.iter().enumerate() {
        if !o.visible { continue; }
        // Normal sudut dengan crease angle ~37 derajat: tepi tajam
        // (box/bevel) tetap tajam, permukaan lengkung tetap halus.
        let face_normals: Vec<V3> = o.mesh.faces.iter()
            .map(|f| o.mesh.face_normal(*f)).collect();
        let mut vert_faces: Vec<Vec<usize>> =
            vec![Vec::new(); o.mesh.vertices.len()];
        for (fi, f) in o.mesh.faces.iter().enumerate() {
            for &vi in f { vert_faces[vi as usize].push(fi); }
        }
        let corner_normal = |fi: usize, vi: usize| -> V3 {
            let mut acc = [0.0; 3];
            for &fj in &vert_faces[vi] {
                if dot(face_normals[fi], face_normals[fj]) > 0.8 {
                    acc = add(acc, face_normals[fj]);
                }
            }
            let n = norm(acc);
            if len(n) < 1e-9 { face_normals[fi] } else { n }
        };
        let has_uv = o.mesh.uvs.len() == o.mesh.vertices.len()
            && !o.mesh.uvs.is_empty();
        // UV per-corner (seam) menang atas fallback per-vertex.
        let has_face_uv = o.mesh.has_face_uvs();
        let has_vc = o.mesh.vertex_colors.len() == o.mesh.vertices.len()
            && !o.mesh.vertex_colors.is_empty();
        let has_fc = o.mesh.face_colors.len() == o.mesh.faces.len()
            && !o.mesh.face_colors.is_empty();
        // Billboard silindris: putar vertex+normal mengelilingi
        // sumbu Z di centroid supaya arah hadap awal (-Y) menunjuk
        // kamera (proyeksi horizontal). Bayangan ikut bentuk
        // menghadap kamera karena tris yang sama dipakai shadow.
        let (bb_cos, bb_sin, bb_c) = if o.billboard {
            let c = o.mesh.centroid();
            let dx = scene.camera.position[0] - c[0];
            let dy = scene.camera.position[1] - c[1];
            let th = dx.atan2(-dy);
            (th.cos(), th.sin(), c)
        } else { (1.0, 0.0, [0.0; 3]) };
        let bb = |p: V3| -> V3 {
            if !o.billboard { return p; }
            let (x, y) = (p[0] - bb_c[0], p[1] - bb_c[1]);
            [bb_c[0] + x * bb_cos - y * bb_sin,
             bb_c[1] + x * bb_sin + y * bb_cos, p[2]]
        };
        let bbn = |n: V3| -> V3 {
            if !o.billboard { return n; }
            [n[0] * bb_cos - n[1] * bb_sin,
             n[0] * bb_sin + n[1] * bb_cos, n[2]]
        };
        for (fi, f) in o.mesh.faces.iter().enumerate() {
            let idx = [f[0] as usize, f[1] as usize, f[2] as usize];
            tris.push(Tri {
                v: [bb(o.mesh.vertices[idx[0]]),
                    bb(o.mesh.vertices[idx[1]]),
                    bb(o.mesh.vertices[idx[2]])],
                n: [bbn(corner_normal(fi, idx[0])),
                    bbn(corner_normal(fi, idx[1])),
                    bbn(corner_normal(fi, idx[2]))],
                face_n: bbn(o.mesh.face_normal(*f)),
                uv: if has_face_uv {
                    Some(o.mesh.face_uvs[fi])
                } else if has_uv { Some([o.mesh.uvs[idx[0]],
                    o.mesh.uvs[idx[1]], o.mesh.uvs[idx[2]]]) }
                else { None },
                vcol: if has_vc { Some([o.mesh.vertex_colors[idx[0]],
                    o.mesh.vertex_colors[idx[1]],
                    o.mesh.vertex_colors[idx[2]]]) } else { None },
                fcol: if has_fc { Some(o.mesh.face_colors[fi]) } else { None },
                obj: oi,
            });
        }
    }
    tris
}

struct BvhNode {
    lo: V3, hi: V3,
    left: usize, right: usize, // usize::MAX = daun
    start: usize, count: usize,
}

struct Bvh {
    nodes: Vec<BvhNode>,
    order: Vec<usize>,
}

impl Bvh {
    fn build(tris: &[Tri]) -> Bvh {
        let mut order: Vec<usize> = (0..tris.len()).collect();
        let mut nodes = Vec::new();
        if !tris.is_empty() {
            Self::build_rec(tris, &mut order, 0, tris.len(), &mut nodes);
        }
        Bvh { nodes, order }
    }
    fn build_rec(tris: &[Tri], order: &mut [usize], start: usize,
                 count: usize, nodes: &mut Vec<BvhNode>) -> usize {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        let mut clo = [f64::INFINITY; 3];
        let mut chi = [f64::NEG_INFINITY; 3];
        for &ti in &order[start..start + count] {
            let t = &tris[ti];
            let mut c = [0.0; 3];
            for v in &t.v {
                for k in 0..3 {
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                    c[k] += v[k] / 3.0;
                }
            }
            for k in 0..3 {
                clo[k] = clo[k].min(c[k]);
                chi[k] = chi[k].max(c[k]);
            }
        }
        let idx = nodes.len();
        nodes.push(BvhNode { lo, hi, left: usize::MAX, right: usize::MAX,
                             start, count });
        if count <= 8 { return idx; }
        let ext = [chi[0] - clo[0], chi[1] - clo[1], chi[2] - clo[2]];
        let axis = if ext[0] > ext[1] && ext[0] > ext[2] { 0 }
            else if ext[1] > ext[2] { 1 } else { 2 };
        if ext[axis] < 1e-12 { return idx; }
        let mid = start + count / 2;
        order[start..start + count].sort_by(|&a, &b| {
            let ca: f64 = tris[a].v.iter().map(|v| v[axis]).sum();
            let cb: f64 = tris[b].v.iter().map(|v| v[axis]).sum();
            ca.partial_cmp(&cb).unwrap_or(std::cmp::Ordering::Equal)
        });
        let left = Self::build_rec(tris, order, start, mid - start, nodes);
        let right = Self::build_rec(tris, order, mid,
                                     start + count - mid, nodes);
        nodes[idx].left = left;
        nodes[idx].right = right;
        nodes[idx].count = 0;
        idx
    }
}

fn ray_aabb(lo: V3, hi: V3, o: V3, inv_d: V3, tmax: f64) -> bool {
    let mut tmin = 0.0f64;
    let mut tmax = tmax;
    for k in 0..3 {
        let t0 = (lo[k] - o[k]) * inv_d[k];
        let t1 = (hi[k] - o[k]) * inv_d[k];
        tmin = tmin.max(t0.min(t1));
        tmax = tmax.min(t0.max(t1));
        if tmax < tmin { return false; }
    }
    true
}

/// Möller–Trumbore. Hasil (t, u, v) barycentric.
fn ray_tri(t: &Tri, o: V3, d: V3) -> Option<(f64, f64, f64)> {
    let e1 = sub(t.v[1], t.v[0]);
    let e2 = sub(t.v[2], t.v[0]);
    let p = cross(d, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-12 { return None; }
    let inv = 1.0 / det;
    let tv = sub(o, t.v[0]);
    let u = dot(tv, p) * inv;
    if !(0.0..=1.0).contains(&u) { return None; }
    let q = cross(tv, e1);
    let v = dot(d, q) * inv;
    if v < 0.0 || u + v > 1.0 { return None; }
    let tt = dot(e2, q) * inv;
    if tt > 1e-6 { Some((tt, u, v)) } else { None }
}

struct Hit { #[allow(dead_code)] t: f64, tri: usize, u: f64, v: f64 }

fn bvh_intersect(bvh: &Bvh, tris: &[Tri], o: V3, d: V3,
                 tmax: f64) -> Option<Hit> {
    if bvh.nodes.is_empty() { return None; }
    let inv_d = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
    let mut best: Option<Hit> = None;
    let mut limit = tmax;
    let mut stack = vec![0usize];
    while let Some(ni) = stack.pop() {
        let node = &bvh.nodes[ni];
        if !ray_aabb(node.lo, node.hi, o, inv_d, limit) { continue; }
        if node.left == usize::MAX {
            for &ti in &bvh.order[node.start..node.start + node.count] {
                if let Some((t, u, v)) = ray_tri(&tris[ti], o, d) {
                    if t < limit {
                        limit = t;
                        best = Some(Hit { t, tri: ti, u, v });
                    }
                }
            }
        } else {
            stack.push(node.left);
            stack.push(node.right);
        }
    }
    best
}

#[allow(dead_code)]
fn bvh_any_hit(bvh: &Bvh, tris: &[Tri], o: V3, d: V3, tmax: f64) -> bool {
    if bvh.nodes.is_empty() { return false; }
    let inv_d = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
    let mut stack = vec![0usize];
    while let Some(ni) = stack.pop() {
        let node = &bvh.nodes[ni];
        if !ray_aabb(node.lo, node.hi, o, inv_d, tmax) { continue; }
        if node.left == usize::MAX {
            for &ti in &bvh.order[node.start..node.start + node.count] {
                if let Some((t, _, _)) = ray_tri(&tris[ti], o, d) {
                    if t < tmax { return true; }
                }
            }
        } else {
            stack.push(node.left);
            stack.push(node.right);
        }
    }
    false
}

/// Alpha tekstur pada hit (1 bila bukan tekstur transparan).
fn hit_alpha(scene: &Scene, tris: &[Tri], hit: &Hit) -> f64 {
    let tri = &tris[hit.tri];
    let obj = &scene.objects[tri.obj];
    if !matches!(obj.texture, Texture::ImageAlpha { .. }) {
        return 1.0;
    }
    let w0 = 1.0 - hit.u - hit.v;
    let p = add(add(scale(tri.v[0], w0), scale(tri.v[1], hit.u)),
                scale(tri.v[2], hit.v));
    let uv = tri.uv.map(|u| [u[0][0] * w0 + u[1][0] * hit.u
                              + u[2][0] * hit.v,
                              u[0][1] * w0 + u[1][1] * hit.u
                              + u[2][1] * hit.v]);
    texture_alpha(obj, uv, p)
}

/// Intersect yang menembus bagian transparan tekstur alpha
/// (alpha < cutoff objek): karakter 2D berlubang tembus pandang
/// di path tracer. `t` hasil relatif origin asal.
fn bvh_intersect_alpha(scene: &Scene, bvh: &Bvh, tris: &[Tri],
                       o: V3, d: V3, tmax: f64) -> Option<Hit> {
    let (mut origin, mut traveled) = (o, 0.0);
    for _ in 0..32 {
        let hit = bvh_intersect(bvh, tris, origin, d,
                                tmax - traveled)?;
        let obj = &scene.objects[tris[hit.tri].obj];
        if hit_alpha(scene, tris, &hit) >= obj.alpha_cutoff {
            return Some(Hit { t: hit.t + traveled, ..hit });
        }
        traveled += hit.t + 1e-4;
        if traveled >= tmax { return None; }
        origin = add(o, scale(d, traveled));
    }
    None
}

/// Shadow ray alpha-aware: bagian transparan tidak menghalangi
/// cahaya, jadi bayangan mengikuti bentuk karakter.
fn bvh_any_hit_alpha(scene: &Scene, bvh: &Bvh, tris: &[Tri],
                     o: V3, d: V3, tmax: f64) -> bool {
    bvh_intersect_alpha(scene, bvh, tris, o, d, tmax).is_some()
}

// ------------------------------------------------------------- kamera

#[derive(Clone, Copy)]
struct Basis { right: V3, up: V3, fwd: V3 }

fn basis_from(fwd: V3, up_hint: V3) -> Basis {
    let fwd = norm(fwd);
    let mut right = cross(fwd, up_hint);
    if len(right) < 1e-9 { right = cross(fwd, [0.0, 1.0, 0.0]); }
    let right = norm(right);
    Basis { right, up: cross(right, fwd), fwd }
}

fn camera_basis(cam: &Camera) -> Basis {
    basis_from(sub(cam.target, cam.position), cam.up)
}

/// Kontroler kamera orbit (fondasi viewport interaktif tahap 3;
/// GUI-nya sendiri belum ada karena VM tanpa display).
#[derive(Clone, Debug)]
pub struct OrbitCamera {
    pub target: V3,
    pub yaw_deg: f64,
    pub pitch_deg: f64,
    pub distance: f64,
    pub fov_deg: f64,
}

impl OrbitCamera {
    pub fn new(target: V3, distance: f64) -> Self {
        OrbitCamera { target, yaw_deg: -45.0, pitch_deg: 25.0,
                      distance, fov_deg: 50.0 }
    }
    pub fn orbit(&mut self, dyaw_deg: f64, dpitch_deg: f64) {
        self.yaw_deg += dyaw_deg;
        self.pitch_deg = (self.pitch_deg + dpitch_deg).clamp(-89.0, 89.0);
    }
    pub fn zoom(&mut self, factor: f64) {
        self.distance = (self.distance * factor).clamp(0.1, 1000.0);
    }
    /// Geser target di bidang layar (dx kanan, dy atas, satuan dunia).
    pub fn pan(&mut self, dx: f64, dy: f64) {
        let cam = self.to_camera();
        let b = camera_basis(&cam);
        self.target = add(self.target,
            add(scale(b.right, dx), scale(b.up, dy)));
    }
    pub fn to_camera(&self) -> Camera {
        let (sy, cy) = self.yaw_deg.to_radians().sin_cos();
        let (sp, cp) = self.pitch_deg.to_radians().sin_cos();
        let offset = [self.distance * cp * cy,
                      self.distance * cp * sy,
                      self.distance * sp];
        Camera { position: add(self.target, offset),
                 target: self.target, up: [0.0, 0.0, 1.0],
                 fov_deg: self.fov_deg,
                 focus_distance: 0.0, aperture: 0.0 }
    }
}

// ---------------------------------------------------------- shadow map

struct ShadowMap {
    origin: V3,
    basis: Basis,
    /// Setengah lebar frustum ortografik; None = perspektif (tan setengah fov).
    ortho_half: Option<f64>,
    tan_half: f64,
    near: f64,
    far: f64,
    size: usize,
    depth: Vec<f32>,
}

impl ShadowMap {
    fn build(scene: &Scene, tris: &[Tri], origin: V3, fwd: V3,
             ortho_half: Option<f64>,
             fov_deg: f64, near: f64, far: f64, size: usize) -> ShadowMap {
        let up_hint = if fwd[2].abs() > 0.95 { [0.0, 1.0, 0.0] }
            else { [0.0, 0.0, 1.0] };
        let basis = basis_from(fwd, up_hint);
        let tan_half = (fov_deg.to_radians() / 2.0).tan();
        let mut depth = vec![f32::INFINITY; size * size];
        for t in tris {
            let mut pts = [[0.0; 3]; 3];
            let mut ok = true;
            for i in 0..3 {
                let rel = sub(t.v[i], origin);
                let z = dot(rel, basis.fwd);
                if z < near { ok = false; break; }
                let (x, y) = (dot(rel, basis.right), dot(rel, basis.up));
                let (sx, sy) = match ortho_half {
                    Some(h) => ((x / h * 0.5 + 0.5) * size as f64,
                                (0.5 - y / h * 0.5) * size as f64),
                    None => ((x / (z * tan_half) * 0.5 + 0.5) * size as f64,
                             (0.5 - y / (z * tan_half) * 0.5) * size as f64),
                };
                pts[i] = [sx, sy, z];
            }
            if !ok { continue; }
            // Alpha cutout: bayangan mengikuti bentuk karakter.
            let obj = &scene.objects[t.obj];
            let alpha_tri = if matches!(obj.texture,
                Texture::ImageAlpha { .. }) {
                Some((obj, t))
            } else { None };
            raster_depth(&mut depth, size, pts,
                         ortho_half.is_none(), alpha_tri);
        }
        ShadowMap { origin, basis, ortho_half, tan_half, near, far,
                    size, depth }
    }

    /// 1 = terang penuh, 0 = bayangan penuh (PCF 3x3).
    fn sample(&self, p: V3, n: V3, l: V3) -> f64 {
        let rel = sub(p, self.origin);
        let z = dot(rel, self.basis.fwd);
        if z < self.near || z > self.far { return 1.0; }
        let (x, y) = (dot(rel, self.basis.right), dot(rel, self.basis.up));
        let (u, v) = match self.ortho_half {
            Some(h) => (x / h * 0.5 + 0.5, 0.5 - y / h * 0.5),
            None => (x / (z * self.tan_half) * 0.5 + 0.5,
                     0.5 - y / (z * self.tan_half) * 0.5),
        };
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return 1.0;
        }
        let texel_world = match self.ortho_half {
            Some(h) => 2.0 * h / self.size as f64,
            None => 2.0 * z * self.tan_half / self.size as f64,
        };
        let bias = texel_world * (1.2 + 3.0 * (1.0 - dot(n, l).clamp(0.0, 1.0)));
        let cx = (u * self.size as f64) as i64;
        let cy = (v * self.size as f64) as i64;
        let mut lit = 0.0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (px, py) = (cx + dx, cy + dy);
                if px < 0 || py < 0 || px >= self.size as i64
                    || py >= self.size as i64 {
                    lit += 1.0;
                    continue;
                }
                let stored = self.depth[py as usize * self.size
                    + px as usize] as f64;
                if z - bias <= stored { lit += 1.0; }
            }
        }
        lit / 9.0
    }
}

fn raster_depth(depth: &mut [f32], size: usize, pts: [[f64; 3]; 3],
                perspective: bool,
                alpha_tri: Option<(&Object, &Tri)>) {
    let minx = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min)
        .floor().max(0.0) as i64;
    let maxx = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max)
        .ceil().min(size as f64 - 1.0) as i64;
    let miny = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min)
        .floor().max(0.0) as i64;
    let maxy = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max)
        .ceil().min(size as f64 - 1.0) as i64;
    if minx > maxx || miny > maxy { return; }
    let area = edge(pts[0], pts[1], pts[2]);
    if area.abs() < 1e-12 { return; }
    for py in miny..=maxy {
        for px in minx..=maxx {
            let p = [px as f64 + 0.5, py as f64 + 0.5, 0.0];
            let w0 = edge(pts[1], pts[2], p) / area;
            let w1 = edge(pts[2], pts[0], p) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 { continue; }
            if let Some((obj, tri)) = alpha_tri {
                let uv = tri.uv.map(|u| [
                    u[0][0] * w0 + u[1][0] * w1 + u[2][0] * w2,
                    u[0][1] * w0 + u[1][1] * w1 + u[2][1] * w2]);
                let world = [
                    tri.v[0][0] * w0 + tri.v[1][0] * w1
                        + tri.v[2][0] * w2,
                    tri.v[0][1] * w0 + tri.v[1][1] * w1
                        + tri.v[2][1] * w2,
                    tri.v[0][2] * w0 + tri.v[1][2] * w1
                        + tri.v[2][2] * w2];
                if texture_alpha(obj, uv, world) < obj.alpha_cutoff {
                    continue;
                }
            }
            // Perspektif: interpolasi 1/z. Ortografik: z linear di
            // ruang layar lampu (1/z di sini = sumber shadow acne).
            let z = if perspective {
                1.0 / (w0 / pts[0][2] + w1 / pts[1][2] + w2 / pts[2][2])
            } else {
                w0 * pts[0][2] + w1 * pts[1][2] + w2 * pts[2][2]
            };
            let i = py as usize * size + px as usize;
            if (z as f32) < depth[i] { depth[i] = z as f32; }
        }
    }
}

fn edge(a: [f64; 3], b: [f64; 3], p: [f64; 3]) -> f64 {
    (p[0] - a[0]) * (b[1] - a[1]) - (p[1] - a[1]) * (b[0] - a[0])
}

enum LightShadow {
    None,
    Single(ShadowMap),
    Cube([ShadowMap; 6]),
}

fn build_shadows(scene: &Scene, tris: &[Tri],
                 settings: &RenderSettings) -> Vec<LightShadow> {
    if !settings.shadows {
        return scene.lights.iter().map(|_| LightShadow::None).collect();
    }
    // Bola pembatas scene.
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for t in tris {
        for v in &t.v {
            for k in 0..3 { lo[k] = lo[k].min(v[k]); hi[k] = hi[k].max(v[k]); }
        }
    }
    if tris.is_empty() {
        return scene.lights.iter().map(|_| LightShadow::None).collect();
    }
    let center = scale(add(lo, hi), 0.5);
    let radius = (len(sub(hi, lo)) / 2.0).max(0.1);
    // Berlaku semua jenis lampu di bawah: sun & spot memakai `size`
    // penuh, point setengahnya per muka kubus.
    let size = settings.shadow_size.clamp(256, 4096);
    scene.lights.iter().map(|light| {
        match light.kind {
            LightKind::Sun => {
                let dir = norm(light.direction);
                let origin = sub(center, scale(dir, radius + 2.0));
                LightShadow::Single(ShadowMap::build(scene, tris, origin, dir,
                    Some(radius * 1.05), 90.0, 0.1,
                    2.0 * radius + 4.0, size))
            }
            LightKind::Spot => {
                let far = len(sub(center, light.position)) + radius + 1.0;
                LightShadow::Single(ShadowMap::build(scene, tris, light.position,
                    light.direction, None, light.angle_deg * 2.0,
                    0.05, far, size))
            }
            LightKind::Point => {
                let far = len(sub(center, light.position)) + radius + 1.0;
                let dirs = [[1.0,0.0,0.0],[-1.0,0.0,0.0],[0.0,1.0,0.0],
                            [0.0,-1.0,0.0],[0.0,0.0,1.0],[0.0,0.0,-1.0]];
                let maps: Vec<ShadowMap> = dirs.iter().map(|d|
                    ShadowMap::build(scene, tris, light.position, *d, None,
                                     90.0, 0.05, far, size / 2)).collect();
                let mut it = maps.into_iter();
                LightShadow::Cube([it.next().unwrap(), it.next().unwrap(),
                    it.next().unwrap(), it.next().unwrap(),
                    it.next().unwrap(), it.next().unwrap()])
            }
        }
    }).collect()
}

fn shadow_factor(shadow: &LightShadow, light: &Light, p: V3, n: V3,
                 l: V3) -> f64 {
    match shadow {
        LightShadow::None => 1.0,
        LightShadow::Single(m) => m.sample(p, n, l),
        LightShadow::Cube(maps) => {
            let d = sub(p, light.position);
            let (ax, ay, az) = (d[0].abs(), d[1].abs(), d[2].abs());
            let face = if ax >= ay && ax >= az {
                if d[0] > 0.0 { 0 } else { 1 }
            } else if ay >= az {
                if d[1] > 0.0 { 2 } else { 3 }
            } else if d[2] > 0.0 { 4 } else { 5 };
            maps[face].sample(p, n, l)
        }
    }
}

// ------------------------------------------------------------ rasterizer

/// Shading satu titik: (langsung+emisi+pantulan, ambient diffuse).
/// Ambient dipisah supaya SSAO hanya menggelapkan ambient diffuse,
/// bukan lampu langsung maupun pantulan specular. `refl_geo` =
/// (tris, BVH) untuk sinar pantul raster satu pantulan; None =
/// hanya env prosedural (juga menghentikan rekursi pantulan).
fn shade_point(scene: &Scene, shadows: &[LightShadow], obj: &Object,
               p: V3, n: V3, view_dir: V3, uv: Option<[f64; 2]>,
               vcol: Option<[f64; 3]>, fcol: Option<[f64; 3]>,
               refl_geo: Option<(&[Tri], &Bvh)>)
               -> ([f64; 3], [f64; 3]) {
    let (base, roughness, metallic, emission, n) =
        surface_of(obj, uv, p, n, view_dir, vcol, fcol);
    // Unlit: warna rata persis seperti gambar asli (sRGB),
    // lampu/bayangan/ambient tidak berpengaruh.
    if obj.unlit {
        return (unlit_linear(base), [0.0; 3]);
    }
    let mut direct = emission;
    // SSS translucency: ketebalan diukur sinar masuk permukaan
    // (-n) sampai keluar sisi lain objek yang sama. Hanya bila
    // geometri BVH tersedia (bukan rekursi pantulan).
    let sss_thickness = if obj.sss_strength > 0.0 {
        refl_geo.and_then(|(tris, bvh)| {
            let origin = add(p, scale(n, -1e-3));
            bvh_intersect(bvh, tris, origin, scale(n, -1.0),
                          f64::INFINITY)
                .map(|hit| hit.t)
        }).unwrap_or(f64::INFINITY)
    } else { f64::INFINITY };
    for (li, light) in scene.lights.iter().enumerate() {
        if let Some((l, radiance, _)) = light_radiance(light, p) {
            // Cahaya tembus SSS tidak memakai shadow map titik
            // depan (lampu di belakang memang teroklusi di sana);
            // atenuasinya dari ketebalan material sendiri.
            if obj.sss_strength > 0.0 && metallic < 0.5 {
                let sss = crate::dof_sss::sss_direct(
                    obj, base, n, l, sss_thickness);
                for k in 0..3 { direct[k] += sss[k] * radiance[k]; }
            }
            let ndl = dot(n, l);
            if ndl <= 0.0 { continue; }
            let sf = shadows.get(li)
                .map(|s| shadow_factor(s, light, p, n, l)).unwrap_or(1.0);
            if sf <= 0.0 { continue; }
            let f = brdf(base, roughness, metallic, n, l, view_dir);
            for k in 0..3 {
                direct[k] += f[k] * radiance[k] * ndl * sf;
            }
        }
    }
    // Ambient hemisphere (diffuse) + pantulan lingkungan dari env
    // map prosedural mengikuti vektor pantul (specular).
    let hemi = 0.5 + 0.5 * n[2];
    let amb = 0.06 + 0.20 * hemi;
    let f0 = [0.04 + (base[0] - 0.04) * metallic,
              0.04 + (base[1] - 0.04) * metallic,
              0.04 + (base[2] - 0.04) * metallic];
    let fres = fresnel_schlick(dot(n, view_dir).clamp(0.0, 1.0), f0);
    let refl = norm(sub(scale(n, 2.0 * dot(n, view_dir)), view_dir));
    let env = env_radiance(scene, refl, n, roughness);
    let env_gain = 1.0 - 0.3 * roughness.clamp(0.0, 1.0);
    // Pantulan objek sungguhan untuk permukaan licin: dulu raster
    // hanya memantulkan gradien langit prosedural, jadi lantai
    // roughness 0,05 tidak pernah memantulkan bola di atasnya.
    // Satu sinar pantul cermin (BVH yang sama dengan pathtrace),
    // dibaur ke env saat roughness naik (blur GGX kasar): r=0,05
    // hampir murni sinar pantul, r>=0,4 murni env. Hasil hit
    // di-shade tanpa pantulan lanjutan (satu pantulan saja).
    let mut refl_rad = env;
    let r = roughness.clamp(0.0, 1.0);
    if r < 0.4 {
        if let Some((tris, bvh)) = refl_geo {
            let gloss = 1.0 - r / 0.4;
            let origin = add(p, scale(n, 1e-4));
            let hit_rad = match bvh_intersect(bvh, tris, origin, refl,
                                              f64::INFINITY) {
                Some(hit) => {
                    let tri = &tris[hit.tri];
                    let w0 = 1.0 - hit.u - hit.v;
                    let hp = add(add(scale(tri.v[0], w0),
                                     scale(tri.v[1], hit.u)),
                                 scale(tri.v[2], hit.v));
                    let mut hn = norm(add(add(scale(tri.n[0], w0),
                                              scale(tri.n[1], hit.u)),
                                          scale(tri.n[2], hit.v)));
                    if dot(hn, refl) > 0.0 { hn = scale(hn, -1.0); }
                    let huv = tri.uv.map(|u|
                        [u[0][0] * w0 + u[1][0] * hit.u + u[2][0] * hit.v,
                         u[0][1] * w0 + u[1][1] * hit.u + u[2][1] * hit.v]);
                    let hvcol = tri.vcol.map(|c| {
                        let mut acc = [0.0; 3];
                        for k in 0..3 {
                            acc[k] = c[0][k] * w0 + c[1][k] * hit.u
                                + c[2][k] * hit.v;
                        }
                        acc
                    });
                    let (hd, ha) = shade_point(
                        scene, shadows, &scene.objects[tri.obj], hp, hn,
                        scale(refl, -1.0), huv, hvcol, tri.fcol, None);
                    [hd[0] + ha[0], hd[1] + ha[1], hd[2] + ha[2]]
                }
                // Miss = memantulkan lingkungan (langit env),
                // bukan warna latar kamera yang gelap.
                None => env,
            };
            for k in 0..3 {
                refl_rad[k] = env[k] * (1.0 - gloss)
                    + hit_rad[k] * gloss;
            }
        }
    }
    let mut ambient = [0.0; 3];
    for k in 0..3 {
        // Ambient diffuse juga dikurangi (1-F): di sudut miring
        // permukaan licin jadi cermin, bukan diffuse + cermin.
        ambient[k] = base[k] * (1.0 - metallic) * (1.0 - fres[k]) * amb;
        // Pantulan masuk `direct` supaya SSAO tidak menggelapkan
        // pantulan cermin lantai dekat objek.
        direct[k] += fres[k] * refl_rad[k] * env_gain;
    }
    (direct, ambient)
}

/// Radiansi lingkungan prosedural untuk pantulan raster: gradien
/// langit (zenith biru) → horizon terang → tanah hangat, plus
/// cakram matahari + halo dari tiap lampu sun, disample pada arah
/// pantul `dir`. Kecerahan keseluruhan diskalakan warna latar
/// scene. `roughness` tinggi membaurkan hasil ke rata-rata
/// hemisphere (gradien di arah normal + rata-rata global, cakram
/// matahari terencerkan), meniru blur env map kasar tanpa tekstur
/// mip. Bukan HDRI sungguhan — tidak ada file lingkungan yang
/// dimuat; bentuknya selalu langit/tanah generik ini.
fn env_radiance(scene: &Scene, dir: V3, normal: V3,
                roughness: f64) -> [f64; 3] {
    let bg = scene.background;
    let bg_lum = 0.3 * bg[0] + 0.6 * bg[1] + 0.1 * bg[2];
    let gain = (bg_lum / 0.063).clamp(0.35, 3.0);
    let zenith = [0.20 * gain, 0.36 * gain, 0.70 * gain];
    let horizon = [0.62 * gain, 0.68 * gain, 0.74 * gain];
    let ground = [0.18 * gain, 0.14 * gain, 0.10 * gain];
    let gradient = |d: V3| -> [f64; 3] {
        let (a, b, t) = if d[2] >= 0.0 {
            (horizon, zenith, d[2].clamp(0.0, 1.0).powf(0.55))
        } else {
            (horizon, ground, (-d[2]).clamp(0.0, 1.0).powf(0.45))
        };
        [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t,
         a[2] + (b[2] - a[2]) * t]
    };
    let mut sharp = gradient(dir);
    let mut sun_avg = [0.0; 3];
    for light in &scene.lights {
        if light.kind != LightKind::Sun { continue; }
        let to_sun = norm(scale(light.direction, -1.0));
        let c = dot(dir, to_sun);
        if c > 0.0 {
            // Cakram ~1,5°–4° + halo lebar; radiansi sebanding
            // energi sun supaya highlight pantulan terasa.
            let t = ((c - 0.99756) / (0.99966 - 0.99756))
                .clamp(0.0, 1.0);
            let disc = t * t * (3.0 - 2.0 * t);
            let halo = c.powf(600.0) * 0.35 + c.powf(60.0) * 0.06;
            for k in 0..3 {
                sharp[k] += light.color[k] * light.energy
                    * (disc * 1.2 + halo);
            }
        }
        // Di rata-rata hemisphere cakram kecil terencerkan jauh.
        for k in 0..3 {
            sun_avg[k] += light.color[k] * light.energy * 0.02;
        }
    }
    let blur = roughness.clamp(0.0, 1.0).powf(1.5);
    if blur <= 0.0 { return sharp; }
    let grad_n = gradient(normal);
    let mut out = [0.0; 3];
    for k in 0..3 {
        let mean = (zenith[k] + 2.0 * horizon[k] + ground[k]) / 4.0
            + sun_avg[k];
        let avg = 0.45 * grad_n[k] + 0.55 * mean;
        out[k] = sharp[k] * (1.0 - blur) + avg * blur;
    }
    out
}

#[derive(Clone, Copy)]
struct ClipVert {
    view: V3, // x kanan, y atas, z ke depan (positif)
    world: V3,
    normal: V3,
    uv: [f64; 2],
    vcol: [f64; 3],
}

fn lerp_vert(a: ClipVert, b: ClipVert, t: f64) -> ClipVert {
    let l3 = |x: V3, y: V3| [x[0] + (y[0] - x[0]) * t,
                             x[1] + (y[1] - x[1]) * t,
                             x[2] + (y[2] - x[2]) * t];
    ClipVert { view: l3(a.view, b.view), world: lerp(a.world, b.world, t),
               normal: l3(a.normal, b.normal),
               uv: [a.uv[0] + (b.uv[0] - a.uv[0]) * t,
                    a.uv[1] + (b.uv[1] - a.uv[1]) * t],
               vcol: l3(a.vcol, b.vcol) }
}

/// Render raster CPU: z-buffer, shading PBR per piksel, shadow map,
/// SSAO, supersampling anti-aliasing.
pub fn render_raster(scene: &Scene, settings: &RenderSettings) -> Image {
    let ss = settings.supersample.clamp(1, 4);
    let (w, h) = (settings.width.max(1) * ss, settings.height.max(1) * ss);
    let cam = &scene.camera;
    let basis = camera_basis(cam);
    let tan_v = (cam.fov_deg.to_radians() / 2.0).tan();
    let tan_h = tan_v * (w as f64 / h as f64);
    let tris = scene_triangles(scene);
    let shadows = build_shadows(scene, &tris, settings);
    // BVH untuk sinar pantul permukaan licin (roughness < 0,4).
    let refl_bvh = Bvh::build(&tris);

    let mut direct_buf = vec![[0.0; 3]; w * h];
    let mut ambient_buf = vec![[0.0; 3]; w * h];
    let mut depth = vec![f64::INFINITY; w * h];
    let mut normal_buf = vec![[0.0; 3]; w * h];
    // Latar gradien per baris.
    for y in 0..h {
        let ndc_y = 1.0 - 2.0 * (y as f64 + 0.5) / h as f64;
        let dir = norm(add(basis.fwd, scale(basis.up, ndc_y * tan_v)));
        let bg = background_color(scene, dir);
        for x in 0..w {
            direct_buf[y * w + x] = bg;
        }
    }

    let near = 0.05;
    for tri in &tris {
        let obj = &scene.objects[tri.obj];
        let mut poly: Vec<ClipVert> = (0..3).map(|i| {
            let rel = sub(tri.v[i], cam.position);
            ClipVert {
                view: [dot(rel, basis.right), dot(rel, basis.up),
                       dot(rel, basis.fwd)],
                world: tri.v[i],
                normal: if settings.smooth { tri.n[i] } else { tri.face_n },
                uv: tri.uv.map(|u| u[i]).unwrap_or([0.0, 0.0]),
                vcol: tri.vcol.map(|c| c[i]).unwrap_or([1.0, 1.0, 1.0]),
            }
        }).collect();
        // Clip terhadap bidang dekat z >= near (Sutherland–Hodgman).
        let mut clipped: Vec<ClipVert> = Vec::new();
        for i in 0..poly.len() {
            let (cur, nxt) = (poly[i], poly[(i + 1) % poly.len()]);
            let (dc, dn) = (cur.view[2] - near, nxt.view[2] - near);
            if dc >= 0.0 { clipped.push(cur); }
            if (dc >= 0.0) != (dn >= 0.0) {
                clipped.push(lerp_vert(cur, nxt, dc / (dc - dn)));
            }
        }
        poly = clipped;
        if poly.len() < 3 { continue; }
        for fan in 1..poly.len() - 1 {
            let vs = [poly[0], poly[fan], poly[fan + 1]];
            let mut pts = [[0.0; 3]; 3];
            for i in 0..3 {
                let v = vs[i].view;
                pts[i] = [(v[0] / (v[2] * tan_h) * 0.5 + 0.5) * w as f64,
                          (0.5 - v[1] / (v[2] * tan_v) * 0.5) * h as f64,
                          v[2]];
            }
            let area = edge(pts[0], pts[1], pts[2]);
            if area.abs() < 1e-12 { continue; }
            let minx = pts.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min)
                .floor().max(0.0) as i64;
            let maxx = pts.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max)
                .ceil().min(w as f64 - 1.0) as i64;
            let miny = pts.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min)
                .floor().max(0.0) as i64;
            let maxy = pts.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max)
                .ceil().min(h as f64 - 1.0) as i64;
            if minx > maxx || miny > maxy { continue; }
            for py in miny..=maxy {
                for px in minx..=maxx {
                    let p = [px as f64 + 0.5, py as f64 + 0.5, 0.0];
                    let w0 = edge(pts[1], pts[2], p) / area;
                    let w1 = edge(pts[2], pts[0], p) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 { continue; }
                    let ws = [w0, w1, w2];
                    let inv_z: f64 = (0..3).map(|i| ws[i] / vs[i].view[2]).sum();
                    let z = 1.0 / inv_z;
                    let idx = py as usize * w + px as usize;
                    if z >= depth[idx] { continue; }
                    // Interpolasi perspektif-benar.
                    let interp3 = |get: &dyn Fn(&ClipVert) -> V3| -> V3 {
                        let mut acc = [0.0; 3];
                        for i in 0..3 {
                            let a = get(&vs[i]);
                            let f = ws[i] / vs[i].view[2] * z;
                            for k in 0..3 { acc[k] += a[k] * f; }
                        }
                        acc
                    };
                    let world = interp3(&|v| v.world);
                    let mut n = norm(interp3(&|v| v.normal));
                    let view_dir = norm(sub(cam.position, world));
                    if dot(n, view_dir) < 0.0 { n = scale(n, -1.0); }
                    let uv = if tri.uv.is_some() {
                        let mut acc = [0.0; 2];
                        for i in 0..3 {
                            let f = ws[i] / vs[i].view[2] * z;
                            acc[0] += vs[i].uv[0] * f;
                            acc[1] += vs[i].uv[1] * f;
                        }
                        Some(acc)
                    } else { None };
                    let vcol = if tri.vcol.is_some() {
                        Some(interp3(&|v| v.vcol))
                    } else { None };
                    // Alpha cutout: bagian transparan tekstur
                    // karakter 2D tembus (tidak menulis depth).
                    if texture_alpha(obj, uv, world) < obj.alpha_cutoff {
                        continue;
                    }
                    let (direct, ambient) = shade_point(scene, &shadows,
                        obj, world, n, view_dir, uv, vcol, tri.fcol,
                        Some((&tris, &refl_bvh)));
                    depth[idx] = z;
                    direct_buf[idx] = direct;
                    ambient_buf[idx] = ambient;
                    normal_buf[idx] = n;
                }
            }
        }
    }

    let ao_buf = if settings.ao {
        let ao_radius = if settings.ao_radius.is_finite() {
            settings.ao_radius.clamp(0.01, 10.0)
        } else { 0.55 };
        ssao(&depth, &normal_buf, w, h, tan_h, tan_v, basis,
             settings.ao_strength, ao_radius)
    } else {
        vec![1.0; w * h]
    };

    // Gabung + downsample supersampling.
    let (ow, oh) = (settings.width.max(1), settings.height.max(1));
    let mut img = Image::new(ow, oh, [0.0; 3]);
    for y in 0..oh {
        for x in 0..ow {
            let mut acc = [0.0; 3];
            for dy in 0..ss {
                for dx in 0..ss {
                    let i = (y * ss + dy) * w + (x * ss + dx);
                    for k in 0..3 {
                        acc[k] += direct_buf[i][k]
                            + ambient_buf[i][k] * ao_buf[i];
                    }
                }
            }
            let n = (ss * ss) as f64;
            img.pixels[y * ow + x] = [acc[0] / n, acc[1] / n, acc[2] / n];
            let mut cov = 0.0;
            for dy in 0..ss { for dx in 0..ss {
                if depth[(y * ss + dy) * w + (x * ss + dx)].is_finite() {
                    cov += 1.0;
                }
            } }
            img.alpha[y * ow + x] = cov / n;
        }
    }
    apply_volume_raster(scene, &mut img, &depth, w, h, ss, basis,
                        tan_h, tan_v, settings.volume_noise_scale,
                        settings.volume_noise_amp);
    // Depth of field pasca-proses dari depth pass (bukaan > 0)
    // dan/atau kabut jarak: kedalaman keluaran = rata-rata
    // kedalaman finite blok supersample; latar murni tetap
    // INFINITY (blur jauh / kabut penuh).
    if cam.aperture > 0.0 || scene.fog_end > 0.0 {
        let mut depth_out = vec![f64::INFINITY; ow * oh];
        for y in 0..oh {
            for x in 0..ow {
                let (mut sum, mut cnt) = (0.0, 0.0);
                for dy in 0..ss { for dx in 0..ss {
                    let z = depth[(y * ss + dy) * w + (x * ss + dx)];
                    if z.is_finite() { sum += z; cnt += 1.0; }
                } }
                if cnt > 0.0 { depth_out[y * ow + x] = sum / cnt; }
            }
        }
        if scene.fog_end > 0.0 {
            for i in 0..ow * oh {
                img.pixels[i] = apply_fog(scene, img.pixels[i],
                                          depth_out[i]);
            }
        }
        if cam.aperture > 0.0 {
            img = crate::dof_sss::apply_dof(
                &img, &depth_out, cam.focus_distance_eff(),
                cam.aperture, tan_v);
        }
    }
    img
}

/// Segment sinar di dalam kotak volume: (t_masuk, t_keluar).
pub fn volume_segment(scene: &Scene, o: V3, d: V3)
    -> Option<(f64, f64)> {
    if scene.volume_density <= 0.0 { return None; }
    let (mut t0, mut t1) = (0.0f64, f64::INFINITY);
    for k in 0..3 {
        if d[k].abs() < 1e-12 {
            if o[k] < scene.volume_min[k] || o[k] > scene.volume_max[k] {
                return None;
            }
        } else {
            let mut a = (scene.volume_min[k] - o[k]) / d[k];
            let mut b = (scene.volume_max[k] - o[k]) / d[k];
            if a > b { std::mem::swap(&mut a, &mut b); }
            t0 = t0.max(a); t1 = t1.min(b);
            if t1 <= t0 { return None; }
        }
    }
    Some((t0.max(0.0), t1))
}
fn volume_inscatter(scene: &Scene) -> [f64; 3] {
    let mut e = 0.35;
    for l in &scene.lights {
        e += match l.kind { LightKind::Sun => l.energy * 0.25,
                            _ => (l.energy / 60.0).min(1.0) * 0.3 };
    }
    scale(scene.volume_color, e.min(2.0))
}
fn apply_volume_raster(scene: &Scene, img: &mut Image, depth: &[f64],
                       w: usize, h: usize, ss: usize, basis: Basis,
                       tan_h: f64, tan_v: f64, noise_scale: f64,
                       noise_amp: f64) {
    if scene.volume_density <= 0.0 { return; }
    let insc = volume_inscatter(scene);
    for y in 0..img.height { for x in 0..img.width {
        // Rata-rata transmittance subpiksel.
        let (mut tr, mut cnt) = (0.0, 0.0);
        for dy in 0..ss { for dx in 0..ss {
            let (sx, sy) = (x * ss + dx, y * ss + dy);
            let ndc_x = 2.0 * (sx as f64 + 0.5) / w as f64 - 1.0;
            let ndc_y = 1.0 - 2.0 * (sy as f64 + 0.5) / h as f64;
            let dir = norm(add(add(basis.fwd,
                scale(basis.right, ndc_x * tan_h)),
                scale(basis.up, ndc_y * tan_v)));
            let mut t = 1.0;
            if let Some((a, b)) = volume_segment(scene,
                                                 scene.camera.position, dir) {
                let dz = depth[sy * w + sx];
                // depth = jarak view-z; konversi kasar ke t sinar.
                let t_hit = if dz.is_finite() {
                    dz / dot(dir, basis.fwd).max(0.1)
                } else { b };
                t = crate::perbaikan3::volume_transmittance(
                    scene.volume_density, scene.camera.position, dir,
                    a, b.min(t_hit), noise_scale, noise_amp);
            }
            tr += t; cnt += 1.0;
        } }
        let t = tr / cnt;
        let i = y * img.width + x;
        for k in 0..3 {
            img.pixels[i][k] = img.pixels[i][k] * t + insc[k] * (1.0 - t);
        }
        img.alpha[i] = img.alpha[i] * t + (1.0 - t);
    } }
}

/// SSAO sederhana: kernel hemisphere 16 sampel di ruang pandang
/// sejauh `radius` satuan dunia dari permukaan, dibandingkan ke
/// depth buffer, lalu blur 3x3. Kualitas kasar (screen-space) —
/// jujur, bukan AO fisik.
fn ssao(depth: &[f64], normals: &[V3], w: usize, h: usize,
        tan_h: f64, tan_v: f64, basis: Basis, strength: f64,
        radius: f64) -> Vec<f64> {
    let mut kernel: Vec<V3> = Vec::new();
    let mut rng = Rng::seeded(777);
    for i in 0..16 {
        let mut v = [rng.f64() * 2.0 - 1.0, rng.f64() * 2.0 - 1.0,
                     rng.f64()];
        v = norm(v);
        let s = 0.15 + 0.85 * (i as f64 / 16.0).powi(2);
        kernel.push(scale(v, s));
    }
    let mut ao = vec![1.0f64; w * h];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let z = depth[i];
            if !z.is_finite() { continue; }
            // Posisi & normal di ruang pandang (x kanan, y atas, z depan).
            let pos = [(2.0 * (x as f64 + 0.5) / w as f64 - 1.0) * z * tan_h,
                       (1.0 - 2.0 * (y as f64 + 0.5) / h as f64) * z * tan_v,
                       z];
            let nw = normals[i];
            let n = norm([dot(nw, basis.right), dot(nw, basis.up),
                          dot(nw, basis.fwd)]);
            let tangent = norm(if n[0].abs() < 0.9 {
                cross([1.0, 0.0, 0.0], n)
            } else { cross([0.0, 1.0, 0.0], n) });
            let bitangent = cross(n, tangent);
            let mut occluded = 0.0;
            for k in &kernel {
                let off = add(add(scale(tangent, k[0]),
                                  scale(bitangent, k[1])),
                              scale(n, k[2]));
                let sp = add(pos, scale(off, radius));
                if sp[2] < 0.05 { continue; }
                let sx = ((sp[0] / (sp[2] * tan_h) * 0.5 + 0.5)
                    * w as f64) as i64;
                let sy = ((0.5 - sp[1] / (sp[2] * tan_v) * 0.5)
                    * h as f64) as i64;
                if sx < 0 || sy < 0 || sx >= w as i64 || sy >= h as i64 {
                    continue;
                }
                let stored = depth[sy as usize * w + sx as usize];
                if stored.is_finite() && stored < sp[2] - 0.02
                    && (sp[2] - stored) < radius * 1.5 {
                    occluded += 1.0;
                }
            }
            ao[i] = 1.0 - strength * (occluded / kernel.len() as f64);
        }
    }
    // Blur kotak 3x3.
    let mut blurred = ao.clone();
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0;
            let mut cnt = 0.0;
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let (px, py) = (x as i64 + dx, y as i64 + dy);
                    if px >= 0 && py >= 0 && px < w as i64 && py < h as i64 {
                        sum += ao[py as usize * w + px as usize];
                        cnt += 1.0;
                    }
                }
            }
            blurred[y * w + x] = sum / cnt;
        }
    }
    blurred
}

// -------------------------------------------------------------- denoiser

/// Denoise gambar hasil path tracer: filter wavelet à-trous
/// edge-aware 5 iterasi (jarak sampel 1, 2, 4, 8, 16 piksel, kernel
/// B3-spline 5x5). Tiap tetangga dibobot kernel spasial dikali bobot
/// warna `exp(-|Δwarna|²/(2σ²))`, jadi area rata diratakan kuat
/// sedangkan tepi tajam (beda warna besar) hampir tidak dilewati
/// blur. `strength` menskalakan σ warna: 1.0 normal, <1 lebih
/// lembut, >1 lebih agresif; `strength <= 0` mengembalikan salinan
/// apa adanya. Tanpa buffer varians/normal/albedo (denoiser
/// image-space murni), jadi tekstur halus berkontras rendah bisa
/// ikut terhaluskan pada strength besar — jujur, bukan OIDN.
pub fn denoise(img: &Image, strength: f64) -> Image {
    if !strength.is_finite() || strength <= 0.0
        || img.width == 0 || img.height == 0
        || img.pixels.len() < img.width * img.height {
        return img.clone();
    }
    let (w, h) = (img.width, img.height);
    // Sanitasi: nilai tak hingga/NaN tidak boleh menyebar ke tetangga.
    let mut cur: Vec<[f64; 3]> = img.pixels[..w * h].iter()
        .map(|p| [if p[0].is_finite() { p[0] } else { 0.0 },
                  if p[1].is_finite() { p[1] } else { 0.0 },
                  if p[2].is_finite() { p[2] } else { 0.0 }])
        .collect();
    // Sigma kecil + bobot terhadap gambar ASLI (joint bilateral):
    // sigma besar terhadap warna scene (~0,1-0,5) mengaburkan
    // seluruh gambar, terbukti di render contoh perbaikan.
    let sigma = 0.08 * strength.clamp(0.05, 4.0);
    // Guide = gambar asli diburamkan ringan 3x3: bobot tepi dari
    // guide (bukan hasil iterasi) menjaga tepi, tapi noise guide
    // sendiri tidak menghalangi penghalusan.
    let guide: Vec<[f64; 3]> = (0..w * h).map(|idx| {
        let (x, y) = ((idx % w) as i64, (idx / w) as i64);
        let mut acc = [0.0; 3];
        let mut n = 0.0;
        for dy in -1..=1i64 {
            for dx in -1..=1i64 {
                let sx = (x + dx).clamp(0, w as i64 - 1) as usize;
                let sy = (y + dy).clamp(0, h as i64 - 1) as usize;
                let q = cur[sy * w + sx];
                for k in 0..3 { acc[k] += q[k]; }
                n += 1.0;
            }
        }
        [acc[0] / n, acc[1] / n, acc[2] / n]
    }).collect();
    let inv_2sigma2 = 1.0 / (2.0 * sigma * sigma);
    // Kernel B3-spline 1D; 2D = hasil kali luarnya.
    const K: [f64; 5] = [1.0 / 16.0, 1.0 / 4.0, 3.0 / 8.0,
                         1.0 / 4.0, 1.0 / 16.0];
    for iter in 0..4 {
        let step = 1i64 << iter;
        let src = cur.clone();
        for y in 0..h as i64 {
            for x in 0..w as i64 {
                let center = guide[y as usize * w + x as usize];
                let mut acc = [0.0; 3];
                let mut wsum = 0.0;
                for (ky, &wy) in K.iter().enumerate() {
                    let sy = (y + (ky as i64 - 2) * step)
                        .clamp(0, h as i64 - 1) as usize;
                    for (kx, &wx) in K.iter().enumerate() {
                        let sx = (x + (kx as i64 - 2) * step)
                            .clamp(0, w as i64 - 1) as usize;
                        let q = src[sy * w + sx];
                        let g = guide[sy * w + sx];
                        // Beda warna terhadap guide asli, bukan hasil
                        // iterasi sebelumnya (tepi tidak ikut melunak).
                        let d2 = ((center[0] - g[0]).powi(2)
                            + (center[1] - g[1]).powi(2)
                            + (center[2] - g[2]).powi(2)) / 3.0;
                        let weight = wx * wy * (-d2 * inv_2sigma2).exp();
                        for k in 0..3 { acc[k] += q[k] * weight; }
                        wsum += weight;
                    }
                }
                // wsum > 0 selalu: piksel tengah berbobot kernel > 0.
                cur[y as usize * w + x as usize] =
                    [acc[0] / wsum, acc[1] / wsum, acc[2] / wsum];
            }
        }
    }
    let mut out = Image { width: w, height: h, pixels: cur,
                          alpha: vec![1.0; w * h] };
    if img.alpha.len() == w * h { out.alpha = img.alpha.clone(); }
    out
}

// ----------------------------------------------------------- path tracer

fn tangent_frame(n: V3) -> (V3, V3) {
    let t = norm(if n[0].abs() < 0.9 { cross([1.0, 0.0, 0.0], n) }
                 else { cross([0.0, 1.0, 0.0], n) });
    (t, cross(n, t))
}

fn cosine_hemisphere(n: V3, rng: &mut Rng) -> V3 {
    let (r1, r2) = (rng.f64(), rng.f64());
    let phi = 2.0 * PI * r1;
    let (x, y) = (phi.cos() * r2.sqrt(), phi.sin() * r2.sqrt());
    let z = (1.0 - r2).max(0.0).sqrt();
    let (t, b) = tangent_frame(n);
    norm(add(add(scale(t, x), scale(b, y)), scale(n, z)))
}

fn ggx_sample_h(n: V3, alpha: f64, rng: &mut Rng) -> V3 {
    let (r1, r2) = (rng.f64(), rng.f64());
    let phi = 2.0 * PI * r1;
    let cos_t = ((1.0 - r2) / (1.0 + (alpha * alpha - 1.0) * r2)).sqrt();
    let sin_t = (1.0 - cos_t * cos_t).max(0.0).sqrt();
    let (t, b) = tangent_frame(n);
    norm(add(add(scale(t, phi.cos() * sin_t),
                 scale(b, phi.sin() * sin_t)), scale(n, cos_t)))
}

/// Satu photon caustics yang terdeposit di permukaan diffuse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CausticPhoton {
    pub position: V3,
    /// Daya photon RGB (sudah ternormalisasi per jumlah sinar).
    pub power: [f64; 3],
    /// Jumlah pantulan specular (refleksi logam/dielektrik atau
    /// refraksi kaca) sebelum deposit ini: 1 = specular->diffuse
    /// lama, 2 = specular->specular->diffuse atau
    /// specular->diffuse->specular->diffuse.
    pub specular_bounces: usize,
    /// True bila jalur melewati permukaan diffuse di antara dua
    /// specular (specular->diffuse->specular->diffuse).
    pub via_diffuse: bool,
}

/// Bangun photon caustics scene (perbaikan4): `n_rays` sinar per
/// lampu, maksimum `max_specular_bounces` pantulan specular
/// sebelum deposit diffuse (di-clamp 0..=4; 0 = kosong).
/// Deterministik (seed tetap). Dipakai `render_pathtrace` dan
/// terbuka untuk inspeksi/tes.
pub fn build_caustic_photon_map(scene: &Scene, n_rays: usize,
                                max_specular_bounces: usize)
    -> Vec<CausticPhoton> {
    let tris = scene_triangles(scene);
    let bvh = Bvh::build(&tris);
    build_caustic_photons(scene, &tris, &bvh, n_rays,
                          max_specular_bounces)
}

/// Photon caustics: sinar lampu ditelusuri melewati sampai
/// `max_spec` pantulan specular (refleksi cermin logam /
/// dielektrik licin, refraksi kaca IOR 1.5 untuk dielektrik
/// licin non-logam) dan deposit di permukaan diffuse yang
/// dicapai tepat setelah specular. Jalur yang didukung antara
/// lain specular->diffuse (lama), specular->specular->diffuse,
/// dan specular->diffuse->specular->diffuse: setelah deposit,
/// photon lanjut memantul diffuse (kosinus, daya x albedo)
/// selama masih boleh mencapai specular berikutnya. Hit pertama
/// wajib specular (caustics murni; diffuse->... ditangani path
/// tracer) dan daya tiap pantulan diatenuasi faktor <= 1 per
/// kanal, jadi total daya terdeposit terbatas. Gather radius
/// adaptif + kernel kerucut via `perbaikan3::PhotonGrid`.
/// Bukan photon mapping penuh: gather tidak di-MIS-kan terhadap
/// sampling BRDF, jadi jalur specular->diffuse yang juga
/// ditemukan path tracer bisa terhitung sebagian dua kali
/// (sama seperti perilaku lama; bobot photon kecil).
fn build_caustic_photons(scene: &Scene, tris: &[Tri], bvh: &Bvh,
                         n_rays: usize, max_spec: usize)
    -> Vec<CausticPhoton> {
    let mut photons = Vec::new();
    let max_spec = max_spec.min(4);
    if max_spec == 0 || scene.lights.is_empty() || tris.is_empty() {
        return photons;
    }
    // BBox scene untuk sebaran sinar sun.
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for t in tris { for v in &t.v { for k in 0..3 {
        lo[k] = lo[k].min(v[k]); hi[k] = hi[k].max(v[k]);
    } } }
    let center = scale(add(lo, hi), 0.5);
    let radius = (len(sub(hi, lo)) * 0.6).max(1.0);
    let mut rng = Rng::seeded(424242);
    let n_rays = n_rays.clamp(1, 200_000);
    // Batas vertex per photon: specular dan diffuse bergantian.
    let max_vertices = 2 * max_spec + 1;
    for light in &scene.lights {
        for _ in 0..n_rays {
            let (mut o, mut d, power0) = match light.kind {
                LightKind::Sun => {
                    let dir = norm(light.direction);
                    let (t, b) = tangent_frame(dir);
                    let (a, r) = (rng.f64() * 2.0 * PI,
                                  radius * rng.f64().sqrt());
                    let off = add(scale(t, a.cos() * r),
                                  scale(b, a.sin() * r));
                    (add(sub(center, scale(dir, radius * 2.0)), off), dir,
                     scale(light.color, light.energy))
                }
                _ => {
                    // Arah acak bola (spot dipersempit kasar oleh
                    // penolakan di luar kerucut).
                    let z = rng.f64() * 2.0 - 1.0;
                    let a = rng.f64() * 2.0 * PI;
                    let s = (1.0 - z * z).max(0.0).sqrt();
                    let dir = [s * a.cos(), s * a.sin(), z];
                    if light.kind == LightKind::Spot
                        && dot(dir, light.direction)
                           < light.angle_deg.to_radians().cos() {
                        continue;
                    }
                    (light.position, dir,
                     scale(light.color, light.energy / 30.0))
                }
            };
            let mut power = power0;
            let mut spec_count = 0usize;
            let mut prev_specular = false;
            let mut via_diffuse = false;
            let mut diffuse_seen = false;
            for vertex in 0..max_vertices {
                let Some(hit) = bvh_intersect(bvh, tris, o, d,
                                              f64::INFINITY)
                    else { break };
                let tri = &tris[hit.tri];
                let obj = &scene.objects[tri.obj];
                let specular = obj.metallic > 0.5
                    || obj.roughness < 0.25;
                if vertex == 0 && !specular { break; }
                let w0 = 1.0 - hit.u - hit.v;
                let p = add(add(scale(tri.v[0], w0),
                                scale(tri.v[1], hit.u)),
                            scale(tri.v[2], hit.v));
                let mut n = norm(add(add(scale(tri.n[0], w0),
                                         scale(tri.n[1], hit.u)),
                                     scale(tri.n[2], hit.v)));
                if len(n) < 1e-9 { n = tri.face_n; }
                // Normal geometris menentukan masuk/keluar kaca.
                let entering = dot(d, tri.face_n) < 0.0;
                if dot(n, d) > 0.0 { n = scale(n, -1.0); }
                if specular {
                    if spec_count >= max_spec { break; }
                    spec_count += 1;
                    if diffuse_seen { via_diffuse = true; }
                    // Atenuasi <= 1 per kanal: logam ditint warna
                    // dasarnya, dielektrik licin (kaca) hampir
                    // bening dengan sedikit tint.
                    let glass = obj.metallic <= 0.5;
                    for k in 0..3 {
                        let tint = if glass {
                            0.92 + 0.08 * obj.color[k].clamp(0.0, 1.0)
                        } else { obj.color[k].clamp(0.0, 1.0) };
                        power[k] *= tint;
                    }
                    let cos_i = (-dot(d, n)).clamp(0.0, 1.0);
                    let reflect = norm(sub(d,
                        scale(n, 2.0 * dot(d, n))));
                    d = if glass {
                        // Fresnel Schlick F0=0.04: pilih refleksi
                        // vs refraksi IOR 1.5 secara stokastik,
                        // daya tidak diubah (probabilitas = F).
                        let f = 0.04 + 0.96 * (1.0 - cos_i).powi(5);
                        let eta = if entering { 1.0 / 1.5 }
                                  else { 1.5 };
                        let sin2_t = eta * eta
                            * (1.0 - cos_i * cos_i);
                        if rng.f64() < f || sin2_t >= 1.0 {
                            reflect
                        } else {
                            norm(add(scale(d, eta),
                                scale(n, eta * cos_i
                                    - (1.0 - sin2_t).sqrt())))
                        }
                    } else { reflect };
                    o = add(p, scale(d, 1e-4));
                    prev_specular = true;
                } else {
                    // Diffuse: deposit hanya tepat setelah
                    // specular (S->D, S->S->D, S->D->S->D).
                    if prev_specular && spec_count >= 1 {
                        photons.push(CausticPhoton {
                            position: p,
                            power: scale(power,
                                         3.0 / n_rays as f64),
                            specular_bounces: spec_count,
                            via_diffuse,
                        });
                    }
                    diffuse_seen = true;
                    prev_specular = false;
                    // Lanjut hanya bila masih bisa mencapai
                    // specular berikutnya (jalur S->D->S->D);
                    // selain itu photon berhenti di deposit.
                    if spec_count >= max_spec { break; }
                    for k in 0..3 {
                        power[k] *= obj.color[k].clamp(0.0, 1.0)
                            * (1.0 - obj.metallic.clamp(0.0, 1.0));
                    }
                    if power.iter().all(|&x| x.abs() < 1e-12) {
                        break;
                    }
                    d = cosine_hemisphere(n, &mut rng);
                    o = add(p, scale(n, 1e-4));
                }
            }
        }
    }
    photons
}

/// Segitiga beremisi yang disampling NEE sebagai area light
/// (perbaikan4 MIS). `pick` = probabilitas memilih segitiga ini,
/// sebanding luas x luminansi emisi.
struct EmissiveTri {
    tri: usize,
    area: f64,
    emission: [f64; 3],
    pick: f64,
}

fn build_emissive_lights(scene: &Scene, tris: &[Tri])
    -> Vec<EmissiveTri> {
    let mut out: Vec<EmissiveTri> = Vec::new();
    let mut total = 0.0;
    for (i, t) in tris.iter().enumerate() {
        let e = scene.objects[t.obj].emission;
        let lum = 0.2126 * e[0] + 0.7152 * e[1] + 0.0722 * e[2];
        if lum <= 0.0 { continue; }
        let area = 0.5 * len(cross(sub(t.v[1], t.v[0]),
                                   sub(t.v[2], t.v[0])));
        if area <= 0.0 { continue; }
        total += area * lum;
        out.push(EmissiveTri { tri: i, area, emission: e,
                               pick: area * lum });
    }
    if total > 0.0 {
        for e in &mut out { e.pick /= total; }
    }
    out
}

/// Random walk SSS: sinar masuk material di titik `p` (normal
/// `n` menghadap sinar datang `d`), berjalan acak di dalam objek
/// `obj_idx` dengan langkah eksponensial mean-free-path rata-rata
/// kanal dan hamburan condong ke depan (g~0.3), sampai keluar
/// permukaan objek yang sama. Mengembalikan (titik keluar,
/// normal keluar, atenuasi per kanal Beer-Lambert sepanjang
/// jarak tempuh total, dikali warna hamburan). None = terserap
/// (terlalu tebal / menabrak objek lain / langkah habis) —
/// perilaku fisik material tebal dengan mfp kecil.
fn sss_random_walk(scene: &Scene, tris: &[Tri], bvh: &Bvh,
                   obj_idx: usize, p: V3, n: V3, d: V3,
                   rng: &mut Rng)
    -> Option<(V3, V3, [f64; 3])> {
    let obj = &scene.objects[obj_idx];
    let mfp = crate::dof_sss::sss_mfp(obj);
    let mfp_mean = (mfp[0] + mfp[1] + mfp[2]) / 3.0;
    // Masuk: lanjutkan arah datang dibiaskan kasar ke dalam.
    let mut dir = norm(add(scale(d, 0.7), scale(n, -0.3)));
    if dot(dir, n) >= 0.0 { dir = scale(n, -1.0); }
    let mut pos = add(p, scale(n, -1e-3));
    let mut traveled = 0.0;
    let max_dist = (mfp_mean * 24.0).max(0.5);
    for _ in 0..64 {
        let u = rng.f64().clamp(1e-9, 1.0 - 1e-9);
        let step = -((1.0 - u).ln()) * mfp_mean;
        match bvh_intersect(bvh, tris, pos, dir, f64::INFINITY) {
            Some(hit) if hit.t <= step => {
                let tri = &tris[hit.tri];
                if tri.obj != obj_idx { return None; }
                traveled += hit.t;
                let w0 = 1.0 - hit.u - hit.v;
                let exit = add(add(scale(tri.v[0], w0),
                                   scale(tri.v[1], hit.u)),
                               scale(tri.v[2], hit.v));
                let mut en = norm(add(add(scale(tri.n[0], w0),
                                          scale(tri.n[1], hit.u)),
                                      scale(tri.n[2], hit.v)));
                if dot(en, dir) < 0.0 { en = scale(en, -1.0); }
                let att = [0, 1, 2].map(|k| {
                    obj.sss_color[k] * (-traveled / mfp[k]).exp()
                });
                return Some((exit, en, att));
            }
            _ => {
                pos = add(pos, scale(dir, step));
                traveled += step;
                if traveled > max_dist { return None; }
                // Hamburan isotropik condong ke depan.
                let z = rng.f64() * 2.0 - 1.0;
                let phi = 2.0 * PI * rng.f64();
                let r = (1.0 - z * z).max(0.0).sqrt();
                let iso = [r * phi.cos(), r * phi.sin(), z];
                dir = norm(add(scale(dir, 0.3), scale(iso, 0.7)));
            }
        }
    }
    None
}

fn trace_path(scene: &Scene, tris: &[Tri], bvh: &Bvh, origin: V3,
              dir: V3, bounces: usize, rng: &mut Rng,
              photons: &crate::perbaikan3::PhotonGrid,
              noise_scale: f64, noise_amp: f64,
              emissive: &[EmissiveTri], mis: bool)
    -> ([f64; 3], f64, [f64; 3], V3, f64) {
    let mut radiance = [0.0; 3];
    let mut throughput = [1.0; 3];
    let mut alpha: f64 = 0.0;
    // AOV hit pertama untuk denoise berbasis albedo+normal.
    let mut aov_albedo = background_color(scene, dir);
    let mut aov_normal = [0.0; 3];
    // Jarak hit pertama untuk kabut jarak (INFINITY = latar).
    let mut first_dist = f64::INFINITY;
    let (mut o, mut d) = (origin, dir);
    // MIS: pdf BRDF arah yang membawa sinar ke hit saat ini dan
    // vertex asalnya (None = sinar kamera, emisi berbobot 1).
    let mut prev_brdf_pdf: Option<f64> = None;
    let mut prev_point: Option<V3> = None;
    for bounce in 0..=bounces {
        let hit_opt = bvh_intersect_alpha(scene, bvh, tris, o, d,
                                          f64::INFINITY);
        // Volumetrik (heterogen bila noise_amp > 0): atenuasi +
        // inscatter sepanjang segmen di dalam kotak volume
        // sampai hit/keluar.
        if let Some((a, b)) = volume_segment(scene, o, d) {
            let t_end = hit_opt.as_ref().map(|h| h.t).unwrap_or(b);
            let seg = (b.min(t_end) - a).max(0.0);
            if seg > 0.0 {
                let tr = crate::perbaikan3::volume_transmittance(
                    scene.volume_density, o, d, a, b.min(t_end),
                    noise_scale, noise_amp);
                let insc = volume_inscatter(scene);
                for k in 0..3 {
                    radiance[k] += throughput[k] * insc[k] * (1.0 - tr);
                    throughput[k] *= tr;
                }
                if bounce == 0 { alpha = alpha.max(1.0 - tr); }
            }
        }
        let hit = match hit_opt {
            Some(h) => h,
            None => {
                let bg = background_color(scene, d);
                for k in 0..3 { radiance[k] += throughput[k] * bg[k]; }
                break;
            }
        };
        if bounce == 0 { alpha = 1.0; first_dist = hit.t; }
        let tri = &tris[hit.tri];
        let obj = &scene.objects[tri.obj];
        let w0 = 1.0 - hit.u - hit.v;
        let p = add(add(scale(tri.v[0], w0), scale(tri.v[1], hit.u)),
                    scale(tri.v[2], hit.v));
        let mut n = norm(add(add(scale(tri.n[0], w0),
                                 scale(tri.n[1], hit.u)),
                             scale(tri.n[2], hit.v)));
        if dot(n, d) > 0.0 { n = scale(n, -1.0); }
        let uv = tri.uv.map(|u| [u[0][0] * w0 + u[1][0] * hit.u
                                  + u[2][0] * hit.v,
                                  u[0][1] * w0 + u[1][1] * hit.u
                                  + u[2][1] * hit.v]);
        let vcol = tri.vcol.map(|c| {
            let mut acc = [0.0; 3];
            for k in 0..3 {
                acc[k] = c[0][k] * w0 + c[1][k] * hit.u + c[2][k] * hit.v;
            }
            acc
        });
        let (base, roughness, metallic, emission, n) = surface_of(
            obj, uv, p, n, scale(d, -1.0), vcol, tri.fcol);
        if bounce == 0 {
            aov_albedo = base;
            aov_normal = n;
        }
        // Unlit: warna rata persis gambar asli, sinar berhenti.
        if obj.unlit {
            let c = unlit_linear(base);
            for k in 0..3 { radiance[k] += throughput[k] * c[k]; }
            break;
        }
        // Emisi permukaan: bila arah ke sini disampling BRDF dan
        // segitiga ini juga disampling NEE, bobot MIS power
        // heuristic mencegah double-count dengan NEE di vertex
        // sebelumnya. Sinar kamera / MIS mati: bobot 1.
        let emission_w = if mis {
            match (prev_brdf_pdf, prev_point) {
                (Some(pdf_brdf), Some(pp)) => {
                    match emissive.iter()
                        .find(|e| e.tri == hit.tri) {
                        Some(e) => {
                            let dist = len(sub(p, pp));
                            let cos_l = dot(scale(d, -1.0),
                                            tri.face_n).abs();
                            mis_power_heuristic(pdf_brdf,
                                area_light_pdf(e.pick, e.area,
                                               dist, cos_l))
                        }
                        // Emisi hanya dari shader graph: tidak
                        // disampling NEE, bobot penuh.
                        None => 1.0,
                    }
                }
                _ => 1.0,
            }
        } else { 1.0 };
        for k in 0..3 {
            radiance[k] += throughput[k] * emission[k] * emission_w;
        }
        // Gather caustics radius adaptif di permukaan diffuse.
        if metallic < 0.5 && !photons.is_empty() {
            let dens = photons.gather(p);
            for k in 0..3 {
                radiance[k] += throughput[k] * base[k] * dens[k];
            }
        }
        if bounce == bounces { break; }
        let view_dir = scale(d, -1.0);
        // Ketebalan SSS untuk translucency NEE (sekali per hit).
        let sss_thickness = if obj.sss_strength > 0.0
            && metallic < 0.5 {
            bvh_intersect(bvh, tris, add(p, scale(n, -1e-3)),
                          scale(n, -1.0), f64::INFINITY)
                .map(|hit| hit.t).unwrap_or(f64::INFINITY)
        } else { f64::INFINITY };
        // Next-event estimation: sambung langsung ke tiap lampu.
        for light in &scene.lights {
            if let Some((l, rad, dist)) = light_radiance(light, p) {
                // Translucency SSS: cahaya belakang menembus
                // material; tanpa shadow ray (ketebalan sendiri
                // yang mengatenuasi, okluder lain diabaikan).
                if obj.sss_strength > 0.0 && metallic < 0.5 {
                    let sss = crate::dof_sss::sss_direct(
                        obj, base, n, l, sss_thickness);
                    for k in 0..3 {
                        radiance[k] += throughput[k] * sss[k] * rad[k];
                    }
                }
                let ndl = dot(n, l);
                if ndl <= 0.0 { continue; }
                let shadow_o = add(p, scale(n, 1e-4));
                if bvh_any_hit_alpha(scene, bvh, tris, shadow_o, l,
                               if dist.is_finite() { dist - 1e-4 }
                               else { f64::INFINITY }) {
                    continue;
                }
                let f = brdf(base, roughness, metallic, n, l,
                             view_dir);
                // Lampu point/sun/spot = delta: pdf NEE tak
                // hingga, bobot MIS-nya 1 dan sampling BRDF
                // tidak pernah mengenai lampu itu (pdf kontribusi
                // BRDF untuk lampu delta = 0), jadi tidak ada
                // double-count. Dihitung eksplisit via helper.
                let w = if mis {
                    mis_power_heuristic(f64::INFINITY,
                        brdf_pdf(roughness, metallic, n, l, view_dir))
                } else { 1.0 };
                for k in 0..3 {
                    radiance[k] += throughput[k] * f[k] * rad[k]
                        * ndl * w;
                }
            }
        }
        // NEE area light beremisi (perbaikan4 MIS): satu segitiga
        // beremisi disampling sebanding luas x luminansi, titik
        // seragam di segitiga, kontribusi dibobot power
        // heuristic melawan pdf BRDF arah yang sama. Pasangannya
        // adalah bobot emisi di hit berikutnya (di atas).
        if mis && !emissive.is_empty() {
            let mut pick_r = rng.f64();
            let mut chosen = &emissive[emissive.len() - 1];
            for e in emissive {
                if pick_r < e.pick { chosen = e; break; }
                pick_r -= e.pick;
            }
            let etri = &tris[chosen.tri];
            let (r1, r2) = (rng.f64(), rng.f64());
            let (su, sv) = (r1.sqrt(), r2);
            let (b0, b1, b2) = (1.0 - su, su * (1.0 - sv), su * sv);
            let lp = add(add(scale(etri.v[0], b0),
                             scale(etri.v[1], b1)),
                         scale(etri.v[2], b2));
            let to = sub(lp, p);
            let dist = len(to);
            if dist > 1e-6 {
                let l = scale(to, 1.0 / dist);
                let ndl = dot(n, l);
                let cos_l = dot(scale(l, -1.0), etri.face_n).abs();
                let pdf_light = area_light_pdf(chosen.pick,
                                               chosen.area, dist,
                                               cos_l);
                // Epsilon tmax harus melebihi geseran titik
                // potong bidang panel akibat offset origin
                // n*1e-4, yaitu 1e-4/ndl; kalau tidak panel
                // mengoklusi titik sampelnya sendiri.
                let tmax = dist - 2.0e-4 / ndl.max(0.01);
                if ndl > 0.0 && pdf_light > 0.0 && tmax > 0.0
                    && !bvh_any_hit_alpha(scene, bvh, tris,
                                    add(p, scale(n, 1e-4)), l,
                                    tmax) {
                    let f = brdf(base, roughness, metallic, n, l,
                                 view_dir);
                    let w = mis_power_heuristic(pdf_light,
                        brdf_pdf(roughness, metallic, n, l,
                                 view_dir));
                    for k in 0..3 {
                        radiance[k] += throughput[k] * f[k]
                            * chosen.emission[k] * ndl * w
                            / pdf_light;
                    }
                }
            }
        }
        // Russian roulette setelah pantulan ke-3.
        if bounce >= 3 {
            let q = throughput.iter().cloned().fold(0.0f64, f64::max)
                .clamp(0.05, 0.95);
            if rng.f64() > q { break; }
            for k in 0..3 { throughput[k] /= q; }
        }
        // Pilih lobus specular vs diffuse.
        let alpha = roughness.clamp(0.03, 1.0).powi(2);
        let p_spec = specular_lobe_prob(roughness, metallic);
        if rng.f64() < p_spec {
            let h = ggx_sample_h(n, alpha, rng);
            let vdh = dot(view_dir, h);
            if vdh <= 0.0 { break; }
            let l = norm(sub(scale(h, 2.0 * vdh), view_dir));
            let ndl = dot(n, l);
            let ndv = dot(n, view_dir);
            let ndh = dot(n, h);
            if ndl <= 0.0 || ndv <= 0.0 || ndh <= 0.0 { break; }
            let f0 = [0.04 + (base[0] - 0.04) * metallic,
                      0.04 + (base[1] - 0.04) * metallic,
                      0.04 + (base[2] - 0.04) * metallic];
            let f = fresnel_schlick(vdh, f0);
            let g = smith_g1(ndl, alpha) * smith_g1(ndv, alpha);
            let weight = g * vdh / (ndv * ndh) / p_spec;
            for k in 0..3 { throughput[k] *= f[k] * weight; }
            d = l;
        } else {
            d = cosine_hemisphere(n, rng);
            // Diffuse hanya dari fraksi (1-F) yang tidak
            // dipantulkan specular (konsisten dengan brdf()):
            // lantai licin di sudut miring jadi cermin, bukan
            // diffuse penuh + pantulan tenggelam.
            let f0 = [0.04 + (base[0] - 0.04) * metallic,
                      0.04 + (base[1] - 0.04) * metallic,
                      0.04 + (base[2] - 0.04) * metallic];
            let fres = fresnel_schlick(
                dot(n, view_dir).clamp(0.0, 1.0), f0);
            // SSS: sebagian lobus diffuse masuk material dan
            // random-walk keluar di titik lain (cahaya berpindah
            // tempat di dalam material). Di titik keluar, NEE
            // lampu delta dievaluasi (di sanalah cahaya belakang
            // masuk), lalu sinar lanjut diffuse dari titik keluar.
            let p_sss = obj.sss_strength.clamp(0.0, 1.0)
                * (1.0 - metallic);
            if p_sss > 0.0 && rng.f64() < p_sss {
                match sss_random_walk(scene, tris, bvh, tri.obj,
                                      p, n, d, rng) {
                    Some((exit, en, att)) => {
                        // Bobot sebesar lobus diffuse (bukan
                        // dibagi p_sss): ekspektasi campurannya
                        // sebanding strength, tanpa firefly saat
                        // strength kecil.
                        for k in 0..3 {
                            throughput[k] *= base[k] * att[k]
                                * (1.0 - fres[k]) / (1.0 - p_spec);
                        }
                        for light in &scene.lights {
                            if let Some((l, rad, dist)) =
                                light_radiance(light, exit) {
                                let ndl = dot(en, l);
                                if ndl <= 0.0 { continue; }
                                let so = add(exit, scale(en, 1e-4));
                                if bvh_any_hit_alpha(scene, bvh, tris, so, l,
                                    if dist.is_finite() {
                                        dist - 1e-4
                                    } else { f64::INFINITY }) {
                                    continue;
                                }
                                for k in 0..3 {
                                    radiance[k] += throughput[k]
                                        * rad[k] * ndl / PI;
                                }
                            }
                        }
                        d = cosine_hemisphere(en, rng);
                        prev_brdf_pdf = Some(brdf_pdf(
                            roughness, metallic, en, d, view_dir));
                        prev_point = Some(exit);
                        o = add(exit, scale(en, 1e-4));
                        continue;
                    }
                    // Terserap di dalam material.
                    None => break,
                }
            }
            for k in 0..3 {
                throughput[k] *= base[k] * (1.0 - metallic)
                    * (1.0 - fres[k]) / (1.0 - p_spec);
            }
        }
        prev_brdf_pdf = Some(brdf_pdf(roughness, metallic, n, d,
                                      view_dir));
        prev_point = Some(p);
        o = add(p, scale(n, 1e-4));
    }
    (radiance, alpha, aov_albedo, aov_normal, first_dist)
}

/// Path tracer Monte Carlo CPU (fondasi Cycles-like): BVH, NEE ke
/// lampu, BRDF GGX, multi-thread per baris. Sampel & pantulan dari
/// settings; bila denoise diminta (`settings.denoise` atau
/// `settings.denoise_aov`) hasil akhir dilewatkan denoise
/// berbasis AOV albedo+normal (`perbaikan3::denoise_aov`) —
/// perilaku default supaya tepi checker/tekstur tidak kabur;
/// denoiser image-space [`denoise`] hanya fallback AOV.
/// Volumetrik heterogen via `volume_noise_scale/amp`, caustics
/// photon `caustic_photons` per lampu radius adaptif sampai
/// `caustic_bounces` pantulan specular. MIS NEE vs BRDF
/// (power heuristic) aktif bila `settings.mis`: lampu
/// point/sun/spot delta berbobot 1, permukaan beremisi
/// disampling NEE sebagai area light dan dibobot dua arah.
/// Deterministik untuk seed yang sama.
pub fn render_pathtrace(scene: &Scene, settings: &RenderSettings) -> Image {
    let (w, h) = (settings.width.max(1), settings.height.max(1));
    let cam = scene.camera.clone();
    let basis = camera_basis(&cam);
    let tan_v = (cam.fov_deg.to_radians() / 2.0).tan();
    let tan_h = tan_v * (w as f64 / h as f64);
    let tris = scene_triangles(scene);
    let bvh = Bvh::build(&tris);
    let photons = crate::perbaikan3::PhotonGrid::new(
        build_caustic_photons(scene, &tris, &bvh,
                              settings.caustic_photons,
                              settings.caustic_bounces)
            .iter().map(|ph| (ph.position, ph.power)).collect());
    let emissive = build_emissive_lights(scene, &tris);
    let samples = settings.samples.max(1);
    let mut img = Image::new(w, h, [0.0; 3]);

    let threads = std::thread::available_parallelism()
        .map(|n| n.get()).unwrap_or(1).min(h).max(1);
    // Work-stealing per baris: baris bawah (lantai, banyak pantulan)
    // jauh lebih berat dari baris langit.
    let next_row = std::sync::atomic::AtomicUsize::new(0);
    type RowPx = ([f64; 3], f64, [f64; 3], V3);
    let rows: Vec<std::sync::Mutex<Vec<RowPx>>> =
        (0..h).map(|_| std::sync::Mutex::new(
            vec![([0.0; 3], 0.0, [0.0; 3], [0.0; 3]); w])).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let (scene, tris, bvh, cam, basis, next_row, rows, photons,
                 emissive) =
                (scene, &tris, &bvh, &cam, &basis, &next_row, &rows,
                 &photons, &emissive);
            scope.spawn(move || loop {
                let y = next_row.fetch_add(1,
                    std::sync::atomic::Ordering::Relaxed);
                if y >= h { break; }
                let mut row: Vec<RowPx> =
                    vec![([0.0; 3], 0.0, [0.0; 3], [0.0; 3]); w];
                for (x, px) in row.iter_mut().enumerate() {
                    let mut acc = [0.0; 3];
                    let mut acc_a = 0.0;
                    let mut acc_alb = [0.0; 3];
                    let mut acc_nor = [0.0; 3];
                    for s in 0..samples {
                        let seed = settings.seed
                            ^ ((y as u64) << 32) ^ ((x as u64) << 8)
                            ^ (s as u64).wrapping_mul(0x2545F491);
                        let mut rng = Rng::seeded(seed);
                        let jx = rng.f64() - 0.5;
                        let jy = rng.f64() - 0.5;
                        let ndc_x = 2.0 * (x as f64 + 0.5 + jx)
                            / w as f64 - 1.0;
                        let ndc_y = 1.0 - 2.0 * (y as f64 + 0.5 + jy)
                            / h as f64;
                        let dir = norm(add(add(basis.fwd,
                            scale(basis.right, ndc_x * tan_h)),
                            scale(basis.up, ndc_y * tan_v)));
                        // Depth of field thin-lens: titik lensa
                        // disample di cakram bukaan, sinar diarahkan
                        // ke titik bidang fokus yang sama — objek
                        // di fokus tetap tajam, di luar fokus blur
                        // alami (bokeh mengikuti bentuk cakram).
                        let (origin, dir) = if cam.aperture > 0.0 {
                            let focus = cam.focus_distance_eff();
                            let r = cam.aperture * rng.f64().sqrt();
                            let th = 2.0 * PI * rng.f64();
                            let lens = add(cam.position, add(
                                scale(basis.right, r * th.cos()),
                                scale(basis.up, r * th.sin())));
                            let t = focus / dot(dir, basis.fwd)
                                .max(1e-6);
                            let focal = add(cam.position,
                                            scale(dir, t));
                            (lens, norm(sub(focal, lens)))
                        } else {
                            (cam.position, dir)
                        };
                        let (c, ca, alb, nor, dist) = trace_path(
                            scene, tris, bvh, origin, dir,
                            settings.bounces, &mut rng, photons,
                            settings.volume_noise_scale,
                            settings.volume_noise_amp,
                            emissive, settings.mis);
                        acc_a += ca;
                        for k in 0..3 {
                            acc_alb[k] += alb[k];
                            acc_nor[k] += nor[k];
                        }
                        // Kabut jarak per sampel dari jarak
                        // hit pertama.
                        let c = apply_fog(scene, c, dist);
                        // Clamp firefly: satu sampel ekstrem tidak
                        // boleh mendominasi piksel.
                        for k in 0..3 { acc[k] += c[k].clamp(0.0, 8.0); }
                    }
                    let inv = 1.0 / samples as f64;
                    *px = ([acc[0] * inv, acc[1] * inv, acc[2] * inv],
                           acc_a * inv,
                           [acc_alb[0] * inv, acc_alb[1] * inv,
                            acc_alb[2] * inv],
                           norm([acc_nor[0], acc_nor[1], acc_nor[2]]));
                }
                *rows[y].lock().unwrap() = row;
            });
        }
    });
    let mut albedo = vec![[0.0; 3]; w * h];
    let mut normal = vec![[0.0; 3]; w * h];
    for (y, row) in rows.into_iter().enumerate() {
        for (x, (px, a, alb, nor)) in
            row.into_inner().unwrap().into_iter().enumerate() {
            img.pixels[y * w + x] = px;
            img.alpha[y * w + x] = a;
            albedo[y * w + x] = alb;
            normal[y * w + x] = nor;
        }
    }
    // Denoise diminta (denoise ATAU denoise_aov) -> jalur AOV
    // albedo+normal sebagai perilaku default: buffer AOV hit
    // pertama selalu tersedia di sini, dan denoiser image-space
    // lama mengaburkan pola checker berkontras sedang (guide
    // warnanya ikut terblur). denoise_aov sendiri jatuh kembali
    // ke image-space bila buffer tidak cocok.
    if settings.denoise || settings.denoise_aov {
        img = crate::perbaikan3::denoise_aov(
            &img, &albedo, &normal, settings.denoise_strength);
    }
    img
}

// ------------------------------------------------- trait renderer & GPU

/// Antarmuka renderer bersama (raster / path tracer / GPU nanti).
pub trait Renderer {
    fn render(&self, scene: &Scene, settings: &RenderSettings)
        -> Result<Image, String>;
}

pub struct RasterRenderer;
impl Renderer for RasterRenderer {
    fn render(&self, scene: &Scene, settings: &RenderSettings)
        -> Result<Image, String> {
        Ok(render_raster(scene, settings))
    }
}

pub struct PathTracerRenderer;
impl Renderer for PathTracerRenderer {
    fn render(&self, scene: &Scene, settings: &RenderSettings)
        -> Result<Image, String> {
        Ok(render_pathtrace(scene, settings))
    }
}

/// Render GPU wgpu: BELUM diimplementasikan. VM tidak punya GPU dan
/// wgpu adalah dependensi eksternal (proyek ini std saja). Menolak
/// jujur daripada pura-pura jalan.
pub struct GpuRenderer;
impl Renderer for GpuRenderer {
    fn render(&self, _scene: &Scene, _settings: &RenderSettings)
        -> Result<Image, String> {
        Err("render GPU wgpu belum tersedia: tidak ada GPU di mesin ini \
             dan wgpu butuh dependensi eksternal; pakai raster/pathtrace"
             .to_string())
    }
}

/// Render turntable headless: kamera orbit mengelilingi target,
/// `frames` gambar. Fondasi viewport/animasi kamera (tahap 4).
pub fn render_turntable(scene: &Scene, settings: &RenderSettings,
                        frames: usize, orbit: &OrbitCamera) -> Vec<Image> {
    (0..frames).map(|i| {
        let mut sc = scene.clone();
        let mut oc = orbit.clone();
        oc.yaw_deg += 360.0 * i as f64 / frames.max(1) as f64;
        sc.camera = oc.to_camera();
        render_raster(&sc, settings)
    }).collect()
}
