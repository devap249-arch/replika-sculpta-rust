//! Render headless sebagai alat nyata: muat berkas `.sculpt`,
//! render satu gambar GPU ke PNG, atau turntable (orbit N frame)
//! menjadi PNG sequence + GIF/MP4 via ffmpeg bila tersedia.
//!
//! Memuat script: perintah berefek samping berkas di dalam script
//! (`render`, `renderanim`, `exportusd`, `exportfbx`, serta bentuk
//! sub-perintah `grease render/anim`, `seq render`, `comp output`)
//! **dilewati** (diganti komentar, nomor baris tetap) supaya
//! membuka scene untuk viewport tidak ikut menjalankan render CPU
//! / export / ffmpeg dari script-nya. Perintah lain (termasuk
//! `import`, yang membaca berkas relatif terhadap direktori kerja)
//! dijalankan apa adanya oleh sculpta-core.
//!
//! Kamera & lampu diambil dari scene sebisanya: kamera DSL menjadi
//! kamera orbit awal (target/jarak/yaw/pitch/fov), lampu pertama
//! (sun lebih dulu) menjadi arah cahaya Lambert viewport. Material
//! PBR/tekstur/bayangan scene tidak ikut — itu wilayah render CPU
//! sculpta-core; di sini warna vertex/face/objek saja.

use std::path::{Path, PathBuf};

use crate::font;
use crate::png;
use crate::{
    clamp01, make_depth_view, mesh_from_scene, norm3, request_device, sub3, OrbitCamera,
    PreparedMesh, SceneRenderer, ScreenshotInfo, ViewState, ViewportError, ViewportMesh,
};

/// Arah cahaya bawaan viewport (menuju cahaya), dipakai bila scene
/// tidak punya lampu.
pub const DEFAULT_LIGHT_DIR: [f32; 3] = [0.45, -0.35, 0.82];

/// Hasil memuat berkas `.sculpt`.
pub struct LoadedScene {
    pub scene: sculpta_core::Scene,
    /// Nama tampilan (nama berkas tanpa ekstensi).
    pub name: String,
    /// Baris perintah berefek samping yang dilewati (teks aslinya).
    pub skipped: Vec<String>,
    /// Log sculpta-core saat menjalankan script.
    pub log: Vec<String>,
}

/// Apakah satu baris script perintah berefek samping berkas yang
/// harus dilewati saat memuat scene untuk viewport.
fn is_side_effect_line(text: &str) -> bool {
    let mut tok = text.split_whitespace();
    match tok.next() {
        Some("render" | "renderanim" | "exportusd" | "exportfbx") => true,
        Some("grease" | "seq" | "comp") => {
            matches!(tok.next(), Some("render" | "anim" | "output"))
        }
        _ => false,
    }
}

/// Ganti baris berefek samping dengan komentar (nomor baris tetap
/// untuk pesan error). Mengembalikan (script_bersih, baris_dilewati).
pub fn strip_side_effects(src: &str) -> (String, Vec<String>) {
    let mut skipped = Vec::new();
    let mut out = String::with_capacity(src.len());
    for raw in src.lines() {
        let text = raw.split('#').next().unwrap_or("").trim();
        if is_side_effect_line(text) {
            skipped.push(text.to_string());
            out.push_str("# dilewati viewport headless: ");
            out.push_str(text);
        } else {
            out.push_str(raw);
        }
        out.push('\n');
    }
    (out, skipped)
}

/// Jalankan script `.sculpt` dari teks menjadi Scene (perintah
/// berefek samping dilewati, lihat [`strip_side_effects`]).
pub fn load_scene_script(
    src: &str,
    name: &str,
) -> Result<LoadedScene, ViewportError> {
    let (clean, skipped) = strip_side_effects(src);
    let result = sculpta_core::run_script(&clean).map_err(|e| {
        ViewportError::Screenshot(format!("script '{name}' gagal: {e}"))
    })?;
    Ok(LoadedScene {
        scene: result.scene,
        name: name.to_string(),
        skipped,
        log: result.log,
    })
}

