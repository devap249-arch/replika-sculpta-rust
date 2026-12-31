//! sculpta-viewport: viewport GUI opsional untuk replika Sculpta.
//!
//! Jendela interaktif (winit) + render GPU (wgpu): mesh segitiga
//! berwarna per-vertex, depth buffer, shading Lambert sederhana,
//! kamera orbit (drag kiri), zoom (roda mouse), pan (drag kanan /
//! tengah, atau Shift+drag kiri), keyboard panah/WASD orbit, `+`/`-`
//! zoom, `R` reset kamera, `F` wireframe, `G` gizmo sumbu, klik
//! memilih objek (ray picking), `Esc`/`Q` keluar. Mode headless
//! (lihat [`headless`]): muat berkas `.sculpt`
//! ([`load_scene_file`]), render offscreen GPU ke PNG dengan
//! kamera/lampu scene + panel status teks ([`render_scene_headless`]),
//! dan turntable orbit N frame -> PNG sequence + GIF/MP4 ffmpeg
//! ([`render_turntable`]). Adapter software/CPU didahulukan.
//! Logika drag murni ada di [`drag`], font bitmap panel di [`font`].
//!
//! Crate ini SENGAJA di luar `default-members` workspace: `cargo test`
//! dan `cargo build` biasa hanya membangun sculpta-core + sculpta-cli
//! tanpa menarik dependensi GUI/GPU. Bangun eksplisit:
//!
//! ```text
//! cargo run -p sculpta-viewport
//! ```
//!
//! API utama:
//! - [`run_viewport`] — dari vertex/indeks/warna mentah.
//! - [`run_scene`] — langsung dari [`sculpta_core::Scene`]
//!   (objek terlihat saja; warna vertex > warna face > warna objek).
//! - [`mesh_from_scene`] — konversi Scene -> [`ViewportMesh`] tanpa
//!   membuka jendela (berguna untuk pengujian).
//! - [`load_scene_file`] + [`render_scene_headless`] /
//!   [`render_turntable`] — alat headless dari berkas `.sculpt`.
//!
//! Konvensi sumbu mengikuti sculpta-core: **Z ke atas**.
//!
//! Catatan: membuka jendela butuh display + GPU/driver yang didukung
//! wgpu (Vulkan/Metal/DX12/WebGPU). Di mesin tanpa display fungsi
//! `run_*` akan mengembalikan error, bukan panic.

use std::fmt;
use std::sync::Arc;

use wgpu::util::DeviceExt;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

pub mod drag;
pub mod font;
pub mod gizmo;
pub mod headless;
pub mod input;
pub mod picking;
mod png;

pub use drag::{DragButton, DragEvent, DragMode, DragState, CLICK_MAX_MOVE};
pub use gizmo::{gizmo_vertices, GizmoVertex};
pub use headless::{
    camera_from_scene, light_dir_from_scene, load_scene_file, load_scene_script,
    render_scene_headless, render_turntable, status_lines, strip_side_effects,
    turntable_cameras, HeadlessOptions, LoadedScene, TurntableInfo, DEFAULT_LIGHT_DIR,
};
pub use input::{action_for_key, apply_action, Key, KeyAction, ViewState};
pub use picking::{pick, pick_pixel, ray_triangle, PickHit, Ray};

/// Rentang segitiga milik satu objek di dalam [`ViewportMesh`]
/// gabungan (untuk picking/seleksi per objek).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectRange {
    pub name: String,
    /// Indeks segitiga pertama objek ini.
    pub triangle_start: usize,
    pub triangle_count: usize,
}

/// Mesh siap tampil: posisi + indeks segitiga + warna per-vertex (RGB 0..1).
#[derive(Clone, Debug, Default)]
pub struct ViewportMesh {
    pub vertices: Vec<[f32; 3]>,
    /// Indeks segitiga, panjang kelipatan 3.
    pub indices: Vec<u32>,
    /// Warna per-vertex; kosong = abu terang seragam, atau
    /// panjangnya harus sama dengan `vertices`.
    pub colors: Vec<[f32; 3]>,
    /// Rentang segitiga per objek (diisi [`mesh_from_scene`];
    /// kosong untuk mesh mentah).
    pub object_ranges: Vec<ObjectRange>,
}

impl ViewportMesh {
    pub fn new(vertices: Vec<[f32; 3]>, indices: Vec<u32>, colors: Vec<[f32; 3]>) -> Self {
        ViewportMesh { vertices, indices, colors, object_ranges: Vec::new() }
    }

    pub fn validate(&self) -> Result<(), ViewportError> {
        if self.vertices.is_empty() || self.indices.is_empty() {
            return Err(ViewportError::EmptyMesh);
        }
        if self.indices.len() % 3 != 0 {
            return Err(ViewportError::IndexCountNotMultipleOf3(self.indices.len()));
        }
        if !self.colors.is_empty() && self.colors.len() != self.vertices.len() {
            return Err(ViewportError::ColorCountMismatch {
                colors: self.colors.len(),
                vertices: self.vertices.len(),
            });
        }
        for &i in &self.indices {
            if i as usize >= self.vertices.len() {
                return Err(ViewportError::IndexOutOfBounds {
                    index: i,
                    vertex_count: self.vertices.len(),
                });
            }
        }
        Ok(())
    }
}

