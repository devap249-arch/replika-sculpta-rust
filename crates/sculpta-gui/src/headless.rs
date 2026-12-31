//! Screenshot GUI tanpa display: egui dijalankan headless
//! (Context + RawInput), hasilnya ditessellasi lalu dirender
//! egui-wgpu ke tekstur wgpu (SwiftShader CPU di VM), dibaca
//! balik, dan ditulis PNG. Ini bukti layout sungguhan dari kode
//! UI yang sama dengan jendela — bukan mock gambar.

use std::path::Path;

use eframe::egui_wgpu::{Renderer, ScreenDescriptor};
use eframe::wgpu;

use crate::app::SculptaApp;

/// Render UI demo ke PNG `width`x`height`. Mengembalikan nama
/// adapter wgpu yang dipakai.
pub fn screenshot(path: &Path, width: u32, height: u32) -> Result<String, String> {
    pollster::block_on(screenshot_async(path, width, height))
}

async fn screenshot_async(path: &Path, width: u32, height: u32) -> Result<String, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::all(),
        ..Default::default()
    });
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: true,
        })
        .await
        .ok_or("tidak ada adapter wgpu (GPU/SwiftShader) untuk screenshot")?;
    let adapter_name = adapter.get_info().name;
    let (device, queue) = adapter
        .request_device(
            &wgpu::DeviceDescriptor {
                label: Some("sculpta-gui-headless"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::downlevel_defaults(),
                memory_hints: Default::default(),
            },
            None,
        )
        .await
        .map_err(|e| format!("request_device gagal: {e}"))?;

    // Jalankan UI beberapa frame supaya layout + tekstur viewport
    // stabil sebelum ditangkap.
    let ctx = egui::Context::default();
    let mut app = SculptaApp::new_demo();
    let mut output = None;
    let mut tex_deltas: Vec<(egui::TextureId, egui::epaint::ImageDelta)> = Vec::new();
    for i in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(width as f32, height as f32),
            )),
            time: Some(i as f64 * 0.016),
            ..Default::default()
        };
        let out = ctx.run(input, |c| app.ui(c));
        tex_deltas.extend(out.textures_delta.set.iter().map(|(id, d)| (*id, d.clone())));
        output = Some(out);
    }
    let output = output.unwrap();
    let paint_jobs = ctx.tessellate(output.shapes, output.pixels_per_point);

    let format = wgpu::TextureFormat::Rgba8Unorm;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("gui-screenshot"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());

    let mut renderer = Renderer::new(&device, format, None, 1, false);
    for (id, delta) in &tex_deltas {
        renderer.update_texture(&device, &queue, *id, delta);
    }
    let screen = ScreenDescriptor {
        size_in_pixels: [width, height],
        pixels_per_point: output.pixels_per_point,
    };
    let mut encoder = device.create_command_encoder(&Default::default());
    let user_cmds = renderer.update_buffers(&device, &queue, &mut encoder, &paint_jobs, &screen);
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("gui"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.08, g: 0.09, b: 0.11, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        }).forget_lifetime();
        renderer.render(&mut pass, &paint_jobs, &screen);
    }
    // Baca balik: baris di-padding ke kelipatan 256 byte.
    let padded_row = (width * 4).div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (padded_row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::ImageCopyTexture {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::ImageCopyBuffer {
            buffer: &buffer,
            layout: wgpu::ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
    );
    queue.submit(user_cmds.into_iter().chain([encoder.finish()]));

    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device.poll(wgpu::Maintain::Wait);
    rx.recv()
        .map_err(|_| "map_async terputus".to_string())?
        .map_err(|e| format!("map_async gagal: {e}"))?;
    let data = slice.get_mapped_range();
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for row in 0..height {
        let start = (row * padded_row) as usize;
        rgba.extend_from_slice(&data[start..start + (width * 4) as usize]);
    }
    drop(data);
    buffer.unmap();

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let png = sculpta_core::render::encode_png_rgba(width as usize, height as usize, &rgba);
    std::fs::write(path, png).map_err(|e| e.to_string())?;
    Ok(adapter_name)
}
