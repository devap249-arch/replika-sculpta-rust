//! Perbaikan 2 — media: decoder PNG lengkap + teks 3D dari font TTF.
//! Std-only, ditulis dari nol (clean-room), tanpa dependensi eksternal.
//!
//! ## PNG
//! [`decode_png`] membaca PNG apa adanya dari dunia nyata:
//! - inflate DEFLATE (RFC 1951) penuh: blok *stored*, *fixed Huffman*,
//!   dan *dynamic Huffman*, dibungkus zlib (RFC 1950, Adler-32 diverifikasi);
//! - unfilter semua tipe filter scanline (None/Sub/Up/Average/Paeth);
//! - color type 0 (grayscale), 2 (RGB), 3 (palet/PLTE), 4 (grayscale+alpha),
//!   6 (RGBA), termasuk tRNS untuk color type 0/2/3;
//! - bit depth 8 dan 16 (16-bit diturunkan ke rentang 0..1 lewat /65535),
//!   plus bit depth 1/2/4 untuk grayscale & palet;
//! - interlace Adam7 (7 pass) dan non-interlace;
//! - CRC-32 tiap chunk diverifikasi.
//!
//! Hasilnya `(lebar, tinggi, piksel RGBA)` dengan nilai `f64` 0..1,
//! baris pertama = tepi atas gambar. [`decode_png_rgb`] sama tetapi
//! membuang alpha (cocok untuk `mesh::Texture::Image`).
//!
//! ## TTF
//! [`text_ttf_mesh`] mem-parse font TrueType (`glyf`) sendiri:
//! tabel `cmap` format 4 & 12, `glyf` sederhana + komposit (termasuk
//! skala/rotasi komponen dan *point matching*), `head`, `hhea`, `hmtx`,
//! `loca` (format pendek & panjang), `maxp`. Outline kurva kuadratik
//! di-flatten adaptif, kontur diklasifikasi luar/lubang dari kedalaman
//! nesting (bukan dari arah winding, jadi font yang winding-nya
//! menyimpang tetap benar), ditriangulasi ear-clipping dengan
//! *hole bridging*, lalu di-extrude jadi [`Mesh`] manifold tertutup
//! (satu solid per glyph/kontur luar; lubang seperti pada 'O', '8', '%'
//! tembus). Font koleksi TTC memakai font pertama. Font CFF/OTTO
//! (`OTTO`, tanpa `glyf`) ditolak dengan error jelas.
//!
//! Batasan yang disengaja: tanpa *shaping* (ligatur, kerning GPOS/`kern`,
//! skrip kompleks tidak dibentuk), karakter tak dikenal memakai glyph
//! `.notdef` (gid 0), kontur yang saling tumpang-tindih di dalam satu
//! glyph menghasilkan solid yang berpotongan (tetap tertutup per solid).

use crate::mesh::Mesh;
use std::collections::HashMap;

// ================================================================ PNG

/// Decode PNG menjadi `(lebar, tinggi, piksel RGBA 0..1)`,
/// baris pertama = tepi atas gambar.
pub fn decode_png(bytes: &[u8]) -> Result<(usize, usize, Vec<[f64; 4]>), String> {
    const SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    if bytes.len() < 8 || bytes[..8] != SIG {
        return Err("bukan PNG: signature 8 byte tidak cocok".into());
    }
    let mut ihdr: Option<(usize, usize, u8, u8, u8)> = None; // w,h,bit_depth,color,interlace
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();
    let mut seen_iend = false;
    let mut pos = 8usize;
    let mut first = true;
    while pos < bytes.len() {
        if pos + 8 > bytes.len() {
            return Err("PNG terpotong: header chunk tidak lengkap".into());
        }
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = bytes[pos + 4..pos + 8].try_into().unwrap();
        let data_start = pos + 8;
        let data_end = data_start
            .checked_add(len)
            .filter(|&e| e + 4 <= bytes.len())
            .ok_or("PNG terpotong: data chunk melewati akhir file")?;
        let data = &bytes[data_start..data_end];
        let crc_stored =
            u32::from_be_bytes(bytes[data_end..data_end + 4].try_into().unwrap());
        let mut crc_data = Vec::with_capacity(4 + len);
        crc_data.extend_from_slice(&kind);
        crc_data.extend_from_slice(data);
        if crc32(&crc_data) != crc_stored {
            return Err(format!(
                "CRC chunk {} tidak cocok (file rusak)",
                String::from_utf8_lossy(&kind)
            ));
        }
        if first && &kind != b"IHDR" {
            return Err("PNG tidak valid: chunk pertama bukan IHDR".into());
        }
        first = false;
        match &kind {
            b"IHDR" => {
                if ihdr.is_some() {
                    return Err("PNG tidak valid: IHDR ganda".into());
                }
                if len != 13 {
                    return Err(format!("IHDR panjangnya {} byte, harus 13", len));
                }
                let w = u32::from_be_bytes(data[0..4].try_into().unwrap()) as usize;
                let h = u32::from_be_bytes(data[4..8].try_into().unwrap()) as usize;
                let (bit_depth, color, comp, filt, interlace) =
                    (data[8], data[9], data[10], data[11], data[12]);
                if w == 0 || h == 0 {
                    return Err("PNG tidak valid: lebar/tinggi nol".into());
                }
                if w.checked_mul(h).map_or(true, |n| n > 1 << 26) {
                    return Err(format!(
                        "PNG terlalu besar: {}x{} (batas {} piksel)",
                        w,
                        h,
                        1 << 26
                    ));
                }
                let depth_ok = match color {
                    0 => matches!(bit_depth, 1 | 2 | 4 | 8 | 16),
                    2 | 4 | 6 => matches!(bit_depth, 8 | 16),
                    3 => matches!(bit_depth, 1 | 2 | 4 | 8),
                    _ => {
                        return Err(format!(
                            "color type PNG {} tidak dikenal (harus 0/2/3/4/6)",
                            color
                        ))
                    }
                };
                if !depth_ok {
                    return Err(format!(
                        "bit depth {} tidak valid untuk color type {}",
                        bit_depth, color
                    ));
                }
                if comp != 0 {
                    return Err(format!("metode kompresi PNG {} tidak didukung", comp));
                }
                if filt != 0 {
                    return Err(format!("metode filter PNG {} tidak didukung", filt));
                }
                if interlace > 1 {
                    return Err(format!(
                        "metode interlace PNG {} tidak didukung (0=tidak, 1=Adam7)",
                        interlace
                    ));
                }
                ihdr = Some((w, h, bit_depth, color, interlace));
            }
            b"PLTE" => {
                if len % 3 != 0 || len / 3 > 256 {
                    return Err(format!("PLTE panjangnya {} byte, tidak valid", len));
                }
                palette = data.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
            }
            b"tRNS" => trns = data.to_vec(),
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => {
                seen_iend = true;
                break;
            }
            _ => {} // chunk ancillary lain (gAMA, tEXt, ...) diabaikan
        }
        pos = data_end + 4;
    }
    let (w, h, bit_depth, color, interlace) =
        ihdr.ok_or("PNG tidak valid: tidak ada IHDR")?;
    if !seen_iend {
        return Err("PNG terpotong: tidak ada IEND".into());
    }
    if idat.is_empty() {
        return Err("PNG tidak valid: tidak ada IDAT".into());
    }
    if color == 3 && palette.is_empty() {
        return Err("PNG palet (color type 3) tanpa chunk PLTE".into());
    }
    let channels: usize = match color {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        _ => 4,
    };
    // Pass Adam7: (x0, y0, dx, dy). Non-interlace = satu pass penuh.
    let passes: &[(usize, usize, usize, usize)] = if interlace == 1 {
        &[
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ]
    } else {
        &[(0, 0, 1, 1)]
    };
    let pass_dim = |full: usize, start: usize, step: usize| -> usize {
        if full > start {
            (full - start + step - 1) / step
        } else {
            0
        }
    };
    let mut expected = 0usize;
    for &(x0, y0, dx, dy) in passes {
        let pw = pass_dim(w, x0, dx);
        let ph = pass_dim(h, y0, dy);
        if pw > 0 && ph > 0 {
            let row_bytes = (pw * channels * bit_depth as usize + 7) / 8;
            expected += ph * (1 + row_bytes);
        }
    }
    let raw = zlib_decompress(&idat, expected)?;
    let maxval = ((1u32 << bit_depth) - 1) as f64;
    let bpp = ((channels * bit_depth as usize) + 7) / 8; // byte per piksel utk filter, min 1
    let bpp = bpp.max(1);
    let mut pixels = vec![[0.0f64; 4]; w * h];
    let mut cursor = 0usize;
    for &(x0, y0, dx, dy) in passes {
        let pw = pass_dim(w, x0, dx);
        let ph = pass_dim(h, y0, dy);
        if pw == 0 || ph == 0 {
            continue;
        }
        let row_bytes = (pw * channels * bit_depth as usize + 7) / 8;
        let mut prev = vec![0u8; row_bytes];
        for py in 0..ph {
            let filter = raw[cursor];
            let filt_row = &raw[cursor + 1..cursor + 1 + row_bytes];
            cursor += 1 + row_bytes;
            let mut row = vec![0u8; row_bytes];
            unfilter(filter, filt_row, &prev, bpp, &mut row)?;
            for px in 0..pw {
                let mut s = [0u32; 4];
                for (ch, slot) in s.iter_mut().enumerate().take(channels) {
                    *slot = sample_at(&row, (px * channels + ch) * bit_depth as usize, bit_depth);
                }
                let rgba = match color {
                    0 => {
                        let g = s[0] as f64 / maxval;
                        let a = if trns.len() >= 2
                            && s[0] == u16::from_be_bytes(trns[0..2].try_into().unwrap()) as u32
                        {
                            0.0
                        } else {
                            1.0
                        };
                        [g, g, g, a]
                    }
                    2 => {
                        let a = if trns.len() >= 6
                            && (0..3).all(|i| {
                                s[i] == u16::from_be_bytes(
                                    trns[i * 2..i * 2 + 2].try_into().unwrap(),
                                ) as u32
                            }) {
                            0.0
                        } else {
                            1.0
                        };
                        [
                            s[0] as f64 / maxval,
                            s[1] as f64 / maxval,
                            s[2] as f64 / maxval,
                            a,
                        ]
                    }
                    3 => {
                        let idx = s[0] as usize;
                        let c = palette.get(idx).ok_or_else(|| {
                            format!(
                                "indeks palet {} di luar PLTE ({} entri)",
                                idx,
                                palette.len()
                            )
                        })?;
                        let a = trns.get(idx).map_or(1.0, |&v| v as f64 / 255.0);
                        [c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0, a]
                    }
                    4 => {
                        let g = s[0] as f64 / maxval;
                        [g, g, g, s[1] as f64 / maxval]
                    }
                    _ => [
                        s[0] as f64 / maxval,
                        s[1] as f64 / maxval,
                        s[2] as f64 / maxval,
                        s[3] as f64 / maxval,
                    ],
                };
                pixels[(y0 + py * dy) * w + (x0 + px * dx)] = rgba;
            }
            prev = row;
        }
    }
    Ok((w, h, pixels))
}

/// Seperti [`decode_png`] tetapi alpha dibuang: `(lebar, tinggi, piksel RGB 0..1)`.
pub fn decode_png_rgb(bytes: &[u8]) -> Result<(usize, usize, Vec<[f64; 3]>), String> {
    let (w, h, rgba) = decode_png(bytes)?;
    Ok((w, h, rgba.iter().map(|p| [p[0], p[1], p[2]]).collect()))
}

/// Ambil satu sampel mentah pada posisi bit `bit_pos` (MSB-first untuk
/// bit depth < 8, big-endian untuk 16).
fn sample_at(row: &[u8], bit_pos: usize, bit_depth: u8) -> u32 {
    match bit_depth {
        16 => u16::from_be_bytes([row[bit_pos / 8], row[bit_pos / 8 + 1]]) as u32,
        8 => row[bit_pos / 8] as u32,
        bd => {
            let byte = row[bit_pos / 8];
            let shift = 8 - bd as usize - (bit_pos % 8);
            ((byte >> shift) & ((1u8 << bd) - 1)) as u32
        }
    }
}

fn unfilter(
    filter: u8,
    filt: &[u8],
    prev: &[u8],
    bpp: usize,
    out: &mut [u8],
) -> Result<(), String> {
    if filter > 4 {
        return Err(format!("tipe filter scanline PNG {} tidak valid", filter));
    }
    for i in 0..filt.len() {
        let a = if i >= bpp { out[i - bpp] } else { 0 } as i32;
        let b = prev[i] as i32;
        let c = if i >= bpp { prev[i - bpp] } else { 0 } as i32;
        let pred = match filter {
            0 => 0,
            1 => a,
            2 => b,
            3 => (a + b) / 2,
            _ => paeth(a, b, c),
        };
        out[i] = filt[i].wrapping_add(pred as u8);
    }
    Ok(())
}