/// Muat berkas `.sculpt` dari disk.
pub fn load_scene_file(path: &Path) -> Result<LoadedScene, ViewportError> {
    let src = std::fs::read_to_string(path).map_err(|e| {
        ViewportError::Io(format!("tidak bisa membaca {}: {e}", path.display()))
    })?;
    let name = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "scene".to_string());
    load_scene_script(&src, &name)
}

/// Kamera orbit dari kamera DSL scene. `center`/`radius` mesh hanya
/// untuk batas zoom. Pitch di-clamp ke batas orbit viewport
/// (±1,45 rad) supaya tidak terbalik di kutub.
pub fn camera_from_scene(
    scene: &sculpta_core::Scene,
    center: [f32; 3],
    radius: f32,
) -> OrbitCamera {
    let cam = &scene.camera;
    let target = [
        cam.target[0] as f32,
        cam.target[1] as f32,
        cam.target[2] as f32,
    ];
    let offset = [
        cam.position[0] as f32 - target[0],
        cam.position[1] as f32 - target[1],
        cam.position[2] as f32 - target[2],
    ];
    let distance = (offset[0] * offset[0] + offset[1] * offset[1] + offset[2] * offset[2])
        .sqrt()
        .max(0.001);
    let framing = OrbitCamera::framing(center, radius);
    OrbitCamera {
        target,
        yaw: offset[1].atan2(offset[0]),
        pitch: (offset[2] / distance).asin().clamp(-1.45, 1.45),
        distance,
        fov_y_deg: (cam.fov_deg as f32).clamp(5.0, 170.0),
        min_distance: framing.min_distance.min(distance * 0.5),
        max_distance: framing.max_distance.max(distance * 2.0),
    }
}

/// Arah menuju cahaya dari lampu scene: sun didahulukan
/// (-direction), lalu spot (-direction), lalu point (dari pusat
/// mesh menuju posisi lampu). Tanpa lampu: [`DEFAULT_LIGHT_DIR`].
pub fn light_dir_from_scene(scene: &sculpta_core::Scene, center: [f32; 3]) -> [f32; 3] {
    use sculpta_core::mesh::LightKind;
    let neg = |v: [f64; 3]| norm3([-(v[0] as f32), -(v[1] as f32), -(v[2] as f32)]);
    if let Some(l) = scene.lights.iter().find(|l| l.kind == LightKind::Sun) {
        return neg(l.direction);
    }
    if let Some(l) = scene.lights.iter().find(|l| l.kind == LightKind::Spot) {
        return neg(l.direction);
    }
    if let Some(l) = scene.lights.iter().find(|l| l.kind == LightKind::Point) {
        let pos = [l.position[0] as f32, l.position[1] as f32, l.position[2] as f32];
        return norm3(sub3(pos, center));
    }
    norm3(DEFAULT_LIGHT_DIR)
}

fn light_summary(scene: &sculpta_core::Scene) -> String {
    use sculpta_core::mesh::LightKind;
    if scene.lights.is_empty() {
        return "LIGHTS: 0 (DEFAULT)".to_string();
    }
    let kinds: Vec<&str> = scene
        .lights
        .iter()
        .map(|l| match l.kind {
            LightKind::Sun => "SUN",
            LightKind::Point => "POINT",
            LightKind::Spot => "SPOT",
        })
        .collect();
    format!("LIGHTS: {} ({})", scene.lights.len(), kinds.join("+"))
}