/// Opsi jendela viewport.
#[derive(Clone, Debug)]
pub struct ViewportOptions {
    pub title: String,
    pub width: u32,
    pub height: u32,
    /// Warna latar RGB 0..1.
    pub clear_color: [f32; 3],
    /// Arah menuju cahaya Lambert (tidak harus ternormalisasi).
    pub light_dir: [f32; 3],
}

impl Default for ViewportOptions {
    fn default() -> Self {
        ViewportOptions {
            title: "Sculpta Viewport".to_string(),
            width: 1100,
            height: 800,
            clear_color: [0.05, 0.06, 0.08],
            light_dir: DEFAULT_LIGHT_DIR,
        }
    }
}

#[derive(Debug)]
pub enum ViewportError {
    EmptyMesh,
    IndexCountNotMultipleOf3(usize),
    ColorCountMismatch { colors: usize, vertices: usize },
    IndexOutOfBounds { index: u32, vertex_count: usize },
    /// Event loop / jendela gagal dibuat (mis. tidak ada display).
    EventLoop(String),
    /// Tidak ada adapter GPU yang cocok.
    NoAdapter,
    /// Perangkat GPU gagal dibuat.
    Device(String),
    /// Screenshot headless gagal (adapter/readback/encode).
    Screenshot(String),
    /// Gagal menulis berkas.
    Io(String),
}

impl fmt::Display for ViewportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ViewportError::EmptyMesh => write!(f, "mesh kosong (tidak ada vertex/indeks)"),
            ViewportError::IndexCountNotMultipleOf3(n) => {
                write!(f, "jumlah indeks {n} bukan kelipatan 3")
            }
            ViewportError::ColorCountMismatch { colors, vertices } => write!(
                f,
                "jumlah warna {colors} tidak sama dengan jumlah vertex {vertices}"
            ),
            ViewportError::IndexOutOfBounds { index, vertex_count } => write!(
                f,
                "indeks {index} di luar jangkauan ({vertex_count} vertex)"
            ),
            ViewportError::EventLoop(e) => write!(f, "gagal membuka jendela/event loop: {e}"),
            ViewportError::NoAdapter => write!(f, "tidak ada adapter GPU yang cocok"),
            ViewportError::Device(e) => write!(f, "gagal membuat perangkat GPU: {e}"),
            ViewportError::Screenshot(e) => write!(f, "screenshot headless gagal: {e}"),
            ViewportError::Io(e) => write!(f, "gagal berkas: {e}"),
        }
    }
}

impl std::error::Error for ViewportError {}

fn clamp01(c: [f64; 3]) -> [f32; 3] {
    [
        c[0].clamp(0.0, 1.0) as f32,
        c[1].clamp(0.0, 1.0) as f32,
        c[2].clamp(0.0, 1.0) as f32,
    ]
}

/// Konversi Scene sculpta-core menjadi satu mesh viewport.
/// Hanya objek `visible`. Warna: `vertex_colors` bila selaras,
/// else `face_colors` (vertex diekspansi per-face), else warna objek.
pub fn mesh_from_scene(scene: &sculpta_core::Scene) -> ViewportMesh {
    let mut out = ViewportMesh::default();
    for obj in scene.objects.iter().filter(|o| o.visible) {
        let triangle_start = out.indices.len() / 3;
        let mesh = &obj.mesh;
        let has_vc = mesh.vertex_colors.len() == mesh.vertices.len()
            && !mesh.vertices.is_empty();
        let has_fc = !has_vc
            && mesh.face_colors.len() == mesh.faces.len()
            && !mesh.faces.is_empty();
        if has_fc {
            // Ekspansi: tiap face dapat vertex sendiri dengan warna face.
            for (fi, face) in mesh.faces.iter().enumerate() {
                let base = out.vertices.len() as u32;
                let color = clamp01(mesh.face_colors[fi]);
                for &vi in face {
                    let v = mesh.vertices[vi as usize];
                    out.vertices.push([v[0] as f32, v[1] as f32, v[2] as f32]);
                    out.colors.push(color);
                }
                out.indices.extend_from_slice(&[base, base + 1, base + 2]);
            }
        } else {
            let base = out.vertices.len() as u32;
            for (i, v) in mesh.vertices.iter().enumerate() {
                out.vertices.push([v[0] as f32, v[1] as f32, v[2] as f32]);
                out.colors.push(if has_vc {
                    clamp01(mesh.vertex_colors[i])
                } else {
                    clamp01(obj.color)
                });
            }
            for face in &mesh.faces {
                out.indices
                    .extend_from_slice(&[face[0] + base, face[1] + base, face[2] + base]);
            }
        }
        out.object_ranges.push(ObjectRange {
            name: obj.name.clone(),
            triangle_start,
            triangle_count: out.indices.len() / 3 - triangle_start,
        });
    }
    out
}

