//! Ray picking murni (tanpa GPU/winit): sinar dari kamera orbit lewat
//! piksel layar, uji Möller–Trumbore ke semua segitiga mesh, hasil =
//! segitiga terdekat + objek pemiliknya (bila mesh membawa rentang
//! objek dari [`crate::mesh_from_scene`]).

use crate::{cross3, dot3, norm3, sub3, OrbitCamera, ViewportMesh};

/// Sinar dunia: `origin + t * dir`, `dir` ternormalisasi.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ray {
    pub origin: [f32; 3],
    pub dir: [f32; 3],
}

/// Hasil picking satu segitiga.
#[derive(Clone, Debug, PartialEq)]
pub struct PickHit {
    /// Indeks segitiga (0-based, urutan `indices.chunks(3)`).
    pub triangle: usize,
    /// Jarak dari mata kamera ke titik kena.
    pub distance: f32,
    /// Titik kena di dunia.
    pub point: [f32; 3],
    /// Nama objek pemilik segitiga, bila mesh punya rentang objek.
    pub object: Option<String>,
}

impl OrbitCamera {
    /// Sinar lewat titik layar ternormalisasi NDC: x -1 (kiri)..1
    /// (kanan), y -1 (bawah)..1 (atas) — konvensi clip wgpu.
    pub fn ray_from_ndc(&self, ndc_x: f32, ndc_y: f32, aspect: f32) -> Ray {
        let eye = self.eye();
        let fwd = norm3(sub3(self.target, eye));
        let right = norm3(cross3(fwd, [0.0, 0.0, 1.0]));
        let up = cross3(right, fwd);
        let tan_half = (self.fov_y_deg.to_radians() * 0.5).tan();
        let mut dir = fwd;
        for i in 0..3 {
            dir[i] += right[i] * ndc_x * tan_half * aspect.max(0.01)
                + up[i] * ndc_y * tan_half;
        }
        Ray { origin: eye, dir: norm3(dir) }
    }

    /// Sinar lewat piksel (0,0) = kiri-atas jendela `width`x`height`.
    pub fn ray_from_pixel(&self, px: f32, py: f32, width: f32, height: f32) -> Ray {
        let w = width.max(1.0);
        let h = height.max(1.0);
        let ndc_x = (px / w) * 2.0 - 1.0;
        let ndc_y = 1.0 - (py / h) * 2.0;
        self.ray_from_ndc(ndc_x, ndc_y, w / h)
    }
}