/// Baris teks panel status overlay untuk satu frame.
pub fn status_lines(
    name: &str,
    scene: &sculpta_core::Scene,
    mesh: &ViewportMesh,
    camera: &OrbitCamera,
    frame: Option<(usize, usize)>,
) -> Vec<String> {
    let visible = scene.objects.iter().filter(|o| o.visible).count();
    let mut lines = vec![
        format!("SCENE: {}", name.to_uppercase()),
        format!(
            "OBJECTS: {} ({} VISIBLE) VERTICES: {} TRIANGLES: {}",
            scene.objects.len(),
            visible,
            mesh.vertices.len(),
            mesh.indices.len() / 3
        ),
        format!(
            "CAMERA: YAW {:.1} PITCH {:.1} DIST {:.2} FOV {:.0}",
            camera.yaw.to_degrees(),
            camera.pitch.to_degrees(),
            camera.distance,
            camera.fov_y_deg
        ),
        light_summary(scene),
    ];
    if let Some((i, n)) = frame {
        lines.push(format!("FRAME: {}/{}", i + 1, n));
    }
    lines
}

/// Kamera turntable: orbit penuh 360° mengelilingi target kamera
/// dasar, pitch/jarak/fov tetap. Frame pertama = kamera dasar.
pub fn turntable_cameras(base: &OrbitCamera, frames: usize) -> Vec<OrbitCamera> {
    (0..frames)
        .map(|i| {
            let mut cam = *base;
            cam.yaw = base.yaw + std::f32::consts::TAU * i as f32 / frames.max(1) as f32;
            cam
        })
        .collect()
}

/// Opsi render headless satu gambar dari Scene.
#[derive(Clone, Copy, Debug)]
pub struct HeadlessOptions {
    pub width: u32,
    pub height: u32,
    /// Panel teks status di pojok kiri atas.
    pub overlay: bool,
    /// Gizmo sumbu di pusat mesh.
    pub gizmo: bool,
    /// Pakai kamera DSL scene; `false` = bingkai bola pembatas mesh.
    pub use_scene_camera: bool,
}

impl Default for HeadlessOptions {
    fn default() -> Self {
        HeadlessOptions {
            width: 960,
            height: 720,
            overlay: true,
            gizmo: true,
            use_scene_camera: true,
        }
    }
}

/// Bukti hasil turntable.
#[derive(Clone, Debug)]
pub struct TurntableInfo {
    pub png_paths: Vec<PathBuf>,
    pub gif_path: Option<PathBuf>,
    pub mp4_path: Option<PathBuf>,
    /// Peringatan non-fatal (mis. ffmpeg tidak ada: PNG sequence
    /// tetap dihasilkan).
    pub warnings: Vec<String>,
    pub adapter_name: String,
    pub backend: String,
    pub device_type: String,
}

pub(crate) struct FrameSpec {
    camera: OrbitCamera,
    status: Vec<String>,
}

pub(crate) struct AdapterInfo {
    name: String,
    backend: String,
    device_type: String,
}

/// Render satu gambar headless dari Scene ke PNG (GPU offscreen).
pub fn render_scene_headless(
    scene: &sculpta_core::Scene,
    name: &str,
    path: &Path,
    options: &HeadlessOptions,
) -> Result<ScreenshotInfo, ViewportError> {
    let mesh = mesh_from_scene(scene);
    let prepared = PreparedMesh::prepare(&mesh)?;
    let camera = if options.use_scene_camera {
        camera_from_scene(scene, prepared.center, prepared.radius)
    } else {
        OrbitCamera::framing(prepared.center, prepared.radius)
    };
    let frame = FrameSpec {
        camera,
        status: if options.overlay {
            status_lines(name, scene, &mesh, &camera, None)
        } else {
            Vec::new()
        },
    };
    let (frames, adapter) = pollster::block_on(render_frames_async(
        &prepared,
        clamp01(scene.background),
        light_dir_from_scene(scene, prepared.center),
        options.gizmo,
        options.width.max(1),
        options.height.max(1),
        &[frame],
    ))?;
    let png_bytes = png::encode_png_rgba(options.width.max(1), options.height.max(1), &frames[0]);
    write_file(path, &png_bytes)?;
    Ok(ScreenshotInfo {
        path: path.to_path_buf(),
        width: options.width.max(1),
        height: options.height.max(1),
        adapter_name: adapter.name,
        backend: adapter.backend,
        device_type: adapter.device_type,
        file_bytes: png_bytes.len() as u64,
    })
}

