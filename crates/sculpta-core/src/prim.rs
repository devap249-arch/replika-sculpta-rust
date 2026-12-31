//! Primitif: box, cylinder, sphere, cone, plane, torus. Sumbu Z ke atas
//! (seperti Blender), semua berpusat di origin, winding keluar.
use crate::mesh::Mesh;
use std::f64::consts::PI;

/// Batas anti-OOM (temuan uji eksternal: `sphere 100000 100000`
/// membunuh proses). DSL menolak primitif di atas batas ini
/// SEBELUM alokasi, dengan pesan + nomor baris; fungsi primitif
/// di bawah juga mengecilkan segmen sebagai pertahanan terakhir
/// bila dipanggil langsung lewat API Rust (tanpa DSL).
pub const MAX_VERTEX_PER_PRIMITIF: usize = 2_000_000;
pub const MAX_FACE_PER_PRIMITIF: usize = 2_000_000;
/// Total seluruh scene boleh lebih besar dari satu primitif,
/// tapi tetap terbatas.
pub const MAX_VERTEX_SCENE: usize = 8_000_000;
pub const MAX_FACE_SCENE: usize = 8_000_000;

/// Kecilkan pasangan segmen (a, b) sebanding sampai a*b <= batas,
/// menjaga minimum masing-masing. Hanya untuk panggilan API
/// langsung; jalur DSL menolak dengan error, bukan mengecilkan.
fn kecilkan_pasangan(a: usize, b: usize, min_a: usize, min_b: usize,
                     batas_produk: usize) -> (usize, usize) {
    let (mut a, mut b) = (a.max(min_a), b.max(min_b));
    while a.saturating_mul(b) > batas_produk {
        // Turunkan yang relatif lebih besar supaya rasio terjaga.
        if a as f64 / min_a as f64 >= b as f64 / min_b as f64 && a > min_a {
            a = ((a as f64) * 0.9) as usize;
            if a < min_a { a = min_a; }
        } else if b > min_b {
            b = ((b as f64) * 0.9) as usize;
            if b < min_b { b = min_b; }
        } else {
            break;
        }
    }
    (a, b)
}

pub fn box_mesh(name: &str, w: f64, d: f64, h: f64) -> Mesh {
    let mut m = Mesh::new(name);
    let (x, y, z) = (w/2.0, d/2.0, h/2.0);
    let v = [
        [-x,-y,-z],[x,-y,-z],[x,y,-z],[-x,y,-z],
        [-x,-y, z],[x,-y, z],[x,y, z],[-x,y, z],
    ];
    for p in v { m.push_vert(p); }
    let g = 0;
    m.push_quad(0, 3, 2, 1, g); // bawah
    m.push_quad(4, 5, 6, 7, g); // atas
    m.push_quad(0, 1, 5, 4, g); // depan -y
    m.push_quad(2, 3, 7, 6, g); // belakang +y
    m.push_quad(1, 2, 6, 5, g); // kanan +x
    m.push_quad(3, 0, 4, 7, g); // kiri -x
    m
}

fn ring(m: &mut Mesh, r: f64, z: f64, seg: usize) -> Vec<u32> {
    (0..seg).map(|i| {
        let a = 2.0*PI*(i as f64)/(seg as f64);
        m.push_vert([r*a.cos(), r*a.sin(), z])
    }).collect()
}

pub fn cylinder(name: &str, r: f64, h: f64, seg: usize) -> Mesh {
    // face = 4*seg, vertex = 2*seg+2
    let seg = seg.clamp(3, MAX_FACE_PER_PRIMITIF / 4);
    let mut m = Mesh::new(name);
    let bot = ring(&mut m, r, -h/2.0, seg);
    let top = ring(&mut m, r,  h/2.0, seg);
    let cb = m.push_vert([0.0, 0.0, -h/2.0]);
    let ct = m.push_vert([0.0, 0.0,  h/2.0]);
    for i in 0..seg {
        let j = (i+1) % seg;
        m.push_quad(bot[i], bot[j], top[j], top[i], 0);
        m.push_face(cb, bot[j], bot[i], 0);
        m.push_face(ct, top[i], top[j], 0);
    }
    m
}

pub fn cone(name: &str, r: f64, h: f64, seg: usize) -> Mesh {
    // face = 2*seg, vertex = seg+2
    let seg = seg.clamp(3, MAX_FACE_PER_PRIMITIF / 2);
    let mut m = Mesh::new(name);
    let bot = ring(&mut m, r, -h/2.0, seg);
    let apex = m.push_vert([0.0, 0.0, h/2.0]);
    let cb = m.push_vert([0.0, 0.0, -h/2.0]);
    for i in 0..seg {
        let j = (i+1) % seg;
        m.push_face(bot[i], bot[j], apex, 0);
        m.push_face(cb, bot[j], bot[i], 0);
    }
    m
}

pub fn sphere(name: &str, r: f64, seg: usize, rings: usize) -> Mesh {
    // face = 2*seg*(rings-1), vertex = seg*(rings-1)+2
    let (seg, rings_m1) = kecilkan_pasangan(
        seg, rings.saturating_sub(1), 3, 1, MAX_FACE_PER_PRIMITIF / 2);
    let rings = rings_m1 + 1;
    let mut m = Mesh::new(name);
    let top = m.push_vert([0.0, 0.0, r]);
    let mut rows: Vec<Vec<u32>> = Vec::new();
    for ri in 1..rings {
        let phi = PI*(ri as f64)/(rings as f64);
        rows.push(ring(&mut m, r*phi.sin(), r*phi.cos(), seg));
    }
    let bot = m.push_vert([0.0, 0.0, -r]);
    for i in 0..seg {
        let j = (i+1) % seg;
        m.push_face(top, rows[0][i], rows[0][j], 0);
        let last = rows.len() - 1;
        m.push_face(bot, rows[last][j], rows[last][i], 0);
    }
    for r_i in 0..rows.len()-1 {
        for i in 0..seg {
            let j = (i+1) % seg;
            m.push_quad(rows[r_i][i], rows[r_i+1][i], rows[r_i+1][j], rows[r_i][j], 0);
        }
    }
    m
}

pub fn plane(name: &str, w: f64, d: f64) -> Mesh {
    let mut m = Mesh::new(name);
    let (x, y) = (w/2.0, d/2.0);
    for p in [[-x,-y,0.0],[x,-y,0.0],[x,y,0.0],[-x,y,0.0]] { m.push_vert(p); }
    m.push_quad(0, 1, 2, 3, 0);
    m
}

pub fn torus(name: &str, major: f64, minor: f64, seg: usize, sides: usize) -> Mesh {
    // face = 2*seg*sides, vertex = seg*sides
    let (seg, sides) = kecilkan_pasangan(
        seg, sides, 3, 3, MAX_FACE_PER_PRIMITIF / 2);
    let mut m = Mesh::new(name);
    let mut grid: Vec<Vec<u32>> = Vec::new();
    for i in 0..seg {
        let a = 2.0*PI*(i as f64)/(seg as f64);
        let mut row = Vec::new();
        for j in 0..sides {
            let b = 2.0*PI*(j as f64)/(sides as f64);
            let rr = major + minor*b.cos();
            row.push(m.push_vert([rr*a.cos(), rr*a.sin(), minor*b.sin()]));
        }
        grid.push(row);
    }
    for i in 0..seg {
        let ni = (i+1) % seg;
        for j in 0..sides {
            let nj = (j+1) % sides;
            m.push_quad(grid[i][j], grid[ni][j], grid[ni][nj], grid[i][nj], 0);
        }
    }
    m
}