/// Uji sinar vs segitiga (Möller–Trumbore, dua sisi).
/// Mengembalikan jarak `t > 0` bila kena.
pub fn ray_triangle(ray: &Ray, a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> Option<f32> {
    let e1 = sub3(b, a);
    let e2 = sub3(c, a);
    let p = cross3(ray.dir, e2);
    let det = dot3(e1, p);
    if det.abs() < 1e-9 {
        return None; // sinar sejajar bidang segitiga
    }
    let inv_det = 1.0 / det;
    let tvec = sub3(ray.origin, a);
    let u = dot3(tvec, p) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross3(tvec, e1);
    let v = dot3(ray.dir, q) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = dot3(e2, q) * inv_det;
    if t > 1e-6 {
        Some(t)
    } else {
        None
    }
}

/// Picking ke seluruh mesh: segitiga terdekat yang kena sinar.
pub fn pick(mesh: &ViewportMesh, ray: &Ray) -> Option<PickHit> {
    let mut best: Option<(usize, f32)> = None;
    for (ti, tri) in mesh.indices.chunks_exact(3).enumerate() {
        let (a, b, c) = (
            *mesh.vertices.get(tri[0] as usize)?,
            *mesh.vertices.get(tri[1] as usize)?,
            *mesh.vertices.get(tri[2] as usize)?,
        );
        if let Some(t) = ray_triangle(ray, a, b, c) {
            if best.map_or(true, |(_, bt)| t < bt) {
                best = Some((ti, t));
            }
        }
    }
    let (triangle, distance) = best?;
    let point = [
        ray.origin[0] + ray.dir[0] * distance,
        ray.origin[1] + ray.dir[1] * distance,
        ray.origin[2] + ray.dir[2] * distance,
    ];
    let object = mesh
        .object_ranges
        .iter()
        .find(|r| triangle >= r.triangle_start && triangle < r.triangle_start + r.triangle_count)
        .map(|r| r.name.clone());
    Some(PickHit { triangle, distance, point, object })
}

/// Picking langsung dari piksel layar.
pub fn pick_pixel(
    mesh: &ViewportMesh,
    camera: &OrbitCamera,
    px: f32,
    py: f32,
    width: f32,
    height: f32,
) -> Option<PickHit> {
    pick(mesh, &camera.ray_from_pixel(px, py, width, height))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ObjectRange;

    fn dua_kotak() -> ViewportMesh {
        // Dua segitiga datar di bidang z=0: "dekat" di x -1..0,
        // "jauh" segitiga sama tapi digeser z=-5 (di belakang).
        let mut mesh = ViewportMesh::new(
            vec![
                [-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0],
                [-1.0, -1.0, -5.0], [1.0, -1.0, -5.0], [0.0, 1.0, -5.0],
            ],
            vec![0, 1, 2, 3, 4, 5],
            vec![],
        );
        mesh.object_ranges = vec![
            ObjectRange { name: "dekat".into(), triangle_start: 0, triangle_count: 1 },
            ObjectRange { name: "jauh".into(), triangle_start: 1, triangle_count: 1 },
        ];
        mesh
    }

    #[test]
    fn sinar_tengah_mengenai_yang_terdekat() {
        let mesh = dua_kotak();
        // Kamera di +Y? framing dari [7,-7,5] arah target origin;
        // pakai sinar manual tegak lurus bidang untuk kepastian.
        let ray = Ray { origin: [0.0, 0.0, 10.0], dir: [0.0, 0.0, -1.0] };
        let hit = pick(&mesh, &ray).expect("harus kena");
        assert_eq!(hit.triangle, 0);
        assert_eq!(hit.object.as_deref(), Some("dekat"));
        assert!((hit.distance - 10.0).abs() < 1e-5);
        assert!((hit.point[2]).abs() < 1e-5);
    }

    #[test]
    fn sinar_meleset_dan_sejajar_tidak_kena() {
        let mesh = dua_kotak();
        let meleset = Ray { origin: [5.0, 5.0, 10.0], dir: [0.0, 0.0, -1.0] };
        assert!(pick(&mesh, &meleset).is_none());
        let sejajar = Ray { origin: [0.0, 0.0, 0.0], dir: [1.0, 0.0, 0.0] };
        assert!(pick(&mesh, &sejajar).is_none());
        // Di belakang kamera tidak dihitung.
        let belakang = Ray { origin: [0.0, 0.0, 10.0], dir: [0.0, 0.0, 1.0] };
        assert!(pick(&mesh, &belakang).is_none());
    }

    #[test]
    fn picking_piksel_tengah_dari_kamera_orbit() {
        // Kotak scene asli: piksel tengah harus mengenai sesuatu,
        // piksel pojok jauh di luar bingkai mesh tidak.
        let r = sculpta_core::run_script("box kotak 2 2 2\n").unwrap();
        let mesh = crate::mesh_from_scene(&r.scene);
        assert_eq!(mesh.object_ranges.len(), 1);
        assert_eq!(mesh.object_ranges[0].name, "kotak");
        let cam = OrbitCamera::framing([0.0, 0.0, 0.0], 1.8);
        let hit = pick_pixel(&mesh, &cam, 400.0, 300.0, 800.0, 600.0)
            .expect("tengah layar harus kena kotak");
        assert_eq!(hit.object.as_deref(), Some("kotak"));
        assert!(hit.distance > 0.0 && hit.distance < cam.distance);
        assert!(pick_pixel(&mesh, &cam, 2.0, 2.0, 800.0, 600.0).is_none());
    }

    #[test]
    fn sinar_ndc_tengah_menuju_target() {
        let cam = OrbitCamera::framing([1.0, 2.0, 3.0], 2.0);
        let ray = cam.ray_from_ndc(0.0, 0.0, 1.5);
        // Titik di jarak kamera sepanjang sinar = target.
        let p = [
            ray.origin[0] + ray.dir[0] * cam.distance,
            ray.origin[1] + ray.dir[1] * cam.distance,
            ray.origin[2] + ray.dir[2] * cam.distance,
        ];
        for i in 0..3 {
            assert!((p[i] - cam.target[i]).abs() < 1e-4, "sumbu {i}: {p:?}");
        }
    }
}