/// Render turntable GPU: orbit 360° dari kamera scene, `frames`
/// PNG sequence `<prefix>-0001.png` dst., plus GIF/MP4 via ffmpeg
/// bila diminta dan ffmpeg tersedia (gagal ffmpeg = peringatan,
/// PNG sequence tetap ada). Direktori prefix dibuat bila perlu.
#[allow(clippy::too_many_arguments)]
pub fn render_turntable(
    scene: &sculpta_core::Scene,
    name: &str,
    prefix: &Path,
    frames: usize,
    fps: f64,
    width: u32,
    height: u32,
    overlay: bool,
    make_gif: bool,
    make_mp4: bool,
) -> Result<TurntableInfo, ViewportError> {
    if frames == 0 {
        return Err(ViewportError::Screenshot(
            "turntable butuh frames >= 1".to_string(),
        ));
    }
    let (width, height) = (width.max(1), height.max(1));
    let mesh = mesh_from_scene(scene);
    let prepared = PreparedMesh::prepare(&mesh)?;
    let base = camera_from_scene(scene, prepared.center, prepared.radius);
    let specs: Vec<FrameSpec> = turntable_cameras(&base, frames)
        .into_iter()
        .enumerate()
        .map(|(i, camera)| FrameSpec {
            camera,
            status: if overlay {
                status_lines(name, scene, &mesh, &camera, Some((i, frames)))
            } else {
                Vec::new()
            },
        })
        .collect();
    let (rendered, adapter) = pollster::block_on(render_frames_async(
        &prepared,
        clamp01(scene.background),
        light_dir_from_scene(scene, prepared.center),
        true,
        width,
        height,
        &specs,
    ))?;

    if let Some(parent) = prefix.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                ViewportError::Io(format!("{}: {e}", parent.display()))
            })?;
        }
    }
    let mut png_paths = Vec::with_capacity(frames);
    for (i, rgba) in rendered.iter().enumerate() {
        let path = PathBuf::from(format!("{}-{:04}.png", prefix.display(), i + 1));
        write_file(&path, &png::encode_png_rgba(width, height, rgba))?;
        png_paths.push(path);
    }

    let mut warnings = Vec::new();
    let pattern = format!("{}-%04d.png", prefix.display());
    let gif_path = if make_gif {
        let out = PathBuf::from(format!("{}.gif", prefix.display()));
        match run_ffmpeg(&[
            "-y", "-framerate", &format!("{fps}"), "-i", &pattern,
            "-vf", "split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse",
            "-loop", "0",
            &out.display().to_string(),
        ]) {
            Ok(()) => Some(out),
            Err(e) => {
                warnings.push(format!("GIF gagal ({e}); PNG sequence tetap dihasilkan"));
                None
            }
        }
    } else {
        None
    };
    let mp4_path = if make_mp4 {
        let out = PathBuf::from(format!("{}.mp4", prefix.display()));
        match run_ffmpeg(&[
            "-y", "-framerate", &format!("{fps}"), "-i", &pattern,
            // H.264 yuv420p butuh dimensi genap.
            "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2",
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-movflags", "+faststart",
            &out.display().to_string(),
        ]) {
            Ok(()) => Some(out),
            Err(e) => {
                warnings.push(format!("MP4 gagal ({e}); PNG sequence tetap dihasilkan"));
                None
            }
        }
    } else {
        None
    };

    Ok(TurntableInfo {
        png_paths,
        gif_path,
        mp4_path,
        warnings,
        adapter_name: adapter.name,
        backend: adapter.backend,
        device_type: adapter.device_type,
    })
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), ViewportError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| ViewportError::Io(format!("{}: {e}", parent.display())))?;
        }
    }
    std::fs::write(path, bytes)
        .map_err(|e| ViewportError::Io(format!("{}: {e}", path.display())))
}