/// Buka viewport untuk mesh mentah. Memblokir sampai jendela ditutup.
/// `colors` boleh kosong (abu seragam) atau sepanjang `vertices`.
pub fn run_viewport(
    vertices: Vec<[f32; 3]>,
    indices: Vec<u32>,
    colors: Vec<[f32; 3]>,
) -> Result<(), ViewportError> {
    run_viewport_mesh(ViewportMesh::new(vertices, indices, colors))
}

pub fn run_viewport_mesh(mesh: ViewportMesh) -> Result<(), ViewportError> {
    run_viewport_mesh_with_options(mesh, ViewportOptions::default())
}

pub fn run_viewport_mesh_with_options(
    mesh: ViewportMesh,
    options: ViewportOptions,
) -> Result<(), ViewportError> {
    let prepared = PreparedMesh::prepare(&mesh)?;
    let event_loop = EventLoop::new()
        .map_err(|e| ViewportError::EventLoop(e.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App::new(mesh, prepared, options);
    event_loop
        .run_app(&mut app)
        .map_err(|e| ViewportError::EventLoop(e.to_string()))?;
    match app.init_error {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// Buka viewport untuk Scene sculpta-core (warna latar + arah
/// cahaya lampu pertama dari scene).
pub fn run_scene(scene: &sculpta_core::Scene) -> Result<(), ViewportError> {
    let mesh = mesh_from_scene(scene);
    let center = mesh_center(&mesh);
    let options = ViewportOptions {
        clear_color: clamp01(scene.background),
        light_dir: light_dir_from_scene(scene, center),
        ..ViewportOptions::default()
    };
    run_viewport_mesh_with_options(mesh, options)
}

/// Pusat kotak pembatas mesh (untuk arah lampu point dsb.).
pub fn mesh_center(mesh: &ViewportMesh) -> [f32; 3] {
    if mesh.vertices.is_empty() {
        return [0.0; 3];
    }
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for v in &mesh.vertices {
        for i in 0..3 {
            lo[i] = lo[i].min(v[i]);
            hi[i] = hi[i].max(v[i]);
        }
    }
    [
        (lo[0] + hi[0]) * 0.5,
        (lo[1] + hi[1]) * 0.5,
        (lo[2] + hi[2]) * 0.5,
    ]
}

// ---------------------------------------------------------------------
// Kamera orbit (Z ke atas, mengikuti sculpta-core)
// ---------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct OrbitCamera {
    pub target: [f32; 3],
    /// Sudut mengelilingi sumbu Z, radian.
    pub yaw: f32,
    /// Ketinggian kamera di atas bidang XY, radian (-~83°..~83°).
    pub pitch: f32,
    pub distance: f32,
    pub fov_y_deg: f32,
    /// Batas zoom, diisi dari ukuran mesh.
    pub min_distance: f32,
    pub max_distance: f32,
}

impl OrbitCamera {
    /// Kamera awal membingkai bola pembatas (center, radius) mesh,
    /// dari arah mirip kamera default sculpta-core ([7,-7,5]).
    pub fn framing(center: [f32; 3], radius: f32) -> Self {
        let radius = radius.max(0.001);
        OrbitCamera {
            target: center,
            yaw: (-7.0f32).atan2(7.0),
            pitch: 0.47,
            distance: radius * 2.9,
            fov_y_deg: 50.0,
            min_distance: radius * 0.05,
            max_distance: radius * 60.0,
        }
    }

    pub fn eye(&self) -> [f32; 3] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        [
            self.target[0] + self.distance * cp * cy,
            self.target[1] + self.distance * cp * sy,
            self.target[2] + self.distance * sp,
        ]
    }

    /// Drag orbit: dx/dy dalam piksel.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.45, 1.45);
    }

    /// Pan: geser target mengikuti gerakan mouse (piksel),
    /// seolah menyeret scene.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        let eye = self.eye();
        let fwd = norm3(sub3(self.target, eye));
        let right = norm3(cross3(fwd, [0.0, 0.0, 1.0]));
        let up = cross3(right, fwd);
        let scale = self.distance * 0.0016;
        for i in 0..3 {
            self.target[i] += (-right[i] * dx + up[i] * dy) * scale;
        }
    }

    /// Zoom roda mouse: delta positif = mendekat.
    pub fn zoom(&mut self, delta: f32) {
        self.distance = (self.distance * (-delta * 0.12).exp())
            .clamp(self.min_distance, self.max_distance);
    }

    /// Matriks view-projection (kolom-mayor, siap uniform WGSL).
    pub fn view_proj(&self, aspect: f32, scene_radius: f32) -> [[f32; 4]; 4] {
        let near = (scene_radius * 0.01).min(self.distance * 0.5).max(1e-4);
        let far = self.distance + scene_radius * 20.0 + 10.0;
        let proj = perspective_rh_zo(self.fov_y_deg.to_radians(), aspect.max(0.01), near, far);
        let view = look_at_rh(self.eye(), self.target, [0.0, 0.0, 1.0]);
        mul4(proj, view)
    }
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm3(a: [f32; 3]) -> [f32; 3] {
    let l = dot3(a, a).sqrt();
    if l == 0.0 { [0.0, 0.0, 1.0] } else { [a[0] / l, a[1] / l, a[2] / l] }
}

/// Perspektif tangan-kanan, clip Z 0..1 (konvensi wgpu/WebGPU).
fn perspective_rh_zo(fov_y: f32, aspect: f32, near: f32, far: f32) -> [[f32; 4]; 4] {
    let f = 1.0 / (fov_y * 0.5).tan();
    [
        [f / aspect, 0.0, 0.0, 0.0],
        [0.0, f, 0.0, 0.0],
        [0.0, 0.0, far / (near - far), -1.0],
        [0.0, 0.0, (near * far) / (near - far), 0.0],
    ]
}

fn look_at_rh(eye: [f32; 3], target: [f32; 3], up: [f32; 3]) -> [[f32; 4]; 4] {
    let f = norm3(sub3(target, eye));
    let s = norm3(cross3(f, up));
    let u = cross3(s, f);
    [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-dot3(s, eye), -dot3(u, eye), dot3(f, eye), 1.0],
    ]
}