fn paeth(a: i32, b: i32, c: i32) -> i32 {
    let p = a + b - c;
    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn crc32(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut crc = i as u32;
            let mut k = 0;
            while k < 8 {
                crc = if crc & 1 != 0 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
                k += 1;
            }
            table[i] = crc;
            i += 1;
        }
        table
    };
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = TABLE[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    // Modulo ditunda per blok 5552 byte (batas aman u32, cara zlib).
    let (mut a, mut b) = (1u32, 0u32);
    for block in data.chunks(5552) {
        for &x in block {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

// ------------------------------------------------- zlib + inflate DEFLATE

fn zlib_decompress(data: &[u8], expected: usize) -> Result<Vec<u8>, String> {
    if data.len() < 2 {
        return Err("stream zlib IDAT terlalu pendek".into());
    }
    let (cmf, flg) = (data[0] as u32, data[1] as u32);
    if (cmf * 256 + flg) % 31 != 0 {
        return Err("header zlib tidak valid (cek FCHECK gagal)".into());
    }
    if cmf & 0x0F != 8 {
        return Err(format!("metode kompresi zlib {} bukan DEFLATE", cmf & 0x0F));
    }
    if cmf >> 4 > 7 {
        return Err("window zlib lebih besar dari 32K, tidak valid".into());
    }
    if flg & 0x20 != 0 {
        return Err("zlib dengan preset dictionary tidak didukung".into());
    }
    let (out, consumed) = inflate(&data[2..], expected)?;
    let adler_pos = 2 + consumed;
    if adler_pos + 4 > data.len() {
        return Err("stream zlib terpotong: Adler-32 hilang".into());
    }
    let stored = u32::from_be_bytes(data[adler_pos..adler_pos + 4].try_into().unwrap());
    if stored != adler32(&out) {
        return Err("Adler-32 zlib tidak cocok (data IDAT rusak)".into());
    }
    if out.len() != expected {
        return Err(format!(
            "hasil inflate {} byte, diharapkan {} byte untuk gambar ini",
            out.len(),
            expected
        ));
    }
    Ok(out)
}

struct BitReader<'a> {
    data: &'a [u8],
    byte: usize,
    bit: u32, // 0..8, bit berikutnya di dalam data[byte] (LSB-first)
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        BitReader { data, byte: 0, bit: 0 }
    }
    fn bit(&mut self) -> Result<u32, String> {
        if self.byte >= self.data.len() {
            return Err("stream DEFLATE terpotong".into());
        }
        let b = (self.data[self.byte] >> self.bit) & 1;
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.byte += 1;
        }
        Ok(b as u32)
    }
    fn bits(&mut self, n: u32) -> Result<u32, String> {
        let mut v = 0u32;
        for i in 0..n {
            v |= self.bit()? << i;
        }
        Ok(v)
    }
    fn align_byte(&mut self) {
        if self.bit != 0 {
            self.bit = 0;
            self.byte += 1;
        }
    }
}

/// Kode Huffman kanonik DEFLATE (decode bit demi bit ala puff).
struct Huffman {
    counts: [u16; 16], // jumlah kode per panjang 1..=15
    symbols: Vec<u16>,  // simbol terurut per (panjang, urutan asli)
}

impl Huffman {
    fn new(lengths: &[u8]) -> Result<Huffman, String> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            if l > 15 {
                return Err(format!("panjang kode Huffman {} > 15", l));
            }
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        // Cek over-subscribed (Kraft). Kode incomplete dibiarkan:
        // DEFLATE mengizinkannya untuk kasus satu kode (mis. satu
        // distance code), dan decode akan error bila bit tak dikenal.
        let mut left: i32 = 1;
        for len in 1..=15 {
            left <<= 1;
            left -= counts[len] as i32;
            if left < 0 {
                return Err("kode Huffman over-subscribed (tidak valid)".into());
            }
        }
        let mut offs = [0u16; 16];
        for len in 1..15 {
            offs[len + 1] = offs[len] + counts[len];
        }
        let total: usize = counts[1..].iter().map(|&c| c as usize).sum();
        let mut symbols = vec![0u16; total];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = sym as u16;
                offs[l as usize] += 1;
            }
        }
        Ok(Huffman { counts, symbols })
    }

    fn decode(&self, r: &mut BitReader) -> Result<u16, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..=15 {
            code |= r.bit()? as i32;
            let count = self.counts[len] as i32;
            if code - first < count {
                let i = (index + (code - first)) as usize;
                return self
                    .symbols
                    .get(i)
                    .copied()
                    .ok_or_else(|| "simbol Huffman di luar tabel".to_string());
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("kode Huffman tidak dikenal dalam stream DEFLATE".into())
    }
}

const LEN_BASE: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
    131, 163, 195, 227, 258,
];
const LEN_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// Inflate DEFLATE mentah. Mengembalikan (output, byte stream yang terpakai
/// setelah disejajarkan ke batas byte). Output dibatasi `expected` byte
/// persis sebagai pengaman zip-bomb.
fn inflate(data: &[u8], expected: usize) -> Result<(Vec<u8>, usize), String> {
    let mut r = BitReader::new(data);
    let mut out: Vec<u8> = Vec::with_capacity(expected.min(1 << 24));
    loop {
        let bfinal = r.bits(1)?;
        let btype = r.bits(2)?;
        match btype {
            0 => {
                // Stored: sejajarkan, LEN + NLEN little-endian, lalu byte mentah.
                r.align_byte();
                if r.byte + 4 > data.len() {
                    return Err("blok DEFLATE stored terpotong".into());
                }
                let len = u16::from_le_bytes([data[r.byte], data[r.byte + 1]]) as usize;
                let nlen = u16::from_le_bytes([data[r.byte + 2], data[r.byte + 3]]);
                if len as u16 != !nlen {
                    return Err("blok DEFLATE stored: LEN/NLEN tidak berpasangan".into());
                }
                r.byte += 4;
                if r.byte + len > data.len() {
                    return Err("blok DEFLATE stored terpotong".into());
                }
                if out.len() + len > expected {
                    return Err("hasil inflate melebihi ukuran gambar yang diharapkan".into());
                }
                out.extend_from_slice(&data[r.byte..r.byte + len]);
                r.byte += len;
            }
            1 | 2 => {
                let (lit, dist) = if btype == 1 {
                    let mut lit_len = [0u8; 288];
                    for (i, l) in lit_len.iter_mut().enumerate() {
                        *l = match i {
                            0..=143 => 8,
                            144..=255 => 9,
                            256..=279 => 7,
                            _ => 8,
                        };
                    }
                    (Huffman::new(&lit_len)?, Huffman::new(&[5u8; 30])?)
                } else {
                    dynamic_tables(&mut r)?
                };
                loop {
                    let sym = lit.decode(&mut r)?;
                    match sym {
                        0..=255 => {
                            if out.len() >= expected {
                                return Err(
                                    "hasil inflate melebihi ukuran gambar yang diharapkan"
                                        .into(),
                                );
                            }
                            out.push(sym as u8);
                        }
                        256 => break,
                        257..=285 => {
                            let li = (sym - 257) as usize;
                            let length = LEN_BASE[li] + r.bits(LEN_EXTRA[li])? as usize;
                            let dsym = dist.decode(&mut r)?;
                            if dsym > 29 {
                                return Err(format!(
                                    "simbol distance DEFLATE {} tidak valid",
                                    dsym
                                ));
                            }
                            let distance =
                                DIST_BASE[dsym as usize] + r.bits(DIST_EXTRA[dsym as usize])? as usize;
                            if distance > out.len() || distance > 32768 {
                                return Err(format!(
                                    "distance DEFLATE {} melewati awal output ({})",
                                    distance,
                                    out.len()
                                ));
                            }
                            if out.len() + length > expected {
                                return Err(
                                    "hasil inflate melebihi ukuran gambar yang diharapkan"
                                        .into(),
                                );
                            }
                            let start = out.len() - distance;
                            for i in 0..length {
                                let b = out[start + i];
                                out.push(b);
                            }
                        }
                        _ => {
                            return Err(format!(
                                "simbol literal/length DEFLATE {} tidak valid",
                                sym
                            ))
                        }
                    }
                }
            }
            _ => return Err("BTYPE DEFLATE 3 dicadangkan, stream tidak valid".into()),
        }
        if bfinal == 1 {
            break;
        }
    }
    r.align_byte();
    Ok((out, r.byte))
}

fn dynamic_tables(r: &mut BitReader) -> Result<(Huffman, Huffman), String> {
    let hlit = r.bits(5)? as usize + 257;
    let hdist = r.bits(5)? as usize + 1;
    let hclen = r.bits(4)? as usize + 4;
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut clen = [0u8; 19];
    for &idx in ORDER.iter().take(hclen) {
        clen[idx] = r.bits(3)? as u8;
    }
    let code_huff = Huffman::new(&clen)?;
    let total = hlit + hdist;
    let mut lengths = vec![0u8; total];
    let mut i = 0usize;
    while i < total {
        let sym = code_huff.decode(r)?;
        match sym {
            0..=15 => {
                lengths[i] = sym as u8;
                i += 1;
            }
            16 => {
                if i == 0 {
                    return Err("repeat code-length DEFLATE tanpa nilai sebelumnya".into());
                }
                let prev = lengths[i - 1];
                let repeat = 3 + r.bits(2)? as usize;
                if i + repeat > total {
                    return Err("repeat code-length DEFLATE melewati tabel".into());
                }
                for _ in 0..repeat {
                    lengths[i] = prev;
                    i += 1;
                }
            }
            17 => {
                let repeat = 3 + r.bits(3)? as usize;
                if i + repeat > total {
                    return Err("repeat nol code-length DEFLATE melewati tabel".into());
                }
                i += repeat; // lengths sudah 0
            }
            18 => {
                let repeat = 11 + r.bits(7)? as usize;
                if i + repeat > total {
                    return Err("repeat nol code-length DEFLATE melewati tabel".into());
                }
                i += repeat;
            }
            _ => return Err(format!("simbol code-length DEFLATE {} tidak valid", sym)),
        }
    }
    if lengths[256] == 0 {
        return Err("tabel dynamic Huffman tanpa kode end-of-block (256)".into());
    }
    let lit = Huffman::new(&lengths[..hlit])?;
    let dist = Huffman::new(&lengths[hlit..])?;
    Ok((lit, dist))
}

// ================================================================ TTF

type Pt = [f64; 2];
/// Satu kontur outline: titik + flag on-curve, dalam satuan font.
type Contour = Vec<(Pt, bool)>;

fn be_u16(d: &[u8], off: usize) -> Result<u16, String> {
    d.get(off..off + 2)
        .map(|s| u16::from_be_bytes(s.try_into().unwrap()))
        .ok_or_else(|| format!("TTF terpotong: u16 di offset {}", off))
}
fn be_i16(d: &[u8], off: usize) -> Result<i16, String> {
    Ok(be_u16(d, off)? as i16)
}
fn be_u32(d: &[u8], off: usize) -> Result<u32, String> {
    d.get(off..off + 4)
        .map(|s| u32::from_be_bytes(s.try_into().unwrap()))
        .ok_or_else(|| format!("TTF terpotong: u32 di offset {}", off))
}

enum Cmap {
    Format4 {
        end_codes: Vec<u16>,
        start_codes: Vec<u16>,
        id_deltas: Vec<i16>,
        id_range_offsets: Vec<u16>,
        glyph_array: Vec<u16>,
    },
    Format12 {
        groups: Vec<(u32, u32, u32)>, // startChar, endChar, startGlyph
    },
}

impl Cmap {
    fn lookup(&self, cp: u32) -> Option<u16> {
        match self {
            Cmap::Format4 {
                end_codes,
                start_codes,
                id_deltas,
                id_range_offsets,
                glyph_array,
            } => {
                if cp > 0xFFFF {
                    return None;
                }
                let cp = cp as u16;
                let seg = end_codes.iter().position(|&e| cp <= e)?;
                if cp < start_codes[seg] {
                    return None;
                }
                let ro = id_range_offsets[seg];
                let gid = if ro == 0 {
                    (cp as i32 + id_deltas[seg] as i32) & 0xFFFF
                } else {
                    // Alamat glyph = &idRangeOffset[seg] + ro + 2*(cp-start);
                    // dalam indeks glyph_array itu ro/2 + (cp-start) - (segCount-seg).
                    let k = ro as i32 / 2 + (cp - start_codes[seg]) as i32
                        - (end_codes.len() - seg) as i32;
                    if k < 0 || k as usize >= glyph_array.len() {
                        return None;
                    }
                    let g = glyph_array[k as usize];
                    if g == 0 {
                        return None;
                    }
                    (g as i32 + id_deltas[seg] as i32) & 0xFFFF
                };
                if gid == 0 {
                    None
                } else {
                    Some(gid as u16)
                }
            }
            Cmap::Format12 { groups } => {
                let i = groups.partition_point(|g| g.1 < cp);
                let g = groups.get(i)?;
                if cp >= g.0 && cp <= g.1 {
                    let gid = g.2 + (cp - g.0);
                    if gid == 0 || gid > 0xFFFF {
                        None
                    } else {
                        Some(gid as u16)
                    }
                } else {
                    None
                }
            }
        }
    }
}

struct Font<'a> {
    data: &'a [u8],
    tables: HashMap<[u8; 4], (usize, usize)>, // tag -> (offset, panjang)
    units_per_em: f64,
    num_glyphs: u16,
    index_to_loc: i16,
    num_h_metrics: u16,
    ascender: f64,
    descender: f64,
    line_gap: f64,
    cmap: Cmap,
}

