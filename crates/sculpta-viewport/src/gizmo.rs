//! Gizmo sumbu sederhana: tiga garis X (merah), Y (hijau), Z (biru)
//! dari satu titik pusat, masing-masing dengan dua garis mata panah
//! kecil di ujung. Logika murni — hasil berupa daftar vertex garis
//! (pasangan titik untuk `LineList`) yang diunggah ke GPU oleh
//! `lib.rs`.

/// Satu vertex garis gizmo: posisi + warna RGB 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GizmoVertex {
    pub position: [f32; 3],
    pub color: [f32; 3],
}

pub const COLOR_X: [f32; 3] = [0.95, 0.25, 0.2];
pub const COLOR_Y: [f32; 3] = [0.3, 0.9, 0.3];
pub const COLOR_Z: [f32; 3] = [0.3, 0.5, 1.0];

/// Jumlah vertex tetap: 3 sumbu x (1 garis sumbu + 2 garis panah)
/// x 2 titik = 18. Buffer GPU bisa dialokasi sekali sebesar ini.
pub const GIZMO_VERTEX_COUNT: usize = 18;

/// Vertex gizmo berpusat di `center`, panjang sumbu `length`
/// (mata panah 18% panjang, menyebar tegak lurus sumbunya).
pub fn gizmo_vertices(center: [f32; 3], length: f32) -> Vec<GizmoVertex> {
    let length = length.max(1e-6);
    let head = length * 0.18;
    let axes: [([f32; 3], [f32; 3], [f32; 3]); 3] = [
        // (arah sumbu, warna, arah sebar mata panah)
        ([1.0, 0.0, 0.0], COLOR_X, [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], COLOR_Y, [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], COLOR_Z, [1.0, 0.0, 0.0]),
    ];
    let mut out = Vec::with_capacity(GIZMO_VERTEX_COUNT);
    for (dir, color, spread) in axes {
        let tip = [
            center[0] + dir[0] * length,
            center[1] + dir[1] * length,
            center[2] + dir[2] * length,
        ];
        out.push(GizmoVertex { position: center, color });
        out.push(GizmoVertex { position: tip, color });
        for sign in [1.0f32, -1.0] {
            let base = [
                tip[0] - dir[0] * head + spread[0] * head * 0.55 * sign,
                tip[1] - dir[1] * head + spread[1] * head * 0.55 * sign,
                tip[2] - dir[2] * head + spread[2] * head * 0.55 * sign,
            ];
            out.push(GizmoVertex { position: tip, color });
            out.push(GizmoVertex { position: base, color });
        }
    }
    debug_assert_eq!(out.len(), GIZMO_VERTEX_COUNT);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gizmo_tiga_sumbu_berwarna_dan_berujung_benar() {
        let v = gizmo_vertices([1.0, 2.0, 3.0], 2.0);
        assert_eq!(v.len(), GIZMO_VERTEX_COUNT);
        // Garis pertama tiap sumbu: pusat -> ujung sumbu.
        assert_eq!(v[0].position, [1.0, 2.0, 3.0]);
        assert_eq!(v[1].position, [3.0, 2.0, 3.0]); // +X
        assert_eq!(v[1].color, COLOR_X);
        assert_eq!(v[7].position, [1.0, 4.0, 3.0]); // +Y
        assert_eq!(v[7].color, COLOR_Y);
        assert_eq!(v[13].position, [1.0, 2.0, 5.0]); // +Z
        assert_eq!(v[13].color, COLOR_Z);
        // Mata panah mulai di ujung sumbu.
        assert_eq!(v[2].position, v[1].position);
        assert_eq!(v[4].position, v[1].position);
    }
}