/// Jalankan ffmpeg (env `SCULPTA_FFMPEG` seperti sculpta-core).
fn run_ffmpeg(args: &[&str]) -> Result<(), String> {
    let ffmpeg = std::env::var("SCULPTA_FFMPEG").unwrap_or_else(|_| "ffmpeg".to_string());
    let out = std::process::Command::new(&ffmpeg)
        .args(args)
        .output()
        .map_err(|e| format!("ffmpeg tidak ditemukan ({ffmpeg}): {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let tail: String = String::from_utf8_lossy(&out.stderr)
            .lines()
            .rev()
            .take(3)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" | ");
        Err(format!("ffmpeg keluar {}: {tail}", out.status))
    }
}

/// Inti render offscreen multi-frame dalam satu sesi device:
/// adapter software/CPU didahulukan (llvmpipe/SwiftShader/WARP)
/// supaya jalan di VM/headless. Panel status digambar CPU-side ke
/// hasil readback sebelum encode PNG oleh pemanggil.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn render_frames_async(
    mesh: &PreparedMesh,
    clear_color: [f32; 3],
    light_dir: [f32; 3],
    gizmo: bool,
    width: u32,
    height: u32,
    frames: &[FrameSpec],
) -> Result<(Vec<Vec<u8>>, AdapterInfo), ViewportError> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..Default::default()
    });
    let adapters = instance.enumerate_adapters(wgpu::Backends::all());
    let enumerated: Vec<String> = adapters
        .iter()
        .map(|a| {
            let i = a.get_info();
            format!("{} ({:?}/{:?})", i.name, i.backend, i.device_type)
        })
        .collect();
    let adapter = adapters.into_iter().min_by_key(|a| match a.get_info().device_type {
        wgpu::DeviceType::Cpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::DiscreteGpu => 2,
        wgpu::DeviceType::VirtualGpu => 3,
        wgpu::DeviceType::Other => 4,
    });
    let adapter = match adapter {
        Some(a) => a,
        None => instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
            })
            .await
            .ok_or_else(|| {
                ViewportError::Screenshot(format!(
                    "tidak ada adapter wgpu (enumerasi kosong, fallback software juga tidak ada; \
                     terenumerasi: [{}]). Di Linux tanpa GPU pasang driver software \
                     (mis. mesa-vulkan-drivers/llvmpipe) atau arahkan VK_ICD_FILENAMES \
                     ke ICD SwiftShader bila tersedia",
                    enumerated.join(", ")
                ))
            })?,
    };
    let info = adapter.get_info();
    let (device, queue, wireframe) = request_device(&adapter).await?;

    let format = wgpu::TextureFormat::Rgba8UnormSrgb;
    let renderer = SceneRenderer::new(&device, format, mesh, wireframe);
    let aspect = width as f32 / height as f32;
    // Gizmo dibatasi relatif jarak kamera supaya lantai besar
    // tidak membuat sumbu melintasi seluruh gambar.
    let gizmo_len = frames
        .first()
        .map(|f| (mesh.radius * 0.55).min(f.camera.distance * 0.28))
        .unwrap_or(mesh.radius * 0.55);
    let gizmo_at = gizmo.then_some((mesh.center, gizmo_len));

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("sculpta-viewport-headless"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let depth_view = make_depth_view(&device, width, height);

    // Readback: baris di-padding ke kelipatan 256 byte.
    let unpadded_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_row = unpadded_row.div_ceil(align) * align;
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sculpta-viewport-readback"),
        size: (padded_row * height) as wgpu::BufferAddress,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut out_frames = Vec::with_capacity(frames.len());
    for frame in frames {
        renderer.prepare(&queue, &frame.camera, aspect, mesh.radius, gizmo_at, light_dir);
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("sculpta-viewport-headless-encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sculpta-viewport-headless-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: clear_color[0] as f64,
                            g: clear_color[1] as f64,
                            b: clear_color[2] as f64,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            renderer.draw(&mut pass, &ViewState::default(), None, gizmo);
        }
        encoder.copy_texture_to_buffer(
            wgpu::ImageCopyTexture {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::ImageCopyBuffer {
                buffer: &readback,
                layout: wgpu::ImageDataLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        queue.submit(std::iter::once(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|e| ViewportError::Screenshot(format!("map readback putus: {e}")))?
            .map_err(|e| ViewportError::Screenshot(format!("map readback gagal: {e}")))?;

        let mut rgba = Vec::with_capacity((unpadded_row * height) as usize);
        {
            let mapped = slice.get_mapped_range();
            for row in 0..height as usize {
                let start = row * padded_row as usize;
                rgba.extend_from_slice(&mapped[start..start + unpadded_row as usize]);
            }
        }
        readback.unmap();
        if !frame.status.is_empty() {
            font::draw_status_panel(&mut rgba, width, height, &frame.status);
        }
        out_frames.push(rgba);
    }

    Ok((
        out_frames,
        AdapterInfo {
            name: info.name,
            backend: format!("{:?}", info.backend),
            device_type: format!("{:?}", info.device_type),
        },
    ))
}

/// Render mesh mentah offscreen (dipakai `render_screenshot` di lib).
pub(crate) fn render_mesh_screenshot(
    mesh: &ViewportMesh,
    clear_color: [f32; 3],
    path: &Path,
    width: u32,
    height: u32,
) -> Result<ScreenshotInfo, ViewportError> {
    let prepared = PreparedMesh::prepare(mesh)?;
    let camera = OrbitCamera::framing(prepared.center, prepared.radius);
    let frame = FrameSpec {
        camera,
        status: vec![
            "SCENE: MESH".to_string(),
            format!(
                "OBJECTS: {} VERTICES: {} TRIANGLES: {}",
                mesh.object_ranges.len(),
                mesh.vertices.len(),
                mesh.indices.len() / 3
            ),
            format!(
                "CAMERA: YAW {:.1} PITCH {:.1} DIST {:.2} FOV {:.0}",
                camera.yaw.to_degrees(),
                camera.pitch.to_degrees(),
                camera.distance,
                camera.fov_y_deg
            ),
        ],
    };
    let (frames, adapter) = pollster::block_on(render_frames_async(
        &prepared,
        clear_color,
        DEFAULT_LIGHT_DIR,
        true,
        width,
        height,
        &[frame],
    ))?;
    let png_bytes = png::encode_png_rgba(width, height, &frames[0]);
    write_file(path, &png_bytes)?;
    Ok(ScreenshotInfo {
        path: path.to_path_buf(),
        width,
        height,
        adapter_name: adapter.name,
        backend: adapter.backend,
        device_type: adapter.device_type,
        file_bytes: png_bytes.len() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_melewati_render_dan_export_saja() {
        let src = "\
box kotak 1 1 1
render out/x.png raster 960 720
renderanim out/anim 1 24 gif out/a.gif
exportusd out/x.usda
grease render out/g.png
seq render out/s.mp4
comp output out/c.png
color kotak 1 0 0
# render komentar bukan perintah
camera 5 -5 4 look 0 0 0
";
        let (clean, skipped) = strip_side_effects(src);
        assert_eq!(skipped.len(), 6, "dilewati: {skipped:?}");
        // Nomor baris tetap: jumlah baris sama.
        assert_eq!(clean.lines().count(), src.lines().count());
        assert!(clean.contains("box kotak"));
        assert!(clean.contains("camera 5 -5 4"));
        assert!(!clean.lines().any(|l| l.starts_with("render out")));
    }

    #[test]
    fn load_script_tidak_menjalankan_render_cpu() {
        // Path render di direktori yang tidak ada: bila perintahnya
        // dijalankan, core akan membuat direktori + menulis PNG.
        // Di sini cukup buktikan scene termuat dan baris dilewati.
        let loaded = load_scene_script(
            "box kotak 2 2 2\ncolor kotak 1 0 0\nrender out/tidak-ada-xyz/x.png pathtrace 64 64 samples 4\n",
            "uji",
        )
        .unwrap();
        assert_eq!(loaded.scene.objects.len(), 1);
        assert_eq!(loaded.skipped.len(), 1);
        assert!(!Path::new("out/tidak-ada-xyz/x.png").exists());
    }

    #[test]
    fn kamera_dan_lampu_dari_scene() {
        let loaded = load_scene_script(
            "box kotak 1 1 1\ncamera 6.8 -7.8 4.6 look 0 0 0.9 fov 45\n\
             light sun -0.45 0.35 -1 energy 3\nlight point -4 -3 5 energy 40\n",
            "uji",
        )
        .unwrap();
        let cam = camera_from_scene(&loaded.scene, [0.0; 3], 2.0);
        assert_eq!(cam.target, [0.0, 0.0, 0.9]);
        assert!((cam.fov_y_deg - 45.0).abs() < 1e-4);
        // Mata kamera hasil konversi kembali ke posisi DSL.
        let eye = cam.eye();
        for (a, b) in eye.iter().zip([6.8f32, -7.8, 4.6]) {
            assert!((a - b).abs() < 1e-3, "eye {eye:?}");
        }
        // Sun didahulukan: arah menuju cahaya = -direction ternormalisasi.
        let dir = light_dir_from_scene(&loaded.scene, [0.0; 3]);
        assert!(dir[2] > 0.8 && dir[0] > 0.3 && dir[1] < 0.0, "dir {dir:?}");
        let len = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-5);
    }

    #[test]
    fn lampu_point_dan_tanpa_lampu() {
        let loaded = load_scene_script(
            "box k 1 1 1\nlight point 0 0 10 energy 10\n",
            "uji",
        )
        .unwrap();
        let dir = light_dir_from_scene(&loaded.scene, [0.0; 3]);
        assert!(dir[2] > 0.99, "point di atas: {dir:?}");
        let kosong = load_scene_script("box k 1 1 1\n", "uji").unwrap();
        let dir = light_dir_from_scene(&kosong.scene, [0.0; 3]);
        assert!(dir[2] > 0.0);
        assert!(light_summary(&kosong.scene).contains("DEFAULT"));
    }

    #[test]
    fn status_lines_lengkap() {
        let loaded = load_scene_script(
            "box a 1 1 1\nsphere b 1 16 8\nlight sun 0 0 -1\n",
            "contoh",
        )
        .unwrap();
        let mesh = mesh_from_scene(&loaded.scene);
        let cam = camera_from_scene(&loaded.scene, [0.0; 3], 2.0);
        let lines = status_lines("contoh", &loaded.scene, &mesh, &cam, Some((2, 24)));
        assert_eq!(lines[0], "SCENE: CONTOH");
        assert!(lines[1].contains("OBJECTS: 2 (2 VISIBLE)"));
        assert!(lines[1].contains(&format!("VERTICES: {}", mesh.vertices.len())));
        assert!(lines[2].starts_with("CAMERA: YAW"));
        assert_eq!(lines[3], "LIGHTS: 1 (SUN)");
        assert_eq!(lines[4], "FRAME: 3/24");
    }

    #[test]
    fn turntable_orbit_penuh_dan_frame_pertama_dasar() {
        let base = OrbitCamera::framing([1.0, 2.0, 3.0], 2.0);
        let cams = turntable_cameras(&base, 8);
        assert_eq!(cams.len(), 8);
        assert!((cams[0].yaw - base.yaw).abs() < 1e-6);
        assert!((cams[2].yaw - base.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        assert!((cams[4].yaw - base.yaw - std::f32::consts::PI).abs() < 1e-5);
        // Target/jarak/pitch tidak berubah; mata mengelilingi target.
        for c in &cams {
            assert_eq!(c.target, base.target);
            assert_eq!(c.distance, base.distance);
            assert_eq!(c.pitch, base.pitch);
            let eye = c.eye();
            let d = ((eye[0] - 1.0).powi(2) + (eye[1] - 2.0).powi(2)
                + (eye[2] - 3.0).powi(2))
            .sqrt();
            assert!((d - base.distance).abs() < 1e-4);
        }
        assert!(turntable_cameras(&base, 0).is_empty());
    }
}