fn mul4(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0f32; 4]; 4];
    for col in 0..4 {
        for row in 0..4 {
            out[col][row] = (0..4).map(|k| a[k][row] * b[col][k]).sum();
        }
    }
    out
}

// ---------------------------------------------------------------------
// Persiapan mesh GPU: normal halus + bola pembatas
// ---------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    color: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    mvp: [[f32; 4]; 4],
    /// Arah menuju cahaya (xyz), w tidak dipakai.
    light_dir: [f32; 4],
    /// Tint seleksi: rgb warna, a = kekuatan campur (0 = mati).
    tint: [f32; 4],
}

impl Uniforms {
    fn new(
        camera: &OrbitCamera,
        aspect: f32,
        scene_radius: f32,
        tint: [f32; 4],
        light_dir: [f32; 3],
    ) -> Self {
        Uniforms {
            mvp: camera.view_proj(aspect, scene_radius),
            light_dir: [light_dir[0], light_dir[1], light_dir[2], 0.0],
            tint,
        }
    }
}

/// Tint oranye untuk objek terseleksi.
const SELECTION_TINT: [f32; 4] = [1.0, 0.55, 0.1, 0.45];

struct PreparedMesh {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    center: [f32; 3],
    radius: f32,
}

impl PreparedMesh {
    fn prepare(mesh: &ViewportMesh) -> Result<Self, ViewportError> {
        mesh.validate()?;
        // Normal halus: rata-rata normal face berbobot luas.
        let mut normals = vec![[0.0f32; 3]; mesh.vertices.len()];
        for tri in mesh.indices.chunks_exact(3) {
            let (a, b, c) = (
                mesh.vertices[tri[0] as usize],
                mesh.vertices[tri[1] as usize],
                mesh.vertices[tri[2] as usize],
            );
            let n = cross3(sub3(b, a), sub3(c, a));
            for &i in tri {
                let acc = &mut normals[i as usize];
                acc[0] += n[0];
                acc[1] += n[1];
                acc[2] += n[2];
            }
        }
        let default_color = [0.8, 0.8, 0.82];
        let vertices: Vec<Vertex> = mesh
            .vertices
            .iter()
            .enumerate()
            .map(|(i, &position)| Vertex {
                position,
                normal: norm3(normals[i]),
                color: mesh.colors.get(i).copied().unwrap_or(default_color),
            })
            .collect();
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for v in &mesh.vertices {
            for i in 0..3 {
                lo[i] = lo[i].min(v[i]);
                hi[i] = hi[i].max(v[i]);
            }
        }
        let center = [
            (lo[0] + hi[0]) * 0.5,
            (lo[1] + hi[1]) * 0.5,
            (lo[2] + hi[2]) * 0.5,
        ];
        let radius = mesh
            .vertices
            .iter()
            .map(|v| dot3(sub3(*v, center), sub3(*v, center)).sqrt())
            .fold(0.0f32, f32::max)
            .max(0.001);
        Ok(PreparedMesh {
            vertices,
            indices: mesh.indices.clone(),
            center,
            radius,
        })
    }
}

const SHADER: &str = r#"
struct Uniforms {
    mvp: mat4x4<f32>,
    light_dir: vec4<f32>,
    tint: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: Uniforms;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
}
struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) color: vec3<f32>,
}

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip = u.mvp * vec4<f32>(in.position, 1.0);
    out.normal = in.normal;
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let l = normalize(u.light_dir.xyz);
    // Half-Lambert: sisi gelap tidak hitam pekat.
    let wrap = dot(n, l) * 0.5 + 0.5;
    let shade = 0.30 + 0.70 * wrap * wrap;
    let base = in.color * shade;
    return vec4<f32>(mix(base, u.tint.rgb, u.tint.a), 1.0);
}
"#;

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<Vertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute {
                offset: 0,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 12,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: 24,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x3,
            },
        ],
    }
}