impl<'a> Font<'a> {
    fn parse(data: &'a [u8]) -> Result<Font<'a>, String> {
        if data.len() < 12 {
            return Err("file font terlalu pendek untuk TTF".into());
        }
        let tag0: [u8; 4] = data[0..4].try_into().unwrap();
        let base = if &tag0 == b"ttcf" {
            // Koleksi TTC: pakai font pertama.
            if be_u32(data, 8)? == 0 {
                return Err("TTC tanpa font di dalamnya".into());
            }
            be_u32(data, 12)? as usize
        } else {
            0
        };
        let version: [u8; 4] = data
            .get(base..base + 4)
            .ok_or("offset font di dalam TTC di luar file")?
            .try_into()
            .unwrap();
        match &version {
            [0, 1, 0, 0] | b"true" | b"typ1" => {}
            b"OTTO" => {
                return Err(
                    "font OpenType CFF (OTTO) tidak didukung: hanya TTF glyf".into(),
                )
            }
            _ => {
                return Err(format!(
                    "bukan font TTF: sfnt version {:?}",
                    String::from_utf8_lossy(&version)
                ))
            }
        }
        let num_tables = be_u16(data, base + 4)? as usize;
        let mut tables = HashMap::new();
        for i in 0..num_tables {
            let rec = base + 12 + i * 16;
            let tag: [u8; 4] = data
                .get(rec..rec + 4)
                .ok_or("direktori tabel TTF terpotong")?
                .try_into()
                .unwrap();
            let off = be_u32(data, rec + 8)? as usize;
            let len = be_u32(data, rec + 12)? as usize;
            if off.checked_add(len).map_or(true, |e| e > data.len()) {
                return Err(format!(
                    "tabel {} melewati akhir file font",
                    String::from_utf8_lossy(&tag)
                ));
            }
            tables.insert(tag, (off, len));
        }
        for req in [b"cmap", b"glyf", b"head", b"hhea", b"hmtx", b"loca", b"maxp"] {
            if !tables.contains_key(req) {
                return Err(format!(
                    "font tanpa tabel {} (bukan TTF glyf lengkap)",
                    String::from_utf8_lossy(req)
                ));
            }
        }
        let (head, head_len) = tables[b"head"];
        if head_len < 54 {
            return Err("tabel head TTF terlalu pendek".into());
        }
        let units_per_em = be_u16(data, head + 18)? as f64;
        if units_per_em <= 0.0 {
            return Err("unitsPerEm font nol".into());
        }
        let index_to_loc = be_i16(data, head + 50)?;
        if index_to_loc != 0 && index_to_loc != 1 {
            return Err(format!("indexToLocFormat {} tidak valid", index_to_loc));
        }
        let num_glyphs = be_u16(data, tables[b"maxp"].0 + 4)?;
        if num_glyphs == 0 {
            return Err("font tanpa glyph (numGlyphs=0)".into());
        }
        let hhea = tables[b"hhea"].0;
        let ascender = be_i16(data, hhea + 4)? as f64;
        let descender = be_i16(data, hhea + 6)? as f64;
        let line_gap = be_i16(data, hhea + 8)? as f64;
        let num_h_metrics = be_u16(data, hhea + 34)?;
        if num_h_metrics == 0 || num_h_metrics > num_glyphs {
            return Err(format!(
                "numberOfHMetrics {} tidak valid untuk {} glyph",
                num_h_metrics, num_glyphs
            ));
        }
        let loca_len = tables[b"loca"].1;
        let loca_needed = (num_glyphs as usize + 1) * if index_to_loc == 0 { 2 } else { 4 };
        if loca_len < loca_needed {
            return Err("tabel loca terlalu pendek untuk numGlyphs".into());
        }
        if tables[b"hmtx"].1 < num_h_metrics as usize * 4 {
            return Err("tabel hmtx terlalu pendek".into());
        }
        let cmap = parse_cmap(data, tables[b"cmap"])?;
        Ok(Font {
            data,
            tables,
            units_per_em,
            num_glyphs,
            index_to_loc,
            num_h_metrics,
            ascender,
            descender,
            line_gap,
            cmap,
        })
    }

    fn advance(&self, gid: u16) -> f64 {
        let hmtx = self.tables[b"hmtx"].0;
        let idx = (gid.min(self.num_h_metrics - 1)) as usize;
        be_u16(self.data, hmtx + idx * 4).unwrap_or(0) as f64
    }

    /// Rentang byte glyph di tabel glyf, None bila glyph kosong (spasi).
    fn glyph_range(&self, gid: u16) -> Result<Option<(usize, usize)>, String> {
        let loca = self.tables[b"loca"].0;
        let read = |i: u16| -> Result<usize, String> {
            if self.index_to_loc == 0 {
                Ok(be_u16(self.data, loca + i as usize * 2)? as usize * 2)
            } else {
                Ok(be_u32(self.data, loca + i as usize * 4)? as usize)
            }
        };
        let (start, end) = (read(gid)?, read(gid + 1)?);
        if start == end {
            return Ok(None);
        }
        let glyf_len = self.tables[b"glyf"].1;
        if start > end || end > glyf_len {
            return Err(format!(
                "loca glyph {} di luar tabel glyf ({}..{} dari {})",
                gid, start, end, glyf_len
            ));
        }
        Ok(Some((self.tables[b"glyf"].0 + start, self.tables[b"glyf"].0 + end)))
    }

    /// Outline glyph dalam satuan font (kontur titik on/off-curve).
    fn outline(&self, gid: u16, depth: usize, stack: &mut Vec<u16>) -> Result<Vec<Contour>, String> {
        if depth > 10 || stack.contains(&gid) {
            return Err(format!("glyph komposit {} rekursif/siklus", gid));
        }
        let (start, _end) = match self.glyph_range(gid)? {
            None => return Ok(Vec::new()),
            Some(r) => r,
        };
        let d = self.data;
        let num_contours = be_i16(d, start)?;
        if num_contours >= 0 {
            self.simple_outline(start, num_contours as usize)
        } else {
            stack.push(gid);
            let result = self.composite_outline(start, depth, stack);
            stack.pop();
            result
        }
    }

    fn simple_outline(&self, start: usize, num_contours: usize) -> Result<Vec<Contour>, String> {
        let d = self.data;
        if num_contours == 0 {
            return Ok(Vec::new());
        }
        let mut end_pts = Vec::with_capacity(num_contours);
        for i in 0..num_contours {
            end_pts.push(be_u16(d, start + 10 + i * 2)? as usize);
        }
        if end_pts.windows(2).any(|w| w[1] <= w[0]) {
            return Err("endPtsOfContours glyph tidak menaik".into());
        }
        let total = end_pts[num_contours - 1] + 1;
        let mut pos = start + 10 + num_contours * 2;
        let instr_len = be_u16(d, pos)? as usize;
        pos += 2 + instr_len;
        // Flags (dengan repeat).
        let mut flags = Vec::with_capacity(total);
        while flags.len() < total {
            let f = *d.get(pos).ok_or("glyph sederhana terpotong (flags)")?;
            pos += 1;
            flags.push(f);
            if f & 0x08 != 0 {
                let repeat = *d.get(pos).ok_or("glyph sederhana terpotong (repeat)")? as usize;
                pos += 1;
                for _ in 0..repeat {
                    flags.push(f);
                }
            }
        }
        if flags.len() != total {
            return Err("jumlah flag glyph melebihi jumlah titik".into());
        }
        // Koordinat delta: X dulu semua, lalu Y.
        let mut xs = Vec::with_capacity(total);
        let mut x = 0i32;
        for &f in &flags {
            if f & 0x02 != 0 {
                let v = *d.get(pos).ok_or("glyph sederhana terpotong (x)")? as i32;
                pos += 1;
                x += if f & 0x10 != 0 { v } else { -v };
            } else if f & 0x10 == 0 {
                x += be_i16(d, pos)? as i32;
                pos += 2;
            }
            xs.push(x as f64);
        }
        let mut ys = Vec::with_capacity(total);
        let mut y = 0i32;
        for &f in &flags {
            if f & 0x04 != 0 {
                let v = *d.get(pos).ok_or("glyph sederhana terpotong (y)")? as i32;
                pos += 1;
                y += if f & 0x20 != 0 { v } else { -v };
            } else if f & 0x20 == 0 {
                y += be_i16(d, pos)? as i32;
                pos += 2;
            }
            ys.push(y as f64);
        }
        let mut contours = Vec::with_capacity(num_contours);
        let mut begin = 0usize;
        for &end in &end_pts {
            let contour: Contour = (begin..=end)
                .map(|i| ([xs[i], ys[i]], flags[i] & 0x01 != 0))
                .collect();
            contours.push(contour);
            begin = end + 1;
        }
        Ok(contours)
    }

    fn composite_outline(
        &self,
        start: usize,
        depth: usize,
        stack: &mut Vec<u16>,
    ) -> Result<Vec<Contour>, String> {
        let d = self.data;
        let mut pos = start + 10;
        let mut contours: Vec<Contour> = Vec::new();
        let mut acc_points: Vec<Pt> = Vec::new(); // untuk point matching
        loop {
            let flags = be_u16(d, pos)?;
            let comp_gid = be_u16(d, pos + 2)?;
            pos += 4;
            if comp_gid >= self.num_glyphs {
                return Err(format!(
                    "komponen glyph {} di luar numGlyphs {}",
                    comp_gid, self.num_glyphs
                ));
            }
            let (arg1, arg2);
            if flags & 0x0001 != 0 {
                // ARG_1_AND_2_ARE_WORDS
                arg1 = be_i16(d, pos)? as i32;
                arg2 = be_i16(d, pos + 2)? as i32;
                pos += 4;
            } else {
                arg1 = *d.get(pos).ok_or("glyph komposit terpotong")? as i8 as i32;
                arg2 = *d.get(pos + 1).ok_or("glyph komposit terpotong")? as i8 as i32;
                pos += 2;
            }
            // Matriks komponen: x' = a*x + b*y, y' = c*x + dd*y.
            let (mut a, mut b, mut c, mut dd) = (1.0f64, 0.0f64, 0.0f64, 1.0f64);
            let f2dot14 = |v: i16| v as f64 / 16384.0;
            if flags & 0x0008 != 0 {
                // WE_HAVE_A_SCALE
                let s = f2dot14(be_i16(d, pos)?);
                pos += 2;
                a = s;
                dd = s;
            } else if flags & 0x0040 != 0 {
                // WE_HAVE_AN_X_AND_Y_SCALE
                a = f2dot14(be_i16(d, pos)?);
                dd = f2dot14(be_i16(d, pos + 2)?);
                pos += 4;
            } else if flags & 0x0080 != 0 {
                // WE_HAVE_A_TWO_BY_TWO
                a = f2dot14(be_i16(d, pos)?);
                b = f2dot14(be_i16(d, pos + 2)?);
                c = f2dot14(be_i16(d, pos + 4)?);
                dd = f2dot14(be_i16(d, pos + 6)?);
                pos += 8;
            }
            let comp = self.outline(comp_gid, depth + 1, stack)?;
            // Transformasi matriks dulu, offset belakangan.
            let mut comp_contours: Vec<Contour> = comp
                .iter()
                .map(|contour| {
                    contour
                        .iter()
                        .map(|&(p, on)| ([a * p[0] + b * p[1], c * p[0] + dd * p[1]], on))
                        .collect()
                })
                .collect();
            let offset: Pt = if flags & 0x0002 != 0 {
                // ARGS_ARE_XY_VALUES
                [arg1 as f64, arg2 as f64]
            } else {
                // Point matching: titik arg1 (yang sudah terkumpul) harus
                // bertemu titik arg2 (komponen ini).
                let comp_points: Vec<Pt> = comp_contours
                    .iter()
                    .flat_map(|ct| ct.iter().map(|&(p, _)| p))
                    .collect();
                let p_acc = acc_points
                    .get(arg1 as usize)
                    .ok_or("point matching komposit: indeks titik induk di luar")?;
                let p_comp = comp_points
                    .get(arg2 as usize)
                    .ok_or("point matching komposit: indeks titik komponen di luar")?;
                [p_acc[0] - p_comp[0], p_acc[1] - p_comp[1]]
            };
            for contour in &mut comp_contours {
                for (p, _) in contour.iter_mut() {
                    p[0] += offset[0];
                    p[1] += offset[1];
                    acc_points.push(*p);
                }
            }
            contours.extend(comp_contours);
            if flags & 0x0020 == 0 {
                break; // tidak ada MORE_COMPONENTS
            }
        }
        Ok(contours)
    }
}

fn parse_cmap(data: &[u8], (off, len): (usize, usize)) -> Result<Cmap, String> {
    if len < 4 {
        return Err("tabel cmap terlalu pendek".into());
    }
    let num = be_u16(data, off + 2)? as usize;
    // Skor preferensi: (3,10) format12 > Unicode (0,*) > (3,1) > lainnya.
    let mut best: Option<(u32, usize)> = None; // (skor, offset subtable)
    let mut formats_seen: Vec<u16> = Vec::new();
    for i in 0..num {
        let rec = off + 4 + i * 8;
        if rec + 8 > off + len {
            break;
        }
        let platform = be_u16(data, rec)?;
        let encoding = be_u16(data, rec + 2)?;
        let sub = off + be_u32(data, rec + 4)? as usize;
        if sub + 2 > off + len {
            continue;
        }
        let format = be_u16(data, sub)?;
        formats_seen.push(format);
        if format != 4 && format != 12 {
            continue;
        }
        let score = match (platform, encoding, format) {
            (3, 10, 12) => 0,
            (0, _, 12) => 1,
            (0, _, 4) => 2,
            (3, 1, 4) => 3,
            (_, _, 12) => 4,
            _ => 5,
        };
        if best.map_or(true, |(s, _)| score < s) {
            best = Some((score, sub));
        }
    }
    let sub = best
        .map(|(_, s)| s)
        .ok_or_else(|| {
            format!(
                "cmap tanpa subtable format 4/12 (format ditemukan: {:?})",
                formats_seen
            )
        })?;
    match be_u16(data, sub)? {
        4 => {
            let length = be_u16(data, sub + 2)? as usize;
            let seg_count = (be_u16(data, sub + 6)? / 2) as usize;
            if seg_count == 0 || length < 16 + seg_count * 8 {
                return Err("cmap format 4 tidak valid".into());
            }
            let read_u16s = |at: usize, n: usize| -> Result<Vec<u16>, String> {
                (0..n).map(|i| be_u16(data, at + i * 2)).collect()
            };
            let end_codes = read_u16s(sub + 14, seg_count)?;
            let start_at = sub + 16 + seg_count * 2;
            let start_codes = read_u16s(start_at, seg_count)?;
            let delta_at = start_at + seg_count * 2;
            let id_deltas: Vec<i16> = read_u16s(delta_at, seg_count)?
                .iter()
                .map(|&v| v as i16)
                .collect();
            let range_at = delta_at + seg_count * 2;
            let id_range_offsets = read_u16s(range_at, seg_count)?;
            let glyph_at = range_at + seg_count * 2;
            let glyph_count = (sub + length).saturating_sub(glyph_at) / 2;
            let glyph_array = read_u16s(glyph_at, glyph_count)?;
            Ok(Cmap::Format4 {
                end_codes,
                start_codes,
                id_deltas,
                id_range_offsets,
                glyph_array,
            })
        }
        12 => {
            let n_groups = be_u32(data, sub + 12)? as usize;
            if n_groups > 1_000_000 {
                return Err(format!("cmap format 12: {} grup tidak masuk akal", n_groups));
            }
            let mut groups = Vec::with_capacity(n_groups);
            for i in 0..n_groups {
                let g = sub + 16 + i * 12;
                groups.push((be_u32(data, g)?, be_u32(data, g + 4)?, be_u32(data, g + 8)?));
            }
            Ok(Cmap::Format12 { groups })
        }
        f => Err(format!("format cmap {} tidak didukung", f)),
    }
}

// ------------------------------------------- geometri outline -> mesh

fn sub2(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross2(a: Pt, b: Pt) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn dot2(a: Pt, b: Pt) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn signed_area(poly: &[Pt]) -> f64 {
    let mut s = 0.0;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        s += a[0] * b[1] - b[0] * a[1];
    }
    s / 2.0
}

/// Flatten satu kontur (sudah dalam koordinat output) jadi polygon.
/// Kurva kuadratik disubdivisi adaptif sampai deviasi < `tol`.
fn flatten_contour(contour: &[(Pt, bool)], tol: f64) -> Vec<Pt> {
    if contour.is_empty() {
        return Vec::new();
    }
    // Sisipkan titik on-curve implisit di tengah dua off-curve berurutan.
    let n = contour.len();
    let mut exp: Vec<(Pt, bool)> = Vec::with_capacity(n * 2);
    for i in 0..n {
        exp.push(contour[i]);
        let next = contour[(i + 1) % n];
        if !contour[i].1 && !next.1 {
            exp.push((
                [
                    (contour[i].0[0] + next.0[0]) / 2.0,
                    (contour[i].0[1] + next.0[1]) / 2.0,
                ],
                true,
            ));
        }
    }
    let start = match exp.iter().position(|&(_, on)| on) {
        Some(s) => s,
        None => return Vec::new(),
    };
    exp.rotate_left(start);
    let mut poly: Vec<Pt> = vec![exp[0].0];
    let mut i = 1usize;
    while i < exp.len() {
        if exp[i].1 {
            poly.push(exp[i].0);
            i += 1;
        } else {
            let ctrl = exp[i].0;
            let end = exp[(i + 1) % exp.len()].0;
            let from = *poly.last().unwrap();
            subdivide_quad(from, ctrl, end, tol, 0, &mut poly);
            i += 2;
        }
    }
    cleanup_polygon(poly)
}

fn subdivide_quad(p0: Pt, c: Pt, p1: Pt, tol: f64, depth: usize, out: &mut Vec<Pt>) {
    let chord = sub2(p1, p0);
    let chord_len = dot2(chord, chord).sqrt();
    let flat = if chord_len < 1e-15 {
        dot2(sub2(c, p0), sub2(c, p0)).sqrt()
    } else {
        cross2(chord, sub2(c, p0)).abs() / chord_len
    };
    if flat <= tol || depth >= 14 {
        out.push(p1);
        return;
    }
    let mid = |a: Pt, b: Pt| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    let (q0, q1) = (mid(p0, c), mid(c, p1));
    let m = mid(q0, q1);
    subdivide_quad(p0, q0, m, tol, depth + 1, out);
    subdivide_quad(m, q1, p1, tol, depth + 1, out);
}

/// Buang titik duplikat berurutan, penutup yang sama dengan awal, dan
/// titik kolinear di tengah segmen lurus.
fn cleanup_polygon(mut poly: Vec<Pt>) -> Vec<Pt> {
    poly.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12);
    if poly.len() > 1 {
        let (f, l) = (poly[0], poly[poly.len() - 1]);
        if (f[0] - l[0]).abs() < 1e-12 && (f[1] - l[1]).abs() < 1e-12 {
            poly.pop();
        }
    }
    let mut changed = true;
    while changed && poly.len() > 3 {
        changed = false;
        let n = poly.len();
        for i in 0..n {
            let (a, b, c) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
            let (u, v) = (sub2(b, a), sub2(c, b));
            let (lu, lv) = (dot2(u, u).sqrt(), dot2(v, v).sqrt());
            if lu > 0.0
                && lv > 0.0
                && cross2(u, v).abs() <= 1e-9 * lu * lv
                && dot2(u, v) > 0.0
            {
                poly.remove(i);
                changed = true;
                break;
            }
        }
    }
    poly
}

