//! Font bitmap 5x7 kecil yang ditulis sendiri di crate ini (tanpa
//! dependensi font): cukup untuk panel status overlay render
//! headless. Huruf kecil digambar sebagai huruf besar; karakter di
//! luar tabel digambar sebagai `?`.
//!
//! Tiap glyph = 7 baris string 5 kolom, `#` = piksel menyala.

/// Lebar glyph (piksel, sebelum skala).
pub const GLYPH_W: usize = 5;
/// Tinggi glyph (piksel, sebelum skala).
pub const GLYPH_H: usize = 7;
/// Jarak antar karakter (lebar glyph + 1 kolom kosong).
pub const CHAR_ADV: usize = GLYPH_W + 1;
/// Jarak antar baris teks (tinggi glyph + 2 baris kosong).
pub const LINE_ADV: usize = GLYPH_H + 2;

fn glyph(c: char) -> [&'static str; GLYPH_H] {
    match c.to_ascii_uppercase() {
        'A' => [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
        'B' => ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."],
        'C' => [".####", "#....", "#....", "#....", "#....", "#....", ".####"],
        'D' => ["####.", "#...#", "#...#", "#...#", "#...#", "#...#", "####."],
        'E' => ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
        'F' => ["#####", "#....", "#....", "####.", "#....", "#....", "#...."],
        'G' => [".####", "#....", "#....", "#.###", "#...#", "#...#", ".###."],
        'H' => ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
        'I' => [".###.", "..#..", "..#..", "..#..", "..#..", "..#..", ".###."],
        'J' => ["..###", "...#.", "...#.", "...#.", "...#.", "#..#.", ".##.."],
        'K' => ["#...#", "#..#.", "#.#..", "##...", "#.#..", "#..#.", "#...#"],
        'L' => ["#....", "#....", "#....", "#....", "#....", "#....", "#####"],
        'M' => ["#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#"],
        'N' => ["#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#", "#...#"],
        'O' => [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        'P' => ["####.", "#...#", "#...#", "####.", "#....", "#....", "#...."],
        'Q' => [".###.", "#...#", "#...#", "#...#", "#.#.#", "#..#.", ".##.#"],
        'R' => ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"],
        'S' => [".####", "#....", "#....", ".###.", "....#", "....#", "####."],
        'T' => ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."],
        'U' => ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
        'V' => ["#...#", "#...#", "#...#", "#...#", "#...#", ".#.#.", "..#.."],
        'W' => ["#...#", "#...#", "#...#", "#.#.#", "#.#.#", "##.##", "#...#"],
        'X' => ["#...#", ".#.#.", "..#..", "..#..", "..#..", ".#.#.", "#...#"],
        'Y' => ["#...#", "#...#", ".#.#.", "..#..", "..#..", "..#..", "..#.."],
        'Z' => ["#####", "....#", "...#.", "..#..", ".#...", "#....", "#####"],
        '0' => [".###.", "#..##", "#.#.#", "##..#", "#...#", "#...#", ".###."],
        '1' => ["..#..", ".##..", "..#..", "..#..", "..#..", "..#..", ".###."],
        '2' => [".###.", "#...#", "....#", "...#.", "..#..", ".#...", "#####"],
        '3' => ["#####", "...#.", "..#..", "...#.", "....#", "#...#", ".###."],
        '4' => ["...#.", "..##.", ".#.#.", "#..#.", "#####", "...#.", "...#."],
        '5' => ["#####", "#....", "####.", "....#", "....#", "#...#", ".###."],
        '6' => [".###.", "#....", "#....", "####.", "#...#", "#...#", ".###."],
        '7' => ["#####", "....#", "...#.", "..#..", "..#..", "..#..", "..#.."],
        '8' => [".###.", "#...#", "#...#", ".###.", "#...#", "#...#", ".###."],
        '9' => [".###.", "#...#", "#...#", ".####", "....#", "....#", ".###."],
        ' ' => [".....", ".....", ".....", ".....", ".....", ".....", "....."],
        '.' => [".....", ".....", ".....", ".....", ".....", ".##..", ".##.."],
        ',' => [".....", ".....", ".....", ".....", ".##..", ".##..", ".#..."],
        ':' => [".....", ".##..", ".##..", ".....", ".##..", ".##..", "....."],
        ';' => [".....", ".##..", ".##..", ".....", ".##..", ".##..", ".#..."],
        '-' => [".....", ".....", ".....", "#####", ".....", ".....", "....."],
        '+' => [".....", "..#..", "..#..", "#####", "..#..", "..#..", "....."],
        '/' => ["....#", "....#", "...#.", "..#..", ".#...", "#....", "#...."],
        '\\' => ["#....", "#....", ".#...", "..#..", "...#.", "....#", "....#"],
        '(' => ["...#.", "..#..", ".#...", ".#...", ".#...", "..#..", "...#."],
        ')' => [".#...", "..#..", "...#.", "...#.", "...#.", "..#..", ".#..."],
        '[' => [".###.", ".#...", ".#...", ".#...", ".#...", ".#...", ".###."],
        ']' => [".###.", "...#.", "...#.", "...#.", "...#.", "...#.", ".###."],
        '=' => [".....", ".....", "#####", ".....", "#####", ".....", "....."],
        '#' => [".#.#.", ".#.#.", "#####", ".#.#.", "#####", ".#.#.", ".#.#."],
        '%' => ["##..#", "##.#.", "....#", "...#.", "..#..", ".#...", "#..##"],
        '_' => [".....", ".....", ".....", ".....", ".....", ".....", "#####"],
        '\'' => ["..#..", "..#..", ".#...", ".....", ".....", ".....", "....."],
        '!' => ["..#..", "..#..", "..#..", "..#..", "..#..", ".....", "..#.."],
        '?' => [".###.", "#...#", "....#", "...#.", "..#..", ".....", "..#.."],
        '<' => ["...#.", "..#..", ".#...", "#....", ".#...", "..#..", "...#."],
        '>' => [".#...", "..#..", "...#.", "....#", "...#.", "..#..", ".#..."],
        '*' => [".....", "#.#.#", ".###.", "#####", ".###.", "#.#.#", "....."],
        '|' => ["..#..", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."],
        _ => glyph('?'),
    }
}

/// Lebar teks dalam piksel pada skala tertentu (0 untuk teks kosong).
pub fn text_width(text: &str, scale: usize) -> usize {
    let n = text.chars().count();
    if n == 0 {
        0
    } else {
        (n * CHAR_ADV - 1) * scale.max(1)
    }
}

fn put_pixel(rgba: &mut [u8], width: usize, height: usize, x: i64, y: i64, color: [u8; 4]) {
    if x < 0 || y < 0 || x as usize >= width || y as usize >= height {
        return;
    }
    let i = (y as usize * width + x as usize) * 4;
    if i + 4 <= rgba.len() {
        rgba[i..i + 4].copy_from_slice(&color);
    }
}

/// Campur (alpha blend) satu piksel dengan warna RGBA `color`.
fn blend_pixel(rgba: &mut [u8], width: usize, height: usize, x: i64, y: i64, color: [u8; 4]) {
    if x < 0 || y < 0 || x as usize >= width || y as usize >= height {
        return;
    }
    let i = (y as usize * width + x as usize) * 4;
    if i + 4 > rgba.len() {
        return;
    }
    let a = color[3] as u32;
    for k in 0..3 {
        let dst = rgba[i + k] as u32;
        rgba[i + k] = ((color[k] as u32 * a + dst * (255 - a)) / 255) as u8;
    }
    rgba[i + 3] = 255;
}

/// Gambar teks satu baris ke buffer RGBA8 (`width*height*4`).
/// Koordinat boleh negatif/sebagian di luar gambar (di-clip).
/// Mengembalikan lebar teks yang digambar (piksel).
pub fn draw_text(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    x: i64,
    y: i64,
    scale: usize,
    color: [u8; 4],
    text: &str,
) -> usize {
    let scale = scale.max(1);
    let (w, h) = (width as usize, height as usize);
    for (ci, c) in text.chars().enumerate() {
        let g = glyph(c);
        let gx = x + (ci * CHAR_ADV * scale) as i64;
        for (row, line) in g.iter().enumerate() {
            for (col, ch) in line.bytes().enumerate() {
                if ch != b'#' {
                    continue;
                }
                for sy in 0..scale {
                    for sx in 0..scale {
                        put_pixel(
                            rgba,
                            w,
                            h,
                            gx + (col * scale + sx) as i64,
                            y + (row * scale + sy) as i64,
                            color,
                        );
                    }
                }
            }
        }
    }
    text_width(text, scale)
}

/// Skala font yang masuk akal untuk ukuran gambar (1..=3).
pub fn panel_scale(width: u32, height: u32) -> usize {
    ((width / 480).max(height / 360)).clamp(1, 3) as usize
}

/// Gambar panel status semi-transparan di pojok kiri atas:
/// kotak gelap + garis tepi + baris-baris teks putih.
/// Baris yang terlalu lebar dipotong agar panel muat di gambar.
/// Mengembalikan (lebar, tinggi) panel dalam piksel; (0,0) bila
/// tidak ada baris atau gambar terlalu kecil.
pub fn draw_status_panel(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    lines: &[String],
) -> (usize, usize) {
    if lines.is_empty() || width < 24 || height < 16 {
        return (0, 0);
    }
    let scale = panel_scale(width, height);
    let pad = 6 * scale;
    let margin = 8usize;
    // Potong baris supaya panel tidak melewati lebar gambar.
    let max_chars = ((width as usize).saturating_sub(margin * 2 + pad * 2) / (CHAR_ADV * scale))
        .max(1);
    let shown: Vec<String> = lines
        .iter()
        .map(|l| l.chars().take(max_chars).collect())
        .collect();
    let text_w = shown.iter().map(|l| text_width(l, scale)).max().unwrap_or(0);
    let panel_w = (text_w + pad * 2).min(width as usize - margin.min(width as usize / 2));
    let panel_h = (shown.len() * LINE_ADV * scale - 2 * scale + pad * 2)
        .min(height as usize - margin.min(height as usize / 2));
    let (w, h) = (width as usize, height as usize);
    // Latar semi-transparan + tepi terang.
    for y in 0..panel_h {
        for x in 0..panel_w {
            let edge = x == 0 || y == 0 || x == panel_w - 1 || y == panel_h - 1;
            let color = if edge {
                [180, 190, 205, 220]
            } else {
                [8, 10, 14, 185]
            };
            blend_pixel(rgba, w, h, (margin + x) as i64, (margin + y) as i64, color);
        }
    }
    for (i, line) in shown.iter().enumerate() {
        let ty = margin + pad + i * LINE_ADV * scale;
        if ty + GLYPH_H * scale > margin + panel_h {
            break;
        }
        draw_text(
            rgba,
            width,
            height,
            (margin + pad) as i64,
            ty as i64,
            scale,
            [240, 244, 250, 255],
            line,
        );
    }
    (panel_w, panel_h)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank(w: u32, h: u32) -> Vec<u8> {
        vec![0u8; (w * h * 4) as usize]
    }

    #[test]
    fn glyph_semua_karakter_status_punya_piksel() {
        for c in "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789.:;+-/()[]=#%_'!?<>*|\\,".chars() {
            let g = glyph(c);
            assert_eq!(g.len(), 7);
            assert!(g.iter().all(|r| r.len() == 5), "glyph {c} lebar salah");
            assert!(
                g.iter().any(|r| r.contains('#')),
                "glyph {c} kosong"
            );
        }
        // Spasi memang kosong; huruf kecil = huruf besar; tak dikenal = '?'.
        assert!(glyph(' ').iter().all(|r| !r.contains('#')));
        assert_eq!(glyph('a'), glyph('A'));
        assert_eq!(glyph('~'), glyph('?'));
    }

    #[test]
    fn draw_text_menulis_piksel_dan_lebar_benar() {
        let mut img = blank(64, 16);
        let w = draw_text(&mut img, 64, 16, 0, 0, 1, [255, 255, 255, 255], "A1");
        assert_eq!(w, text_width("A1", 1));
        assert_eq!(w, 11);
        assert!(img.iter().any(|&b| b == 255));
        // Skala 2 menggandakan lebar.
        assert_eq!(text_width("AB", 2), 22);
        assert_eq!(text_width("", 2), 0);
    }

    #[test]
    fn draw_text_clip_tidak_panic() {
        let mut img = blank(16, 8);
        draw_text(&mut img, 16, 8, -3, -2, 2, [255, 0, 0, 255], "PANJANG SEKALI");
        draw_text(&mut img, 16, 8, 14, 6, 3, [255, 0, 0, 255], "XYZ");
        // Buffer lebih kecil dari klaim ukuran juga tidak panic.
        let mut tiny = vec![0u8; 8];
        draw_text(&mut tiny, 64, 64, 0, 0, 1, [1, 2, 3, 255], "A");
    }

    #[test]
    fn panel_status_mengubah_piksel_dan_muat() {
        let (w, h) = (320u32, 240u32);
        let mut img = vec![30u8; (w * h * 4) as usize];
        let lines = vec![
            "SCENE: TAHAP3-RENDER".to_string(),
            "OBJECTS: 5 VERTICES: 1234".to_string(),
        ];
        let (pw, ph) = draw_status_panel(&mut img, w, h, &lines);
        assert!(pw > 50 && pw <= w as usize, "lebar panel {pw}");
        assert!(ph > 10 && ph <= h as usize, "tinggi panel {ph}");
        // Ada piksel teks terang dan latar panel gelap di pojok kiri atas.
        let mut bright = 0;
        let mut dark = 0;
        for y in 0..ph + 8 {
            for x in 0..pw + 8 {
                let i = (y * w as usize + x) * 4;
                if img[i] > 200 {
                    bright += 1;
                }
                if img[i] < 30 {
                    dark += 1;
                }
            }
        }
        assert!(bright > 20, "teks panel tidak tergambar ({bright})");
        assert!(dark > 100, "latar panel tidak tergambar ({dark})");
        // Di luar panel tidak berubah.
        let i = ((h as usize - 1) * w as usize + w as usize - 1) * 4;
        assert_eq!(img[i], 30);
    }

    #[test]
    fn panel_baris_panjang_dipotong_dan_kosong_aman() {
        let mut img = blank(120, 60);
        let lines = vec!["X".repeat(200)];
        let (pw, _) = draw_status_panel(&mut img, 120, 60, &lines);
        assert!(pw <= 120);
        assert_eq!(draw_status_panel(&mut img, 120, 60, &[]), (0, 0));
        assert_eq!(draw_status_panel(&mut img, 8, 8, &lines), (0, 0));
    }
}