fn make_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    topology: wgpu::PrimitiveTopology,
    polygon_mode: wgpu::PolygonMode,
    depth_write: bool,
    depth_compare: wgpu::CompareFunction,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sculpta-viewport-pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &[vertex_layout()],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::REPLACE),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        primitive: wgpu::PrimitiveState {
            topology,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            // Dua sisi: mesh terbuka tetap terlihat dari belakang.
            cull_mode: None,
            unclipped_depth: false,
            polygon_mode,
            conservative: false,
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: depth_write,
            depth_compare,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

/// Renderer scene bersama untuk jendela interaktif dan screenshot
/// offscreen: pipeline mesh (+wireframe bila adapter mendukung
/// `POLYGON_MODE_LINE`), pipeline garis gizmo, buffer mesh/gizmo,
/// uniform biasa + uniform tint seleksi.
struct SceneRenderer {
    pipeline: wgpu::RenderPipeline,
    /// Highlight seleksi: tanpa tulis depth, LessEqual supaya
    /// segitiga yang sama persis tetap lolos di atas gambar mesh.
    highlight_pipeline: wgpu::RenderPipeline,
    wireframe_pipeline: Option<wgpu::RenderPipeline>,
    line_pipeline: wgpu::RenderPipeline,
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    num_indices: u32,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    highlight_uniform_buffer: wgpu::Buffer,
    highlight_bind_group: wgpu::BindGroup,
    gizmo_buffer: wgpu::Buffer,
}

impl SceneRenderer {
    fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        mesh: &PreparedMesh,
        wireframe_supported: bool,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sculpta-viewport-shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("sculpta-viewport-uniforms"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
        let pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("sculpta-viewport-layout"),
                bind_group_layouts: &[&bind_group_layout],
                push_constant_ranges: &[],
            });
        let pipeline = make_pipeline(
            device, &pipeline_layout, &shader, format,
            wgpu::PrimitiveTopology::TriangleList, wgpu::PolygonMode::Fill,
            true, wgpu::CompareFunction::Less,
        );
        let highlight_pipeline = make_pipeline(
            device, &pipeline_layout, &shader, format,
            wgpu::PrimitiveTopology::TriangleList, wgpu::PolygonMode::Fill,
            false, wgpu::CompareFunction::LessEqual,
        );
        let wireframe_pipeline = wireframe_supported.then(|| {
            make_pipeline(
                device, &pipeline_layout, &shader, format,
                wgpu::PrimitiveTopology::TriangleList, wgpu::PolygonMode::Line,
                true, wgpu::CompareFunction::Less,
            )
        });
        // Gizmo: garis di atas mesh, tidak menulis depth.
        let line_pipeline = make_pipeline(
            device, &pipeline_layout, &shader, format,
            wgpu::PrimitiveTopology::LineList, wgpu::PolygonMode::Fill,
            false, wgpu::CompareFunction::LessEqual,
        );
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sculpta-viewport-vertices"),
            contents: bytemuck::cast_slice(&mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("sculpta-viewport-indices"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let make_uniform = |label: &str| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: std::mem::size_of::<Uniforms>() as wgpu::BufferAddress,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &bind_group_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            (buffer, bind_group)
        };
        let (uniform_buffer, bind_group) = make_uniform("sculpta-viewport-uniform");
        let (highlight_uniform_buffer, highlight_bind_group) =
            make_uniform("sculpta-viewport-uniform-highlight");
        let gizmo_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sculpta-viewport-gizmo"),
            size: (gizmo::GIZMO_VERTEX_COUNT * std::mem::size_of::<Vertex>())
                as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        SceneRenderer {
            pipeline,
            highlight_pipeline,
            wireframe_pipeline,
            line_pipeline,
            vertex_buffer,
            index_buffer,
            num_indices: mesh.indices.len() as u32,
            uniform_buffer,
            bind_group,
            highlight_uniform_buffer,
            highlight_bind_group,
            gizmo_buffer,
        }
    }

    fn wireframe_supported(&self) -> bool {
        self.wireframe_pipeline.is_some()
    }

    /// Unggah uniform + vertex gizmo frame ini (sebelum submit).
    fn prepare(
        &self,
        queue: &wgpu::Queue,
        camera: &OrbitCamera,
        aspect: f32,
        scene_radius: f32,
        gizmo_at: Option<([f32; 3], f32)>,
        light_dir: [f32; 3],
    ) {
        queue.write_buffer(
            &self.uniform_buffer,
            0,
            bytemuck::bytes_of(&Uniforms::new(
                camera, aspect, scene_radius, [0.0; 4], light_dir,
            )),
        );
        queue.write_buffer(
            &self.highlight_uniform_buffer,
            0,
            bytemuck::bytes_of(&Uniforms::new(
                camera, aspect, scene_radius, SELECTION_TINT, light_dir,
            )),
        );
        if let Some((center, length)) = gizmo_at {
            let verts: Vec<Vertex> = gizmo::gizmo_vertices(center, length)
                .into_iter()
                .map(|v| Vertex {
                    position: v.position,
                    normal: [0.0, 0.0, 1.0],
                    color: v.color,
                })
                .collect();
            queue.write_buffer(&self.gizmo_buffer, 0, bytemuck::cast_slice(&verts));
        }
    }

    /// Gambar mesh (+highlight rentang indeks terseleksi, +gizmo)
    /// ke render pass yang sudah dibuka pemanggil.
    fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        state: &ViewState,
        selection_indices: Option<std::ops::Range<u32>>,
        show_gizmo: bool,
    ) {
        let mesh_pipeline = if state.wireframe {
            self.wireframe_pipeline.as_ref().unwrap_or(&self.pipeline)
        } else {
            &self.pipeline
        };
        pass.set_pipeline(mesh_pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.num_indices, 0, 0..1);
        if let Some(range) = selection_indices {
            if !range.is_empty() {
                pass.set_pipeline(&self.highlight_pipeline);
                pass.set_bind_group(0, &self.highlight_bind_group, &[]);
                pass.draw_indexed(range, 0, 0..1);
                pass.set_bind_group(0, &self.bind_group, &[]);
            }
        }
        if show_gizmo {
            pass.set_pipeline(&self.line_pipeline);
            pass.set_vertex_buffer(0, self.gizmo_buffer.slice(..));
            pass.draw(0..gizmo::GIZMO_VERTEX_COUNT as u32, 0..1);
        }
    }
}