fn point_on_segment(p: Pt, a: Pt, b: Pt, eps: f64) -> bool {
    let (u, v) = (sub2(b, a), sub2(p, a));
    if cross2(u, v).abs() > eps {
        return false;
    }
    let d = dot2(v, u);
    d >= -eps && d <= dot2(u, u) + eps
}

/// Ray casting; titik tepat di tepi dianggap di dalam.
fn point_in_polygon(p: Pt, poly: &[Pt]) -> bool {
    let n = poly.len();
    for i in 0..n {
        if point_on_segment(p, poly[i], poly[(i + 1) % n], 1e-12) {
            return true;
        }
    }
    let mut inside = false;
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) {
            let x = a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if p[0] < x {
                inside = !inside;
            }
        }
    }
    inside
}

/// Apakah segmen p1-p2 (jembatan lubang) terhalang segmen p3-p4?
/// Sentuhan tepat di ujung jembatan (p1/p2) boleh; selain itu tidak.
fn segment_blocked(p1: Pt, p2: Pt, p3: Pt, p4: Pt, eps: f64) -> bool {
    let eq = |a: Pt, b: Pt| (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12;
    if (eq(p1, p3) && eq(p2, p4)) || (eq(p1, p4) && eq(p2, p3)) {
        return true; // jembatan menempel persis di tepi yang sudah ada
    }
    let o1 = cross2(sub2(p2, p1), sub2(p3, p1));
    let o2 = cross2(sub2(p2, p1), sub2(p4, p1));
    let o3 = cross2(sub2(p4, p3), sub2(p1, p3));
    let o4 = cross2(sub2(p4, p3), sub2(p2, p3));
    if ((o1 > eps && o2 < -eps) || (o1 < -eps && o2 > eps))
        && ((o3 > eps && o4 < -eps) || (o3 < -eps && o4 > eps))
    {
        return true; // berpotongan sejati
    }
    // Sentuhan/kolinear: ujung segmen lain di tengah jembatan menghalangi,
    // begitu pula ujung jembatan di tengah segmen lain (kecuali berimpit
    // dengan ujung segmen itu).
    if point_on_segment(p3, p1, p2, eps) && !eq(p3, p1) && !eq(p3, p2) {
        return true;
    }
    if point_on_segment(p4, p1, p2, eps) && !eq(p4, p1) && !eq(p4, p2) {
        return true;
    }
    if point_on_segment(p1, p3, p4, eps) && !eq(p1, p3) && !eq(p1, p4) {
        return true;
    }
    if point_on_segment(p2, p3, p4, eps) && !eq(p2, p3) && !eq(p2, p4) {
        return true;
    }
    false
}

/// Apakah kontur `inner` benar-benar terkandung di dalam `outer`:
/// semua titiknya di dalam/di tepi dan tidak ada tepi yang berpotongan
/// sejati. Kontur yang tumpang-tindih sebagian (umum di glyph seperti
/// '#', '$', komponen komposit yang menempel) bukan lubang.
fn contour_contained(inner: &[Pt], outer: &[Pt]) -> bool {
    if !inner.iter().all(|&p| point_in_polygon(p, outer)) {
        return false;
    }
    let proper_cross = |a: Pt, b: Pt, c: Pt, d: Pt| -> bool {
        let o1 = cross2(sub2(b, a), sub2(c, a));
        let o2 = cross2(sub2(b, a), sub2(d, a));
        let o3 = cross2(sub2(d, c), sub2(a, c));
        let o4 = cross2(sub2(d, c), sub2(b, c));
        let eps = 1e-12;
        ((o1 > eps && o2 < -eps) || (o1 < -eps && o2 > eps))
            && ((o3 > eps && o4 < -eps) || (o3 < -eps && o4 > eps))
    };
    for i in 0..inner.len() {
        let (a, b) = (inner[i], inner[(i + 1) % inner.len()]);
        for j in 0..outer.len() {
            let (c, d) = (outer[j], outer[(j + 1) % outer.len()]);
            if proper_cross(a, b, c, d) {
                return false;
            }
        }
    }
    true
}

/// Triangulasi polygon CCW dengan lubang CW (ear clipping + hole bridging).
/// Mengembalikan (semua titik, segitiga sebagai indeks ke titik itu).
fn triangulate(
    outer: &[Pt],
    holes: &[Vec<Pt>],
) -> Result<(Vec<Pt>, Vec<[usize; 3]>), String> {
    let mut points: Vec<Pt> = outer.to_vec();
    let mut hole_rings: Vec<Vec<usize>> = Vec::new();
    for hole in holes {
        let base = points.len();
        points.extend_from_slice(hole);
        hole_rings.push((base..base + hole.len()).collect());
    }
    let diag = {
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for p in &points {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        dot2(sub2(hi, lo), sub2(hi, lo)).sqrt().max(1e-12)
    };
    let eps_area = diag * diag * 1e-12;
    let mut ring: Vec<usize> = (0..outer.len()).collect();
    // Jembatani lubang satu per satu, yang paling kanan duluan.
    let mut order: Vec<usize> = (0..hole_rings.len()).collect();
    order.sort_by(|&a, &b| {
        let max_x = |r: &Vec<usize>| r.iter().map(|&i| points[i][0]).fold(f64::MIN, f64::max);
        max_x(&hole_rings[b]).partial_cmp(&max_x(&hole_rings[a])).unwrap()
    });
    let mut bridged = vec![false; hole_rings.len()];
    for &hi in &order {
        let hole = &hole_rings[hi];
        // Titik lubang paling kanan (lalu paling atas) sebagai jangkar.
        let h_pos = (0..hole.len())
            .max_by(|&a, &b| {
                let (pa, pb) = (points[hole[a]], points[hole[b]]);
                pa[0]
                    .partial_cmp(&pb[0])
                    .unwrap()
                    .then(pa[1].partial_cmp(&pb[1]).unwrap())
            })
            .unwrap();
        let h_idx = hole[h_pos];
        let h_pt = points[h_idx];
        // Kandidat titik tujuan di ring gabungan, terdekat duluan.
        let mut cand: Vec<usize> = (0..ring.len()).collect();
        cand.sort_by(|&a, &b| {
            let d = |i: usize| dot2(sub2(points[ring[i]], h_pt), sub2(points[ring[i]], h_pt));
            d(a).partial_cmp(&d(b)).unwrap()
        });
        let mut chosen: Option<usize> = None;
        'candidates: for &v_pos in &cand {
            let v_pt = points[ring[v_pos]];
            if (v_pt[0] - h_pt[0]).abs() < 1e-12 && (v_pt[1] - h_pt[1]).abs() < 1e-12 {
                continue;
            }
            // Titik tengah jembatan harus di dalam material.
            let mid = [(h_pt[0] + v_pt[0]) / 2.0, (h_pt[1] + v_pt[1]) / 2.0];
            if !point_in_polygon(mid, outer) {
                continue;
            }
            if holes.iter().any(|hole_poly| {
                point_in_polygon(mid, hole_poly)
                    && !hole_poly
                        .iter()
                        .enumerate()
                        .any(|(i, &a)| point_on_segment(mid, a, hole_poly[(i + 1) % hole_poly.len()], eps_area))
            }) {
                continue;
            }
            // Jembatan tidak boleh memotong tepi ring gabungan...
            for i in 0..ring.len() {
                let (a, b) = (points[ring[i]], points[ring[(i + 1) % ring.len()]]);
                if segment_blocked(h_pt, v_pt, a, b, eps_area) {
                    continue 'candidates;
                }
            }
            // ...dan tidak boleh memotong lubang lain yang belum terjembatani
            // (lubang ini sendiri: tepi yang menempel di jangkar boleh).
            for (hj, other) in hole_rings.iter().enumerate() {
                if bridged[hj] {
                    continue;
                }
                for i in 0..other.len() {
                    let (a, b) = (points[other[i]], points[other[(i + 1) % other.len()]]);
                    if segment_blocked(h_pt, v_pt, a, b, eps_area) {
                        continue 'candidates;
                    }
                }
            }
            chosen = Some(v_pos);
            break;
        }
        let v_pos = chosen.ok_or("tidak bisa menjembatani lubang glyph ke kontur luar")?;
        let v_idx = ring[v_pos];
        // Sisipkan: ... V, H, (isi lubang dari H), H, V, ...
        let rotated: Vec<usize> = (0..hole.len()).map(|k| hole[(h_pos + k) % hole.len()]).collect();
        let mut new_ring: Vec<usize> = Vec::with_capacity(ring.len() + hole.len() + 2);
        new_ring.extend_from_slice(&ring[..=v_pos]);
        new_ring.extend_from_slice(&rotated);
        new_ring.push(h_idx);
        new_ring.push(v_idx);
        new_ring.extend_from_slice(&ring[v_pos + 1..]);
        ring = new_ring;
        bridged[hi] = true;
    }
    // Ear clipping atas ring gabungan (CCW, lubang sudah menyatu).
    let expected_area = signed_area(outer)
        - holes.iter().map(|h| signed_area(h).abs()).sum::<f64>();
    let mut tris: Vec<[usize; 3]> = Vec::new();
    let mut guard = 0usize;
    while ring.len() > 3 {
        guard += 1;
        if guard > 100_000 {
            return Err("triangulasi glyph tidak konvergen".into());
        }
        let n = ring.len();
        let mut progressed = false;
        // Dua mode: mode 0 titik di tepi segitiga menghalangi ear,
        // mode 1 (cadangan) hanya titik yang benar-benar di dalam.
        for mode in 0..2 {
            for i in 0..n {
                let (ia, ib, ic) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
                let (a, b, c) = (points[ia], points[ib], points[ic]);
                let cr = cross2(sub2(b, a), sub2(c, b));
                if cr <= eps_area {
                    // Titik kolinear di tengah a-c: buang tanpa segitiga.
                    if mode == 0
                        && cr.abs() <= eps_area
                        && dot2(sub2(b, a), sub2(b, c)) <= 0.0
                        && ia != ic
                    {
                        // Segitiga degenerat (luas ~0) tetap diterbitkan
                        // supaya tepi batas a-b dan b-c berpasangan dengan
                        // dinding samping; membuang vertex begitu saja
                        // meninggalkan edge terbuka.
                        if ia != ib && ib != ic && ia != ic {
                            tris.push([ia, ib, ic]);
                        }
                        ring.remove(i);
                        progressed = true;
                        break;
                    }
                    continue;
                }
                let mut blocked = false;
                for j in 0..n {
                    if j == i || j == (i + n - 1) % n || j == (i + 1) % n {
                        continue;
                    }
                    let p = points[ring[j]];
                    let eq = |q: Pt| (p[0] - q[0]).abs() < 1e-12 && (p[1] - q[1]).abs() < 1e-12;
                    if eq(a) || eq(b) || eq(c) {
                        continue; // duplikat jembatan
                    }
                    let s1 = cross2(sub2(b, a), sub2(p, a));
                    let s2 = cross2(sub2(c, b), sub2(p, b));
                    let s3 = cross2(sub2(a, c), sub2(p, c));
                    let inside = if mode == 0 {
                        s1 >= -eps_area && s2 >= -eps_area && s3 >= -eps_area
                    } else {
                        s1 > eps_area && s2 > eps_area && s3 > eps_area
                    };
                    if inside {
                        blocked = true;
                        break;
                    }
                }
                if !blocked {
                    tris.push([ia, ib, ic]);
                    ring.remove(i);
                    progressed = true;
                    break;
                }
            }
            if progressed {
                break;
            }
        }
        if !progressed {
            return Err("triangulasi glyph gagal: tidak ada ear yang valid".into());
        }
    }
    if ring.len() == 3 {
        let (a, b, c) = (points[ring[0]], points[ring[1]], points[ring[2]]);
        if cross2(sub2(b, a), sub2(c, a)) <= eps_area {
            return Err("triangulasi glyph gagal: segitiga akhir degenerat".into());
        }
        tris.push([ring[0], ring[1], ring[2]]);
    }
    let tri_area: f64 = tris
        .iter()
        .map(|t| cross2(sub2(points[t[1]], points[t[0]]), sub2(points[t[2]], points[t[0]])) / 2.0)
        .sum();
    if (tri_area - expected_area).abs() > 1e-6 * expected_area.abs().max(1.0) + eps_area {
        return Err(format!(
            "triangulasi glyph tidak konsisten: luas segitiga {:.6} vs polygon {:.6}",
            tri_area, expected_area
        ));
    }
    Ok((points, tris))
}

/// Extrude satu grup kontur (luar CCW + lubang CW) ke dalam mesh,
/// z dari 0 (belakang) ke `depth` (depan). Vertex di-weld per grup
/// berdasarkan koordinat persis supaya duplikat jembatan menyatu dan
/// audit manifold tertutup.
fn extrude_group(
    mesh: &mut Mesh,
    group: u32,
    outer: &[Pt],
    holes: &[Vec<Pt>],
    depth: f64,
) -> Result<(), String> {
    let (points, tris) = triangulate(outer, holes)?;
    let mut weld: HashMap<(u64, u64, u64), u32> = HashMap::new();
    let mut vert = |mesh: &mut Mesh, p: Pt, z: f64| -> u32 {
        let key = (p[0].to_bits(), p[1].to_bits(), z.to_bits());
        if let Some(&i) = weld.get(&key) {
            return i;
        }
        let i = mesh.push_vert([p[0], p[1], z]);
        weld.insert(key, i);
        i
    };
    // Muka depan (+z) dan belakang (-z, winding dibalik).
    for t in &tris {
        let f: Vec<u32> = t.iter().map(|&i| vert(mesh, points[i], depth)).collect();
        mesh.push_face(f[0], f[1], f[2], group);
        let bk: Vec<u32> = t.iter().map(|&i| vert(mesh, points[i], 0.0)).collect();
        mesh.push_face(bk[0], bk[2], bk[1], group);
    }
    // Dinding samping per tepi kontur asli (bukan tepi jembatan).
    let mut wall = |mesh: &mut Mesh, ring_pts: &[Pt]| {
        let n = ring_pts.len();
        for i in 0..n {
            let (p, q) = (ring_pts[i], ring_pts[(i + 1) % n]);
            let fp = vert(mesh, p, depth);
            let fq = vert(mesh, q, depth);
            let bq = vert(mesh, q, 0.0);
            let bp = vert(mesh, p, 0.0);
            mesh.push_face(fp, bp, bq, group);
            mesh.push_face(fp, bq, fq, group);
        }
    };
    wall(mesh, outer);
    for hole in holes {
        wall(mesh, hole);
    }
    Ok(())
}

/// Satu glyph (kontur dalam koordinat output) -> solid-solid di mesh.
fn extrude_glyph(
    mesh: &mut Mesh,
    group: u32,
    contours: Vec<Vec<Pt>>,
    depth: f64,
) -> Result<(), String> {
    let polys: Vec<Vec<Pt>> = contours
        .into_iter()
        .filter(|p| p.len() >= 3 && signed_area(p).abs() > 1e-15)
        .collect();
    if polys.is_empty() {
        return Ok(());
    }
    // Kedalaman nesting: genap = kontur luar, ganjil = lubang.
    let depth_of: Vec<usize> = (0..polys.len())
        .map(|i| {
            (0..polys.len())
                .filter(|&j| j != i && contour_contained(&polys[i], &polys[j]))
                .count()
        })
        .collect();
    let mut is_outer: Vec<bool> = depth_of.iter().map(|d| d % 2 == 0).collect();
    // Lubang yang tidak menemukan induknya diperlakukan sebagai kontur luar.
    let mut parent: Vec<Option<usize>> = vec![None; polys.len()];
    for i in 0..polys.len() {
        if is_outer[i] {
            continue;
        }
        let mut best: Option<usize> = None;
        for j in 0..polys.len() {
            if is_outer[j]
                && depth_of[j] + 1 == depth_of[i]
                && contour_contained(&polys[i], &polys[j])
                && best.map_or(true, |b| {
                    signed_area(&polys[j]).abs() < signed_area(&polys[b]).abs()
                })
            {
                best = Some(j);
            }
        }
        match best {
            Some(j) => parent[i] = Some(j),
            None => is_outer[i] = true,
        }
    }
    for i in 0..polys.len() {
        if !is_outer[i] {
            continue;
        }
        let mut outer = polys[i].clone();
        if signed_area(&outer) < 0.0 {
            outer.reverse();
        }
        let mut holes: Vec<Vec<Pt>> = Vec::new();
        for j in 0..polys.len() {
            if parent[j] == Some(i) {
                let mut hole = polys[j].clone();
                if signed_area(&hole) > 0.0 {
                    hole.reverse();
                }
                holes.push(hole);
            }
        }
        extrude_group(mesh, group, &outer, &holes, depth)?;
    }
    Ok(())
}

/// Buat mesh teks 3D dari font TTF.
///
/// - `name`: nama grup face di mesh (kosong -> `"teks"`).
/// - `font_bytes`: isi file `.ttf` (atau `.ttc`, font pertama dipakai).
/// - `height`: ukuran em dalam satuan dunia (glyph kapital kira-kira
///   0,7×`height`); baseline di y=0, teks mulai di x=0, `\n` ganti baris
///   ke bawah sebesar line height font, `\t` = 4 spasi.
/// - `depth`: ketebalan extrude sumbu z dari 0 ke `depth`
///   (negatif = ke arah -z, winding tetap keluar).
///
/// Karakter tanpa glyph memakai `.notdef`. Error bila teks tidak
/// menghasilkan outline sama sekali (mis. hanya spasi).
pub fn text_ttf_mesh(
    name: &str,
    font_bytes: &[u8],
    text: &str,
    height: f64,
    depth: f64,
) -> Result<Mesh, String> {
    if !height.is_finite() || height <= 0.0 {
        return Err(format!("height teks harus positif, dapat {}", height));
    }
    if !depth.is_finite() || depth == 0.0 {
        return Err(format!("depth teks harus bukan nol, dapat {}", depth));
    }
    if text.chars().count() > 100_000 {
        return Err("teks terlalu panjang (batas 100000 karakter)".into());
    }
    let font = Font::parse(font_bytes)?;
    let scale = height / font.units_per_em;
    let tol = height * 0.0012;
    let mut line_height = (font.ascender - font.descender + font.line_gap) * scale;
    if !(line_height > 0.0) {
        line_height = height * 1.2;
    }
    let space_advance = font
        .cmap
        .lookup(' ' as u32)
        .map(|gid| font.advance(gid) * scale)
        .unwrap_or(height * 0.25);
    let group_name = if name.is_empty() { "teks" } else { name };
    let mut mesh = Mesh::new(group_name);
    let group = 0u32;
    let (mut pen_x, mut pen_y) = (0.0f64, 0.0f64);
    for ch in text.chars() {
        match ch {
            '\n' => {
                pen_x = 0.0;
                pen_y -= line_height;
                continue;
            }
            '\r' => continue,
            '\t' => {
                pen_x += 4.0 * space_advance;
                continue;
            }
            _ => {}
        }
        let gid = font
            .cmap
            .lookup(ch as u32)
            .filter(|&g| g < font.num_glyphs)
            .unwrap_or(0);
        let contours = font.outline(gid, 0, &mut Vec::new())?;
        if !contours.is_empty() {
            let polys: Vec<Vec<Pt>> = contours
                .iter()
                .map(|contour| {
                    let placed: Vec<(Pt, bool)> = contour
                        .iter()
                        .map(|&(p, on)| {
                            ([pen_x + p[0] * scale, pen_y + p[1] * scale], on)
                        })
                        .collect();
                    flatten_contour(&placed, tol)
                })
                .collect();
            extrude_glyph(&mut mesh, group, polys, depth)
                .map_err(|e| format!("glyph {:?} (gid {}): {}", ch, gid, e))?;
        }
        pen_x += font.advance(gid) * scale;
    }
    if mesh.faces.is_empty() {
        return Err("teks tidak menghasilkan outline (kosong/hanya spasi?)".into());
    }
    if depth < 0.0 {
        mesh.flip();
    }
    Ok(mesh)
}

/// Rasterisasi satu baris teks TTF jadi mask cakupan (coverage
/// 0..1) untuk subtitle: `(lebar, tinggi, mask baris dari atas)`.
/// `px_height` = ukuran em piksel. Fill even-odd atas kontur
/// outline yang di-flatten, supersample 2x2 per piksel.
/// Baseline di ascender dari atas; descender ikut terpotong
/// bila melebihi kotak ascender-descender.
pub fn rasterize_text_ttf(font_bytes: &[u8], text: &str,
                          px_height: f64)
    -> Result<(usize, usize, Vec<f64>), String> {
    if !px_height.is_finite() || px_height <= 0.0 {
        return Err(format!("px_height harus positif, dapat {}",
                           px_height));
    }
    let font = Font::parse(font_bytes)?;
    let scale = px_height / font.units_per_em;
    let tol = font.units_per_em * 0.0012;
    // Kumpulkan poligon semua glyph dalam koordinat piksel
    // (x kanan, y atas dari baseline).
    let mut polys: Vec<Vec<Pt>> = Vec::new();
    let mut pen_x = 0.0f64;
    for ch in text.chars() {
        if ch == '\t' {
            pen_x += px_height * 0.25 * 4.0;
            continue;
        }
        let gid = font.cmap.lookup(ch as u32)
            .filter(|&g| g < font.num_glyphs).unwrap_or(0);
        for contour in font.outline(gid, 0, &mut Vec::new())? {
            let placed: Vec<(Pt, bool)> = contour.iter()
                .map(|&(p, on)| ([
                    pen_x + p[0] * scale, p[1] * scale], on))
                .collect();
            let poly = flatten_contour(&placed, tol * scale);
            if poly.len() >= 3 { polys.push(poly); }
        }
        pen_x += font.advance(gid) * scale;
    }
    let width = (pen_x.ceil() as usize).max(1);
    let asc = font.ascender * scale;
    let height = (((font.ascender - font.descender) * scale)
        .ceil() as usize).max(1);
    let mut mask = vec![0.0; width * height];
    for y in 0..height {
        for x in 0..width {
            let mut cover = 0.0;
            for sy in 0..2 { for sx in 0..2 {
                // Titik sampel: y piksel dari atas -> koordinat
                // font (baseline asc dari atas).
                let p = [x as f64 + 0.25 + 0.5 * sx as f64,
                         asc - (y as f64 + 0.25 + 0.5 * sy as f64)];
                let mut inside = false;
                for poly in &polys {
                    if point_in_polygon(p, poly) { inside = !inside; }
                }
                if inside { cover += 0.25; }
            } }
            mask[y * width + x] = cover;
        }
    }
    Ok((width, height, mask))
}

// ============================================================ GSUB/GPOS
//
// Perbaikan putaran 4: shaping dasar OpenType dari tabel font
// sendiri (bukan hardcode codepoint ligature U+FB00.. seperti
// `perbaikan3::text_ttf_mesh_kerned`):
// - GSUB lookup type 4 (LigatureSubst format 1) dari lookup yang
//   dirujuk fitur liga/dlig/rlig/clig/hlig: urutan glyph komponen
//   -> glyph ligature asli font.
// - GPOS lookup type 2 (PairPos format 1 = pasangan eksplisit,
//   format 2 = kelas glyph) dari fitur kern: penyesuaian
//   xAdvance glyph pertama + xPlacement glyph kedua, satuan font.
//   Tabel `kern` format 0 dipakai sebagai fallback pasangan yang
//   tidak ada di GPOS.
// Batasan jujur: tanpa pemilihan script/bahasa (semua lookup fitur
// di atas digabung; urutan glyph yang cocok persis saja yang
// berubah), tanpa lookup type lain (single/multiple/alternate/
// contextual, mark positioning), tanpa shaping skrip kompleks
// (Arab/Indic tetap tidak dibentuk), arah selalu kiri-ke-kanan.

/// Tabel kelas PairPos format 2 yang sudah diparse.
#[derive(Clone, Debug, Default)]
struct GposClassTable {
    coverage: Vec<u16>,
    class1: HashMap<u16, u16>,
    class2: HashMap<u16, u16>,
    /// records[class1][class2] = (xAdvance1, xPlacement2).
    records: Vec<Vec<(i32, i32)>>,
}

/// Hasil parse shaping GSUB/GPOS/kern sebuah font.
#[derive(Clone, Debug, Default)]
pub struct TtfShaping {
    pub has_gsub: bool,
    pub has_gpos: bool,
    pub has_kern_table: bool,
    /// Aturan ligature: (urutan glyph komponen, glyph ligature),
    /// terurut komponen terpanjang dulu untuk pencocokan greedy.
    pub ligatures: Vec<(Vec<u16>, u16)>,
    /// Pasangan GPOS format 1: (gid1, gid2) -> (xAdvance1,
    /// xPlacement2) satuan font.
    pub gpos_pairs: HashMap<(u16, u16), (i32, i32)>,
    /// Pasangan tabel kern format 0 (fallback): nilai xAdvance.
    pub kern_pairs: HashMap<(u16, u16), i32>,
    gpos_classes: Vec<GposClassTable>,
}

impl TtfShaping {
    /// Jumlah tabel PairPos format 2 (kelas) yang diparse.
    pub fn gpos_class_tables(&self) -> usize {
        self.gpos_classes.len()
    }
    /// Penyesuaian kerning pasangan glyph dari GPOS (format 1
    /// dulu, lalu format 2 kelas): (xAdvance glyph pertama,
    /// xPlacement glyph kedua) satuan font. None bila GPOS tidak
    /// mengatur pasangan ini.
    pub fn gpos_pair(&self, a: u16, b: u16) -> Option<(i32, i32)> {
        if let Some(&v) = self.gpos_pairs.get(&(a, b)) {
            return Some(v);
        }
        for t in &self.gpos_classes {
            if !t.coverage.contains(&a) { continue; }
            let c1 = t.class1.get(&a).copied().unwrap_or(0) as usize;
            let c2 = t.class2.get(&b).copied().unwrap_or(0) as usize;
            if let Some(v) = t.records.get(c1)
                .and_then(|row| row.get(c2)) {
                if *v != (0, 0) { return Some(*v); }
            }
        }
        None
    }
    /// Kerning pasangan: GPOS bila ada, selain itu tabel kern.
    /// Mengembalikan (xAdvance1, xPlacement2, dari_gpos).
    pub fn kern_pair(&self, a: u16, b: u16)
        -> Option<(i32, i32, bool)> {
        if let Some((xa, xp)) = self.gpos_pair(a, b) {
            return Some((xa, xp, true));
        }
        self.kern_pairs.get(&(a, b))
            .map(|&v| (v, 0, false))
    }
    /// Cocokkan ligature terpanjang di awal `gids`; mengembalikan
    /// (jumlah glyph komponen yang dikonsumsi, glyph ligature).
    pub fn match_ligature(&self, gids: &[u16])
        -> Option<(usize, u16)> {
        self.ligatures.iter()
            .find(|(comp, _)| comp.len() <= gids.len()
                && gids[..comp.len()] == comp[..])
            .map(|(comp, lig)| (comp.len(), *lig))
    }
}

/// Direktori tabel sfnt (TTC: font pertama). Tidak menuntut tabel
/// glyf dsb. supaya parser shaping bisa diuji data sintetik dan
/// dipakai melaporkan isi font apa adanya.
fn sfnt_tables(data: &[u8])
    -> Result<HashMap<[u8; 4], (usize, usize)>, String> {
    if data.len() < 12 {
        return Err("file font terlalu pendek".into());
    }
    let base = if &data[0..4] == b"ttcf" {
        be_u32(data, 12)? as usize
    } else { 0 };
    let n = be_u16(data, base + 4)? as usize;
    let mut tables = HashMap::new();
    for i in 0..n {
        let rec = base + 12 + i * 16;
        let tag: [u8; 4] = data.get(rec..rec + 4)
            .ok_or("direktori tabel font terpotong")?
            .try_into().unwrap();
        let off = be_u32(data, rec + 8)? as usize;
        let len = be_u32(data, rec + 12)? as usize;
        if off.checked_add(len).map_or(true, |e| e > data.len()) {
            return Err(format!("tabel {} melewati akhir file",
                String::from_utf8_lossy(&tag)));
        }
        tables.insert(tag, (off, len));
    }
    Ok(tables)
}

/// Daftar tag tabel font (untuk laporan/diagnostik).
pub fn ttf_table_tags(font: &[u8]) -> Result<Vec<String>, String> {
    let mut tags: Vec<String> = sfnt_tables(font)?.keys()
        .map(|t| String::from_utf8_lossy(t).into_owned()).collect();
    tags.sort();
    Ok(tags)
}

fn ot_u16(d: &[u8], o: usize) -> Option<u16> {
    d.get(o..o + 2)
        .map(|s| u16::from_be_bytes(s.try_into().unwrap()))
}

/// Coverage format 1/2 -> glyph terurut sesuai indeks coverage.
fn parse_coverage(d: &[u8], o: usize) -> Vec<u16> {
    let mut out = Vec::new();
    match ot_u16(d, o) {
        Some(1) => {
            let n = ot_u16(d, o + 2).unwrap_or(0) as usize;
            for i in 0..n.min(65536) {
                if let Some(g) = ot_u16(d, o + 4 + i * 2) {
                    out.push(g);
                }
            }
        }
        Some(2) => {
            let n = ot_u16(d, o + 2).unwrap_or(0) as usize;
            for i in 0..n.min(65536) {
                let r = o + 4 + i * 6;
                let (Some(start), Some(end), Some(_idx)) = (
                    ot_u16(d, r), ot_u16(d, r + 2), ot_u16(d, r + 4))
                else { continue };
                if end < start { continue; }
                for g in start..=end {
                    out.push(g);
                    if out.len() > 65536 { return out; }
                }
            }
        }
        _ => {}
    }
    out
}

/// ClassDef format 1/2 -> peta gid -> kelas (kelas 0 implisit).
fn parse_class_def(d: &[u8], o: usize) -> HashMap<u16, u16> {
    let mut out = HashMap::new();
    match ot_u16(d, o) {
        Some(1) => {
            let start = ot_u16(d, o + 2).unwrap_or(0);
            let n = ot_u16(d, o + 4).unwrap_or(0) as usize;
            for i in 0..n.min(65536) {
                if let Some(c) = ot_u16(d, o + 6 + i * 2) {
                    if c != 0 {
                        out.insert(start.wrapping_add(i as u16), c);
                    }
                }
            }
        }
        Some(2) => {
            let n = ot_u16(d, o + 2).unwrap_or(0) as usize;
            for i in 0..n.min(65536) {
                let r = o + 4 + i * 6;
                let (Some(start), Some(end), Some(c)) = (
                    ot_u16(d, r), ot_u16(d, r + 2), ot_u16(d, r + 4))
                else { continue };
                if end < start || c == 0 { continue; }
                for g in start..=end {
                    out.insert(g, c);
                    if out.len() > 200_000 { return out; }
                }
            }
        }
        _ => {}
    }
    out
}

/// Indeks lookup yang dirujuk fitur bertag salah satu dari `tags`
/// di tabel GSUB/GPOS berawal di `base`; kosong bila tidak ada
/// fitur itu (pemanggil fallback ke semua lookup tipe sasaran).
fn feature_lookups(d: &[u8], base: usize, tags: &[&[u8; 4]])
    -> Vec<usize> {
    let mut out = Vec::new();
    // Header GSUB/GPOS 1.0: version(4) scriptList(2) featureList(2)
    // lookupList(2); versi 1.1 menambah featureVariations(4).
    let Some(fl_off) = ot_u16(d, base + 6) else { return out };
    if fl_off == 0 { return out; }
    let fl = base + fl_off as usize;
    let n = ot_u16(d, fl).unwrap_or(0) as usize;
    for i in 0..n.min(4096) {
        let rec = fl + 2 + i * 6;
        let Some(tag) = d.get(rec..rec + 4) else { continue };
        if !tags.iter().any(|t| *t == tag) { continue; }
        let Some(foff) = ot_u16(d, rec + 4) else { continue };
        let f = fl + foff as usize;
        let cnt = ot_u16(d, f + 2).unwrap_or(0) as usize;
        for j in 0..cnt.min(4096) {
            if let Some(idx) = ot_u16(d, f + 4 + j * 2) {
                let idx = idx as usize;
                if !out.contains(&idx) { out.push(idx); }
            }
        }
    }
    out
}

/// Offset absolut subtable-subtable lookup bertipe `want_type`
/// yang dipilih fitur `tags` (fallback: semua lookup tipe itu).
fn lookup_subtables(d: &[u8], base: usize, tags: &[&[u8; 4]],
                    want_type: u16) -> Vec<usize> {
    let mut out = Vec::new();
    let Some(ll_off) = ot_u16(d, base + 8) else { return out };
    if ll_off == 0 { return out; }
    let ll = base + ll_off as usize;
    let n = ot_u16(d, ll).unwrap_or(0) as usize;
    let chosen = feature_lookups(d, base, tags);
    for i in 0..n.min(8192) {
        if !chosen.is_empty() && !chosen.contains(&i) { continue; }
        let Some(loff) = ot_u16(d, ll + 2 + i * 2) else { continue };
        if loff == 0 { continue; }
        let l = ll + loff as usize;
        if ot_u16(d, l) != Some(want_type) { continue; }
        let cnt = ot_u16(d, l + 4).unwrap_or(0) as usize;
        for j in 0..cnt.min(8192) {
            if let Some(soff) = ot_u16(d, l + 6 + j * 2) {
                if soff != 0 { out.push(l + soff as usize); }
            }
        }
    }
    out
}

/// Baca ValueRecord: kembalikan (xPlacement, xAdvance) dan ukuran
/// byte record menurut valueFormat (8 bit field, masing-masing
/// satu i16/u16 bila bit menyala).
fn value_record(d: &[u8], o: usize, fmt: u16) -> (i32, i32, usize) {
    let mut at = o;
    let mut vals = [0i32; 8];
    for bit in 0..8 {
        if fmt & (1 << bit) != 0 {
            vals[bit] = ot_u16(d, at).map(|v| v as i16 as i32)
                .unwrap_or(0);
            at += 2;
        }
    }
    (vals[0], vals[2], at - o)
}

/// Parse shaping GSUB (ligature) + GPOS (PairPos) + kern font.
/// Font tanpa GSUB/GPOS bukan error: flag has_* false dan aturan
/// kosong, supaya pemanggil bisa melaporkan apa adanya.
pub fn ttf_shaping_info(font: &[u8]) -> Result<TtfShaping, String> {
    let tables = sfnt_tables(font)?;
    let mut sh = TtfShaping::default();
    // ---- GSUB ligature (lookup type 4, format 1)
    if let Some(&(base, _)) = tables.get(b"GSUB") {
        sh.has_gsub = true;
        for st in lookup_subtables(font, base,
            &[b"liga", b"dlig", b"rlig", b"clig", b"hlig"], 4) {
            if ot_u16(font, st) != Some(1) { continue; }
            let Some(cov_off) = ot_u16(font, st + 2) else { continue };
            let coverage = parse_coverage(font, st + cov_off as usize);
            let n_sets = ot_u16(font, st + 4).unwrap_or(0) as usize;
            for (i, &first) in coverage.iter().enumerate() {
                if i >= n_sets { break; }
                let Some(set_off) = ot_u16(font, st + 6 + i * 2)
                else { continue };
                if set_off == 0 { continue; }
                let set = st + set_off as usize;
                let n_lig = ot_u16(font, set).unwrap_or(0) as usize;
                for j in 0..n_lig.min(4096) {
                    let Some(lig_off) = ot_u16(font, set + 2 + j * 2)
                    else { continue };
                    if lig_off == 0 { continue; }
                    let lig = set + lig_off as usize;
                    let Some(lig_gid) = ot_u16(font, lig) else { continue };
                    let comp_count = ot_u16(font, lig + 2)
                        .unwrap_or(0) as usize;
                    if comp_count < 2 || comp_count > 16 { continue; }
                    let mut comp = vec![first];
                    let mut ok = true;
                    for k in 0..comp_count - 1 {
                        match ot_u16(font, lig + 4 + k * 2) {
                            Some(g) => comp.push(g),
                            None => { ok = false; break; }
                        }
                    }
                    if ok && !sh.ligatures.contains(&(comp.clone(), lig_gid)) {
                        sh.ligatures.push((comp, lig_gid));
                    }
                }
            }
        }
        sh.ligatures.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    }
    // ---- GPOS PairPos (lookup type 2, format 1 & 2)
    if let Some(&(base, _)) = tables.get(b"GPOS") {
        sh.has_gpos = true;
        for st in lookup_subtables(font, base, &[b"kern"], 2) {
            let fmt = ot_u16(font, st).unwrap_or(0);
            let Some(cov_off) = ot_u16(font, st + 2) else { continue };
            let coverage = parse_coverage(font, st + cov_off as usize);
            let vf1 = ot_u16(font, st + 4).unwrap_or(0);
            let vf2 = ot_u16(font, st + 6).unwrap_or(0);
            let size1 = value_record(font, 0, vf1).2;
            let size2 = value_record(font, 0, vf2).2;
            if fmt == 1 {
                let n_sets = ot_u16(font, st + 8).unwrap_or(0) as usize;
                for (i, &first) in coverage.iter().enumerate() {
                    if i >= n_sets { break; }
                    let Some(set_off) = ot_u16(font, st + 10 + i * 2)
                    else { continue };
                    if set_off == 0 { continue; }
                    let set = st + set_off as usize;
                    let n_pairs = ot_u16(font, set).unwrap_or(0) as usize;
                    for j in 0..n_pairs.min(65536) {
                        let rec = set + 2 + j * (2 + size1 + size2);
                        let Some(second) = ot_u16(font, rec)
                        else { continue };
                        let (_, xa1, _) =
                            value_record(font, rec + 2, vf1);
                        let (xp2, _, _) =
                            value_record(font, rec + 2 + size1, vf2);
                        if xa1 != 0 || xp2 != 0 {
                            sh.gpos_pairs
                                .entry((first, second))
                                .or_insert((xa1, xp2));
                        }
                    }
                }
            } else if fmt == 2 {
                let (Some(cd1_off), Some(cd2_off)) = (
                    ot_u16(font, st + 8), ot_u16(font, st + 10))
                else { continue };
                let class1_count = ot_u16(font, st + 12)
                    .unwrap_or(0) as usize;
                let class2_count = ot_u16(font, st + 14)
                    .unwrap_or(0) as usize;
                if class1_count > 1024 || class2_count > 1024 {
                    continue;
                }
                let mut records = Vec::with_capacity(class1_count);
                for c1 in 0..class1_count {
                    let mut row = Vec::with_capacity(class2_count);
                    for c2 in 0..class2_count {
                        let rec = st + 16
                            + (c1 * class2_count + c2) * (size1 + size2);
                        let (_, xa1, _) =
                            value_record(font, rec, vf1);
                        let (xp2, _, _) =
                            value_record(font, rec + size1, vf2);
                        row.push((xa1, xp2));
                    }
                    records.push(row);
                }
                sh.gpos_classes.push(GposClassTable {
                    coverage,
                    class1: parse_class_def(font, st + cd1_off as usize),
                    class2: parse_class_def(font, st + cd2_off as usize),
                    records,
                });
            }
        }
    }
    // ---- kern format 0 (fallback)
    if let Some(&(base, _)) = tables.get(b"kern") {
        sh.has_kern_table = true;
        // Versi 0 (Windows): u16 version, u16 nTables. Versi 1.0
        // Apple (u32 0x00010000) format subtable beda: dilewati.
        if ot_u16(font, base) == Some(0) {
            let n_sub = ot_u16(font, base + 2).unwrap_or(0) as usize;
            let mut off = base + 4;
            for _ in 0..n_sub.min(64) {
                let length = ot_u16(font, off + 2).unwrap_or(0) as usize;
                let coverage = ot_u16(font, off + 4).unwrap_or(0);
                if coverage >> 8 == 0 && length >= 14 {
                    let n_pairs = ot_u16(font, off + 6)
                        .unwrap_or(0) as usize;
                    for i in 0..n_pairs.min(65536) {
                        let o = off + 14 + i * 6;
                        if let (Some(l), Some(r), Some(v)) = (
                            ot_u16(font, o), ot_u16(font, o + 2),
                            ot_u16(font, o + 4)) {
                            sh.kern_pairs.insert((l, r), v as i16 as i32);
                        }
                    }
                }
                if length == 0 { break; }
                off += length;
            }
        }
    }
    Ok(sh)
}

/// Statistik [`text_ttf_mesh_shaped`].
#[derive(Clone, Debug, Default)]
pub struct TtfShapedStats {
    pub ligatures_applied: usize,
    pub gpos_pairs_applied: usize,
    pub kern_table_pairs_applied: usize,
    /// Lebar baris terpanjang hasil layout (satuan dunia).
    pub width: f64,
    /// Urutan glyph akhir sesudah ligature (semua baris).
    pub glyphs: Vec<u16>,
}

/// Mesh teks 3D dengan shaping GSUB ligature + kerning GPOS
/// (fallback tabel kern): teks -> glyph cmap -> ligature greedy
/// terpanjang dari GSUB -> layout advance hmtx + penyesuaian
/// GPOS/kern -> outline glyph asli (termasuk glyph ligature)
/// di-extrude seperti [`text_ttf_mesh`].
pub fn text_ttf_mesh_shaped(
    name: &str, font_bytes: &[u8], text: &str,
    height: f64, depth: f64,
) -> Result<(Mesh, TtfShapedStats), String> {
    if !height.is_finite() || height <= 0.0 {
        return Err(format!("height teks harus positif, dapat {}", height));
    }
    if !depth.is_finite() || depth == 0.0 {
        return Err(format!("depth teks harus bukan nol, dapat {}", depth));
    }
    if text.chars().count() > 100_000 {
        return Err("teks terlalu panjang (batas 100000 karakter)".into());
    }
    let font = Font::parse(font_bytes)?;
    let shaping = ttf_shaping_info(font_bytes)?;
    let scale = height / font.units_per_em;
    let tol = height * 0.0012;
    let mut line_height =
        (font.ascender - font.descender + font.line_gap) * scale;
    if !(line_height > 0.0) { line_height = height * 1.2; }
    let group_name = if name.is_empty() { "teks" } else { name };
    let mut mesh = Mesh::new(group_name);
    let mut stats = TtfShapedStats::default();
    let mut pen_y = 0.0f64;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        // Teks -> glyph (tab = 4 spasi, seperti text_ttf_mesh).
        let mut gids: Vec<u16> = Vec::new();
        for ch in line.chars() {
            if ch == '\t' {
                let sp = font.cmap.lookup(' ' as u32).unwrap_or(0);
                gids.extend([sp; 4]);
            } else {
                gids.push(font.cmap.lookup(ch as u32)
                    .filter(|&g| g < font.num_glyphs).unwrap_or(0));
            }
        }
        // Ligature greedy terpanjang.
        let mut shaped: Vec<u16> = Vec::new();
        let mut i = 0usize;
        while i < gids.len() {
            match shaping.match_ligature(&gids[i..]) {
                Some((consumed, lig)) if lig < font.num_glyphs => {
                    shaped.push(lig);
                    stats.ligatures_applied += 1;
                    i += consumed;
                }
                _ => {
                    shaped.push(gids[i]);
                    i += 1;
                }
            }
        }
        stats.glyphs.extend(shaped.iter().copied());
        // Layout + extrude.
        let mut pen_x = 0.0f64;
        for (idx, &gid) in shaped.iter().enumerate() {
            if idx > 0 {
                if let Some((_, xp2, _)) =
                    shaping.kern_pair(shaped[idx - 1], gid) {
                    // xPlacement glyph ini menggeser asal gambarnya
                    // (dan pen sesudahnya; aproksimasi jujur —
                    // GPOS murni tidak mengubah advance glyph ini).
                    pen_x += xp2 as f64 * scale;
                }
            }
            let contours = font.outline(gid, 0, &mut Vec::new())?;
            if !contours.is_empty() {
                let polys: Vec<Vec<Pt>> = contours.iter()
                    .map(|contour| {
                        let placed: Vec<(Pt, bool)> = contour.iter()
                            .map(|&(p, on)| {
                                ([pen_x + p[0] * scale,
                                  pen_y + p[1] * scale], on)
                            }).collect();
                        flatten_contour(&placed, tol)
                    }).collect();
                extrude_glyph(&mut mesh, 0, polys, depth)
                    .map_err(|e| format!("glyph gid {}: {}", gid, e))?;
            }
            pen_x += font.advance(gid) * scale;
            if let Some(&next) = shaped.get(idx + 1) {
                if let Some((xa1, _, from_gpos)) =
                    shaping.kern_pair(gid, next) {
                    pen_x += xa1 as f64 * scale;
                    if from_gpos {
                        stats.gpos_pairs_applied += 1;
                    } else {
                        stats.kern_table_pairs_applied += 1;
                    }
                }
            }
        }
        stats.width = stats.width.max(pen_x);
        pen_y -= line_height;
    }
    if mesh.faces.is_empty() {
        return Err("teks tidak menghasilkan outline \
                    (kosong/hanya spasi?)".into());
    }
    if depth < 0.0 { mesh.flip(); }
    Ok((mesh, stats))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::audit;
    use crate::render::encode_png;

    fn approx(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    /// PNG buatan tangan dengan zlib blok *stored* (tanpa kompresi).
    fn make_png(
        w: u32,
        h: u32,
        bit_depth: u8,
        color: u8,
        interlace: u8,
        extra: &[(&[u8; 4], Vec<u8>)],
        raw_scanlines: &[u8],
    ) -> Vec<u8> {
        fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(data);
            let mut crc_data = kind.to_vec();
            crc_data.extend_from_slice(data);
            out.extend_from_slice(&crc32(&crc_data).to_be_bytes());
        }
        let mut zlib = vec![0x78u8, 0x01];
        let mut rest = raw_scanlines;
        loop {
            let take = rest.len().min(65535);
            let last = take == rest.len();
            zlib.push(if last { 1 } else { 0 });
            zlib.extend_from_slice(&(take as u16).to_le_bytes());
            zlib.extend_from_slice(&(!(take as u16)).to_le_bytes());
            zlib.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            if last {
                break;
            }
        }
        zlib.extend_from_slice(&adler32(raw_scanlines).to_be_bytes());
        let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[bit_depth, color, 0, 0, interlace]);
        chunk(&mut out, b"IHDR", &ihdr);
        for (kind, data) in extra {
            chunk(&mut out, kind, data);
        }
        chunk(&mut out, b"IDAT", &zlib);
        chunk(&mut out, b"IEND", &[]);
        out
    }

    /// Terapkan filter PNG (arah encode) ke baris-baris mentah.
    fn apply_filters(rows: &[Vec<u8>], bpp: usize, filters: &[u8]) -> Vec<u8> {
        let mut raw = Vec::new();
        for (y, row) in rows.iter().enumerate() {
            let f = filters[y % filters.len()];
            raw.push(f);
            for i in 0..row.len() {
                let a = if i >= bpp { row[i - bpp] } else { 0 } as i32;
                let b = if y > 0 { rows[y - 1][i] } else { 0 } as i32;
                let c = if y > 0 && i >= bpp { rows[y - 1][i - bpp] } else { 0 } as i32;
                let pred = match f {
                    0 => 0,
                    1 => a,
                    2 => b,
                    3 => (a + b) / 2,
                    _ => paeth(a, b, c),
                };
                raw.push(row[i].wrapping_sub(pred as u8));
            }
        }
        raw
    }

    #[test]
    fn png_roundtrip_encoder_render_fixed_huffman() {
        // encode_png milik render.rs: RGB 8-bit, filter Sub, DEFLATE
        // fixed-Huffman + LZ77. Decoder harus membacanya persis.
        let (w, h) = (37usize, 23usize);
        let mut rgb = vec![0u8; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                rgb[i] = ((x * 7 + y * 3) % 256) as u8;
                rgb[i + 1] = ((x + y * 11) % 256) as u8;
                rgb[i + 2] = if (x / 5 + y / 4) % 2 == 0 { 200 } else { 30 };
            }
        }
        let png = encode_png(w, h, &rgb);
        let (dw, dh, px) = decode_png(&png).unwrap();
        assert_eq!((dw, dh), (w, h));
        for i in 0..w * h {
            for ch in 0..3 {
                assert!(approx(px[i][ch], rgb[i * 3 + ch] as f64 / 255.0));
            }
            assert!(approx(px[i][3], 1.0));
        }
        let (_, _, rgb2) = decode_png_rgb(&png).unwrap();
        assert!(approx(rgb2[5][0], rgb[15] as f64 / 255.0));
    }

    #[test]
    fn png_dynamic_huffman_fixture() {
        // PNG 32x16 RGB hasil zlib level 9 (blok DEFLATE pertama
        // BTYPE=10 dynamic Huffman). Baris y byte i = BASE[(i + y*7) % 96].
        const BASE: [u8; 96] = [
            68, 34, 136, 51, 255, 238, 255, 204, 102, 51, 255, 0, 204, 221, 0, 238, 136, 119,
            51, 170, 0, 0, 0, 0, 204, 102, 221, 0, 119, 238, 255, 119, 187, 119, 119, 238, 153,
            0, 221, 51, 85, 153, 51, 170, 221, 102, 153, 153, 255, 204, 17, 255, 119, 204, 221,
            85, 187, 187, 34, 238, 51, 85, 204, 187, 255, 0, 255, 17, 153, 204, 85, 85, 119, 0,
            102, 119, 204, 187, 187, 238, 136, 0, 204, 68, 102, 221, 17, 255, 187, 102, 221,
            255, 187, 221, 187, 0,
        ];
        let hex = "89504e470d0a1a0a0000000d4948445200000020000000100802000000f862ea0e000000994944415478dab5d4d11444310c84e151a84215aa50852a44210a55a8c255884214a25085dcddb359841980effc4f83d9f7c89b2e23e181bb753cf8cc25a037d554ef418c75c613724e7a4bf55866fd8ee596c8767c2d85a89bdd0d9f122d4d222dec0b91e42a074dfe97f3e42ae7c9bf72d0e42a074dae72d0e42a074dae72d0e42a074dae72d0e42a074dae72d0e42a07f74b6707f74b5d5ee094412e3d5523570000000049454e44ae426082";
        let png: Vec<u8> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap())
            .collect();
        let (w, h, px) = decode_png(&png).unwrap();
        assert_eq!((w, h), (32, 16));
        for y in 0..h {
            for x in 0..w {
                for ch in 0..3 {
                    let expect = BASE[(x * 3 + ch + y * 7) % 96] as f64 / 255.0;
                    assert!(approx(px[y * w + x][ch], expect), "piksel {},{} ch{}", x, y, ch);
                }
            }
        }
    }

    #[test]
    fn png_stored_semua_filter_rgba() {
        let (w, h) = (9usize, 5usize);
        let rows: Vec<Vec<u8>> = (0..h)
            .map(|y| {
                (0..w * 4)
                    .map(|i| ((i * 37 + y * 91 + 13) % 256) as u8)
                    .collect()
            })
            .collect();
        let raw = apply_filters(&rows, 4, &[0, 1, 2, 3, 4]);
        let png = make_png(w as u32, h as u32, 8, 6, 0, &[], &raw);
        let (dw, dh, px) = decode_png(&png).unwrap();
        assert_eq!((dw, dh), (w, h));
        for y in 0..h {
            for x in 0..w {
                for ch in 0..4 {
                    assert!(approx(
                        px[y * w + x][ch],
                        rows[y][x * 4 + ch] as f64 / 255.0
                    ));
                }
            }
        }
    }

    #[test]
    fn png_palet_trns_gray16_gray_alpha16_gray2bit() {
        // Palet + tRNS.
        let plte = vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 10, 20, 30];
        let trns = vec![0u8, 128, 255];
        let raw = vec![0u8, 0, 1, 2, 3];
        let png = make_png(4, 1, 8, 3, 0, &[(b"PLTE", plte), (b"tRNS", trns)], &raw);
        let (_, _, px) = decode_png(&png).unwrap();
        assert!(approx(px[0][0], 1.0) && approx(px[0][3], 0.0));
        assert!(approx(px[1][1], 1.0) && approx(px[1][3], 128.0 / 255.0));
        assert!(approx(px[2][2], 1.0) && approx(px[2][3], 1.0));
        assert!(approx(px[3][0], 10.0 / 255.0) && approx(px[3][3], 1.0));
        // Grayscale 16-bit diturunkan + tRNS nilai tengah.
        let raw = vec![0u8, 0, 0, 0x80, 0x00, 0xFF, 0xFF];
        let png = make_png(3, 1, 16, 0, 0, &[(b"tRNS", vec![0x80, 0x00])], &raw);
        let (_, _, px) = decode_png(&png).unwrap();
        assert!(approx(px[0][0], 0.0) && approx(px[0][3], 1.0));
        assert!(approx(px[1][0], 32768.0 / 65535.0) && approx(px[1][3], 0.0));
        assert!(approx(px[2][0], 1.0) && approx(px[2][3], 1.0));
        // Grayscale+alpha 16-bit.
        let raw = vec![0u8, 0xFF, 0xFF, 0x80, 0x00];
        let png = make_png(1, 1, 16, 4, 0, &[], &raw);
        let (_, _, px) = decode_png(&png).unwrap();
        assert!(approx(px[0][0], 1.0) && approx(px[0][3], 32768.0 / 65535.0));
        // Grayscale 2-bit: nilai 0,1,2,3 terkemas MSB-first.
        let raw = vec![0u8, 0b00_01_10_11];
        let png = make_png(4, 1, 2, 0, 0, &[], &raw);
        let (_, _, px) = decode_png(&png).unwrap();
        for (i, p) in px.iter().enumerate() {
            assert!(approx(p[0], i as f64 / 3.0));
        }
    }

    #[test]
    fn png_interlace_adam7() {
        let (w, h) = (13usize, 11usize);
        let pixel = |x: usize, y: usize| -> [u8; 3] {
            [
                ((x * 19 + y * 7) % 256) as u8,
                ((x * 3 + y * 29) % 256) as u8,
                ((x * x + y * y) % 256) as u8,
            ]
        };
        let passes = [
            (0, 0, 8, 8),
            (4, 0, 8, 8),
            (0, 4, 4, 8),
            (2, 0, 4, 4),
            (0, 2, 2, 4),
            (1, 0, 2, 2),
            (0, 1, 1, 2),
        ];
        let mut raw = Vec::new();
        for &(x0, y0, dx, dy) in &passes {
            let mut y = y0;
            while y < h {
                raw.push(0u8);
                let mut x = x0;
                while x < w {
                    raw.extend_from_slice(&pixel(x, y));
                    x += dx;
                }
                y += dy;
            }
        }
        let png = make_png(w as u32, h as u32, 8, 2, 1, &[], &raw);
        let (dw, dh, px) = decode_png(&png).unwrap();
        assert_eq!((dw, dh), (w, h));
        for y in 0..h {
            for x in 0..w {
                let e = pixel(x, y);
                for ch in 0..3 {
                    assert!(approx(px[y * w + x][ch], e[ch] as f64 / 255.0));
                }
            }
        }
    }

    #[test]
    fn png_error_jelas() {
        assert!(decode_png(b"bukan png sama sekali").is_err());
        let png = encode_png(4, 4, &[128u8; 48]);
        assert!(decode_png(&png[..png.len() - 10]).is_err());
        let mut rusak = png.clone();
        let n = rusak.len();
        rusak[n - 1] ^= 0xFF; // CRC IEND rusak
        assert!(decode_png(&rusak).unwrap_err().contains("CRC"));
        let raw = vec![0u8, 1, 2, 3];
        assert!(decode_png(&make_png(1, 1, 8, 2, 2, &[], &raw))
            .unwrap_err()
            .contains("interlace"));
        assert!(decode_png(&make_png(1, 1, 8, 1, 0, &[], &raw))
            .unwrap_err()
            .contains("color type"));
        assert!(decode_png(&make_png(2, 1, 8, 3, 0, &[], &[0, 0, 1]))
            .unwrap_err()
            .contains("PLTE"));
    }

    #[test]
    fn cmap_format4_dan_12_lookup() {
        // Format 4 dengan idDelta.
        let cmap = Cmap::Format4 {
            end_codes: vec![67, 0xFFFF],
            start_codes: vec![65, 0xFFFF],
            id_deltas: vec![-64, 1],
            id_range_offsets: vec![0, 0],
            glyph_array: vec![],
        };
        assert_eq!(cmap.lookup('A' as u32), Some(1));
        assert_eq!(cmap.lookup('C' as u32), Some(3));
        assert_eq!(cmap.lookup('D' as u32), None);
        // Format 4 dengan idRangeOffset ke glyphIdArray.
        let cmap = Cmap::Format4 {
            end_codes: vec![67],
            start_codes: vec![65],
            id_deltas: vec![0],
            id_range_offsets: vec![2],
            glyph_array: vec![5, 0, 7],
        };
        assert_eq!(cmap.lookup('A' as u32), Some(5));
        assert_eq!(cmap.lookup('B' as u32), None);
        assert_eq!(cmap.lookup('C' as u32), Some(7));
        // Format 12 termasuk di luar BMP.
        let cmap = Cmap::Format12 {
            groups: vec![(0x41, 0x43, 10), (0x1F600, 0x1F601, 99)],
        };
        assert_eq!(cmap.lookup(0x42), Some(11));
        assert_eq!(cmap.lookup(0x1F601), Some(100));
        assert_eq!(cmap.lookup(0x44), None);
    }

    #[test]
    fn triangulasi_kotak_berlubang() {
        let outer = vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        let hole = vec![[1.0, 1.0], [1.0, 3.0], [3.0, 3.0], [3.0, 1.0]]; // CW
        let (points, tris) = triangulate(&outer, &[hole]).unwrap();
        let area: f64 = tris
            .iter()
            .map(|t| {
                cross2(sub2(points[t[1]], points[t[0]]), sub2(points[t[2]], points[t[0]])) / 2.0
            })
            .sum();
        assert!(approx(area, 12.0));
    }

    fn dejavu() -> Option<Vec<u8>> {
        std::fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf").ok()
    }

    #[test]
    fn ttf_teks_manifold_tertutup() {
        let Some(font) = dejavu() else { return };
        for teks in ["O", "8%", "Ag", "Halo Dunia 123", "éè", "iI", "#$Çç4d"] {
            let mesh = text_ttf_mesh("teks", &font, teks, 1.0, 0.25)
                .unwrap_or_else(|e| panic!("teks {:?}: {}", teks, e));
            let a = audit(&mesh);
            assert!(
                a.is_closed_manifold(),
                "teks {:?} tidak manifold: {}",
                teks,
                a.summary()
            );
            assert!(a.volume > 0.0, "teks {:?} volume {}", teks, a.volume);
        }
    }

    #[test]
    fn ttf_ukuran_dan_baris() {
        let Some(font) = dejavu() else { return };
        let mesh = text_ttf_mesh("huruf-h", &font, "H", 2.0, 0.5).unwrap();
        let (lo, hi) = mesh.bbox();
        assert!(approx(lo[2], 0.0) && approx(hi[2], 0.5));
        assert!(lo[1].abs() < 0.01, "baseline H di y~0, dapat {}", lo[1]);
        // Tinggi kapital DejaVu ~0,73 em.
        assert!(hi[1] > 1.2 && hi[1] < 1.7, "tinggi H {}", hi[1]);
        assert!(hi[0] > lo[0] && lo[0] >= 0.0);
        assert_eq!(mesh.groups[0], "huruf-h");
        // Depth negatif: z ke -z, volume tetap positif.
        let mesh = text_ttf_mesh("", &font, "H", 1.0, -0.3).unwrap();
        let (lo, hi) = mesh.bbox();
        assert!(approx(lo[2], -0.3) && approx(hi[2], 0.0));
        assert!(mesh.volume() > 0.0);
        assert_eq!(mesh.groups[0], "teks");
        // Dua baris: baris kedua di bawah baseline pertama.
        let mesh = text_ttf_mesh("t", &font, "A\nB", 1.0, 0.2).unwrap();
        let (lo, _) = mesh.bbox();
        assert!(lo[1] < -0.8, "baris kedua y_min {}", lo[1]);
        assert!(audit(&mesh).is_closed_manifold());
    }

    #[test]
    fn ttf_error_jelas() {
        let Some(font) = dejavu() else { return };
        assert!(text_ttf_mesh("t", &font, "   ", 1.0, 0.2).is_err());
        assert!(text_ttf_mesh("t", &font, "", 1.0, 0.2).is_err());
        assert!(text_ttf_mesh("t", &font, "A", 0.0, 0.2).is_err());
        assert!(text_ttf_mesh("t", &font, "A", 1.0, 0.0).is_err());
        assert!(text_ttf_mesh("t", b"bukan font", "A", 1.0, 0.2).is_err());
        let mut otto = vec![0u8; 64];
        otto[..4].copy_from_slice(b"OTTO");
        assert!(text_ttf_mesh("t", &otto, "A", 1.0, 0.2)
            .unwrap_err()
            .contains("CFF"));
    }
}