fn make_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sculpta-viewport-depth"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Minta device, mengaktifkan `POLYGON_MODE_LINE` bila adapter
/// mendukungnya. Mengembalikan (device, queue, wireframe_didukung).
async fn request_device(
    adapter: &wgpu::Adapter,
) -> Result<(wgpu::Device, wgpu::Queue, bool), ViewportError> {
    let wireframe = adapter
        .features()
        .contains(wgpu::Features::POLYGON_MODE_LINE);
    let (device, queue) = adapter
        .request_device(
            &wgpu::DeviceDescriptor {
                label: Some("sculpta-viewport"),
                required_features: if wireframe {
                    wgpu::Features::POLYGON_MODE_LINE
                } else {
                    wgpu::Features::empty()
                },
                required_limits: wgpu::Limits::default(),
                memory_hints: wgpu::MemoryHints::default(),
            },
            None,
        )
        .await
        .map_err(|e| ViewportError::Device(e.to_string()))?;
    Ok((device, queue, wireframe))
}

struct GpuState {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: SceneRenderer,
    depth_view: wgpu::TextureView,
    clear_color: [f32; 3],
    light_dir: [f32; 3],
    scene_radius: f32,
}

impl GpuState {
    async fn new(
        window: Arc<Window>,
        mesh: &PreparedMesh,
        options: &ViewportOptions,
    ) -> Result<Self, ViewportError> {
        let size = window.inner_size();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });
        let surface = instance
            .create_surface(window)
            .map_err(|e| ViewportError::EventLoop(e.to_string()))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::default(),
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .ok_or(ViewportError::NoAdapter)?;
        let (device, queue, wireframe) = request_device(&adapter).await?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);
        let renderer = SceneRenderer::new(&device, format, mesh, wireframe);
        let depth_view = make_depth_view(&device, config.width, config.height);
        Ok(GpuState {
            surface,
            device,
            queue,
            config,
            renderer,
            depth_view,
            clear_color: options.clear_color,
            light_dir: options.light_dir,
            scene_radius: mesh.radius,
        })
    }

    fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.depth_view = make_depth_view(&self.device, width, height);
    }

    /// Gambar satu frame. `false` = harus keluar (GPU kehabisan memori).
    fn render(
        &mut self,
        window: &Window,
        camera: &OrbitCamera,
        state: &ViewState,
        selection_indices: Option<std::ops::Range<u32>>,
        gizmo_at: Option<([f32; 3], f32)>,
    ) -> bool {
        let aspect = self.config.width as f32 / self.config.height.max(1) as f32;
        self.renderer.prepare(
            &self.queue,
            camera,
            aspect,
            self.scene_radius,
            gizmo_at,
            self.light_dir,
        );

        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                let (w, h) = (self.config.width, self.config.height);
                self.resize(w, h);
                window.request_redraw();
                return true;
            }
            Err(wgpu::SurfaceError::OutOfMemory) => {
                eprintln!("sculpta-viewport: GPU kehabisan memori, keluar");
                return false;
            }
            Err(wgpu::SurfaceError::Timeout) => {
                window.request_redraw();
                return true;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("sculpta-viewport-encoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sculpta-viewport-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: self.clear_color[0] as f64,
                            g: self.clear_color[1] as f64,
                            b: self.clear_color[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            self.renderer
                .draw(&mut pass, state, selection_indices, gizmo_at.is_some());
        }
        self.queue.submit(std::iter::once(encoder.finish()));
        window.pre_present_notify();
        frame.present();
        true
    }
}

// ---------------------------------------------------------------------
// Screenshot headless (offscreen, tanpa jendela)
// ---------------------------------------------------------------------

/// Bukti hasil screenshot headless.
#[derive(Clone, Debug)]
pub struct ScreenshotInfo {
    pub path: std::path::PathBuf,
    pub width: u32,
    pub height: u32,
    /// Nama adapter wgpu yang dipakai (mis. llvmpipe/SwiftShader).
    pub adapter_name: String,
    pub backend: String,
    pub device_type: String,
    /// Ukuran berkas PNG tertulis.
    pub file_bytes: u64,
}

/// Render mesh offscreen ke PNG tanpa membuka jendela (panel
/// status overlay ikut digambar). Adapter software/CPU
/// (llvmpipe, SwiftShader, WARP) didahulukan bila ada, supaya
/// jalan di VM/headless; bila tidak ada adapter sama sekali
/// mengembalikan error berisi rincian enumerasi, bukan panic.
pub fn render_screenshot(
    mesh: &ViewportMesh,
    clear_color: [f32; 3],
    path: &std::path::Path,
    width: u32,
    height: u32,
) -> Result<ScreenshotInfo, ViewportError> {
    headless::render_mesh_screenshot(mesh, clear_color, path, width.max(1), height.max(1))
}

/// Screenshot headless langsung dari Scene sculpta-core: kamera,
/// lampu, dan latar dari scene + panel status (nama "SCENE").
/// Untuk nama/opsi sendiri pakai [`render_scene_headless`].
pub fn render_scene_screenshot(
    scene: &sculpta_core::Scene,
    path: &std::path::Path,
    width: u32,
    height: u32,
) -> Result<ScreenshotInfo, ViewportError> {
    render_scene_headless(
        scene,
        "scene",
        path,
        &HeadlessOptions { width, height, ..HeadlessOptions::default() },
    )
}

// ---------------------------------------------------------------------
// Aplikasi winit
// ---------------------------------------------------------------------

struct App {
    /// Mesh sumber (untuk ray picking per objek).
    source: ViewportMesh,
    mesh: PreparedMesh,
    options: ViewportOptions,
    camera: OrbitCamera,
    initial_camera: OrbitCamera,
    state: ViewState,
    selected: Option<PickHit>,
    window: Option<Arc<Window>>,
    gpu: Option<GpuState>,
    /// State machine drag murni (orbit/pan/klik/wheel), lihat drag.rs.
    drag: DragState,
    init_error: Option<ViewportError>,
}

impl App {
    fn new(source: ViewportMesh, mesh: PreparedMesh, options: ViewportOptions) -> Self {
        let camera = OrbitCamera::framing(mesh.center, mesh.radius);
        App {
            source,
            mesh,
            options,
            camera,
            initial_camera: camera,
            state: ViewState::default(),
            selected: None,
            window: None,
            gpu: None,
            drag: DragState::new(),
            init_error: None,
        }
    }

    fn redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Rentang indeks GPU objek terseleksi (atau segitiga tunggal
    /// bila mesh tidak membawa rentang objek).
    fn selection_indices(&self) -> Option<std::ops::Range<u32>> {
        let hit = self.selected.as_ref()?;
        if let Some(name) = &hit.object {
            if let Some(r) = self.source.object_ranges.iter().find(|r| &r.name == name) {
                return Some(
                    (r.triangle_start * 3) as u32
                        ..((r.triangle_start + r.triangle_count) * 3) as u32,
                );
            }
        }
        Some((hit.triangle * 3) as u32..(hit.triangle * 3 + 3) as u32)
    }

    /// Gizmo di titik kena seleksi, atau pusat mesh bila belum ada.
    fn gizmo_at(&self) -> Option<([f32; 3], f32)> {
        if !self.state.gizmo {
            return None;
        }
        match &self.selected {
            Some(hit) => Some((
                hit.point,
                (self.mesh.radius * 0.35).min(self.camera.distance * 0.2),
            )),
            None => Some((
                self.mesh.center,
                (self.mesh.radius * 0.55).min(self.camera.distance * 0.28),
            )),
        }
    }

    fn pick_at(&mut self, x: f64, y: f64) {
        let Some(window) = &self.window else {
            return;
        };
        let size = window.inner_size();
        self.selected = pick_pixel(
            &self.source,
            &self.camera,
            x as f32,
            y as f32,
            size.width as f32,
            size.height as f32,
        );
        match &self.selected {
            Some(hit) => {
                let name = hit.object.as_deref().unwrap_or("(mesh mentah)");
                println!(
                    "sculpta-viewport: terpilih {name} (segitiga {}, jarak {:.2})",
                    hit.triangle, hit.distance
                );
                window.set_title(&format!("{} — terpilih: {name}", self.options.title));
            }
            None => {
                println!("sculpta-viewport: klik kosong, seleksi dibersihkan");
                window.set_title(&self.options.title);
            }
        }
        self.redraw();
    }
}

fn key_from_code(code: KeyCode) -> Key {
    match code {
        KeyCode::ArrowLeft => Key::Left,
        KeyCode::ArrowRight => Key::Right,
        KeyCode::ArrowUp => Key::Up,
        KeyCode::ArrowDown => Key::Down,
        KeyCode::KeyW => Key::W,
        KeyCode::KeyA => Key::A,
        KeyCode::KeyS => Key::S,
        KeyCode::KeyD => Key::D,
        KeyCode::Equal | KeyCode::NumpadAdd => Key::Plus,
        KeyCode::Minus | KeyCode::NumpadSubtract => Key::Minus,
        KeyCode::KeyR => Key::R,
        KeyCode::KeyF => Key::F,
        KeyCode::KeyG => Key::G,
        KeyCode::Escape => Key::Escape,
        KeyCode::KeyQ => Key::Q,
        _ => Key::Other,
    }
}

fn drag_button(button: MouseButton) -> Option<DragButton> {
    match button {
        MouseButton::Left => Some(DragButton::Left),
        MouseButton::Right => Some(DragButton::Right),
        MouseButton::Middle => Some(DragButton::Middle),
        _ => None,
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gpu.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.options.title.clone())
            .with_inner_size(LogicalSize::new(self.options.width, self.options.height));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.init_error = Some(ViewportError::EventLoop(e.to_string()));
                event_loop.exit();
                return;
            }
        };
        match pollster::block_on(GpuState::new(window.clone(), &self.mesh, &self.options)) {
            Ok(gpu) => {
                self.window = Some(window);
                self.gpu = Some(gpu);
                self.redraw();
            }
            Err(e) => {
                self.init_error = Some(e);
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(gpu) = &mut self.gpu {
                    gpu.resize(size.width, size.height);
                }
                self.redraw();
            }
            WindowEvent::RedrawRequested => {
                let selection = self.selection_indices();
                let gizmo_at = self.gizmo_at();
                if let (Some(gpu), Some(window)) = (&mut self.gpu, &self.window) {
                    if !gpu.render(window, &self.camera, &self.state, selection, gizmo_at) {
                        event_loop.exit();
                    }
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.drag.set_shift(modifiers.state().shift_key());
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key: PhysicalKey::Code(code),
                        state: ElementState::Pressed,
                        ..
                    },
                ..
            } => {
                let action = action_for_key(key_from_code(code));
                if action == KeyAction::Quit {
                    event_loop.exit();
                } else {
                    if action == KeyAction::ToggleWireframe
                        && !self.state.wireframe
                        && self
                            .gpu
                            .as_ref()
                            .map_or(false, |g| !g.renderer.wireframe_supported())
                    {
                        eprintln!(
                            "sculpta-viewport: wireframe tidak didukung adapter ini \
                             (POLYGON_MODE_LINE tidak tersedia)"
                        );
                    }
                    if apply_action(
                        action,
                        &mut self.camera,
                        &self.initial_camera,
                        &mut self.state,
                    ) {
                        self.redraw();
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(button) = drag_button(button) else {
                    return;
                };
                let (x, y) = self.drag.last_cursor().unwrap_or((0.0, 0.0));
                match state {
                    ElementState::Pressed => self.drag.mouse_down(button, x, y),
                    ElementState::Released => {
                        if let DragEvent::Click { x, y } = self.drag.mouse_up(button, x, y) {
                            self.pick_at(x, y);
                        }
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self
                    .drag
                    .mouse_move(position.x, position.y, &mut self.camera)
                {
                    self.redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 40.0) as f32,
                };
                if self.drag.wheel(amount, &mut self.camera) {
                    self.redraw();
                }
            }
            WindowEvent::Focused(false) => self.drag.cancel(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validasi_menolak_indeks_rusak() {
        let mesh = ViewportMesh::new(
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            vec![0, 1, 7],
            vec![],
        );
        assert!(matches!(
            mesh.validate(),
            Err(ViewportError::IndexOutOfBounds { index: 7, .. })
        ));
        let mesh = ViewportMesh::new(vec![[0.0; 3]], vec![0, 0], vec![]);
        assert!(matches!(
            mesh.validate(),
            Err(ViewportError::IndexCountNotMultipleOf3(2))
        ));
    }

    #[test]
    fn scene_jadi_mesh_berwarna_objek() {
        let r = sculpta_core::run_script("box kotak 2 2 2\ncolor kotak 1 0 0\n").unwrap();
        let mesh = mesh_from_scene(&r.scene);
        mesh.validate().unwrap();
        assert_eq!(mesh.colors.len(), mesh.vertices.len());
        assert!(mesh.colors.iter().all(|c| *c == [1.0, 0.0, 0.0]));
        assert_eq!(mesh.indices.len() % 3, 0);
    }

    #[test]
    fn warna_face_mengekspansi_vertex() {
        let mut mesh = sculpta_core::prim::box_mesh("kotak", 1.0, 1.0, 1.0);
        let faces = mesh.faces.len();
        mesh.face_colors = vec![[0.0, 1.0, 0.0]; faces];
        let mut scene = sculpta_core::Scene::default();
        scene
            .objects
            .push(sculpta_core::Object::new("kotak", mesh));
        let out = mesh_from_scene(&scene);
        out.validate().unwrap();
        assert_eq!(out.vertices.len(), faces * 3);
        assert!(out.colors.iter().all(|c| *c == [0.0, 1.0, 0.0]));
    }

    #[test]
    fn kamera_zoom_dan_pitch_terbatas() {
        let mut cam = OrbitCamera::framing([0.0; 3], 2.0);
        cam.zoom(10_000.0);
        assert_eq!(cam.distance, cam.min_distance);
        cam.zoom(-10_000.0);
        assert_eq!(cam.distance, cam.max_distance);
        cam.orbit(0.0, 100_000.0);
        assert!(cam.pitch <= 1.45);
        // Matriks tidak mengandung NaN.
        let m = cam.view_proj(1.5, 2.0);
        assert!(m.iter().flatten().all(|v| v.is_finite()));
    }
}
