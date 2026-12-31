//! Aplikasi GUI Sculpta gaya sendiri yang gampang (Bahasa Indonesia).
//!
//! Layout: toolbar atas, panel kiri (tambah objek + daftar objek),
//! viewport tengah, panel kanan (properti + tombol mode), panel
//! bawah (timeline + konsol perintah + log). Semua aksi memanggil
//! [`GuiState`] yang menerjemahkannya jadi baris DSL inti yang sama
//! dengan CLI — GUI tidak punya jalur rahasia.
//!
//! Viewport: gambar raster CPU dari `sculpta-core` (kamera orbit
//! dari `sculpta-viewport`, klik-pilih ray picking yang sama),
//! ditampilkan sebagai tekstur egui di atas backend wgpu eframe.
//! Gizmo sumbu digambar overlay egui di titik pusat objek terpilih.

use sculpta_core::mesh::Light;
use sculpta_core::render::{render_raster, RenderSettings};
use sculpta_viewport::{mesh_from_scene, pick_pixel, OrbitCamera};

use crate::state::{GuiState, Mode};

/// Warna aksen tunggal tema (oranye hangat, gampang dikenali).
pub const ACCENT: egui::Color32 = egui::Color32::from_rgb(255, 140, 40);

pub struct SculptaApp {
    pub state: GuiState,
    orbit: OrbitCamera,
    tex: Option<egui::TextureHandle>,
    tex_dirty: bool,
    last_time: f64,
    path_script: String,
    path_export: String,
    path_render: String,
}

impl Default for SculptaApp {
    fn default() -> Self {
        Self::new_demo()
    }
}

impl SculptaApp {
    pub fn new_demo() -> Self {
        SculptaApp {
            state: GuiState::new_demo(),
            orbit: OrbitCamera::framing([0.0, 0.0, 1.0], 4.5),
            tex: None,
            tex_dirty: true,
            last_time: 0.0,
            path_script: "proyek.sculpt".into(),
            path_export: "out/model.glb".into(),
            path_render: "out/render-gui.png".into(),
        }
    }

    fn mark_dirty(&mut self) {
        self.tex_dirty = true;
    }

    /// Gambar viewport dari scene terevaluasi di frame kini.
    fn viewport_image(&self, w: usize, h: usize) -> egui::ColorImage {
        let mut scene = self.state.evaluated_scene();
        let eye = self.orbit.eye();
        scene.camera.position = [eye[0] as f64, eye[1] as f64, eye[2] as f64];
        scene.camera.target = [
            self.orbit.target[0] as f64,
            self.orbit.target[1] as f64,
            self.orbit.target[2] as f64,
        ];
        scene.camera.fov_deg = self.orbit.fov_y_deg as f64;
        if scene.lights.is_empty() {
            scene.lights.push(Light::sun([-0.45, 0.35, -1.0]));
        }
        if let Some(sel) = &self.state.selected {
            if let Some(o) = scene.get_mut(sel) {
                o.emission = [0.35, 0.16, 0.03];
            }
        }
        let settings = RenderSettings {
            width: w,
            height: h,
            supersample: 1,
            shadows: true,
            shadow_size: 512,
            ao: false,
            ..Default::default()
        };
        let img = render_raster(&scene, &settings);
        let mut rgba = Vec::with_capacity(w * h * 4);
        for p in &img.pixels {
            for c in p {
                rgba.push((c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8);
            }
            rgba.push(255);
        }
        egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba)
    }

    fn act<T>(&mut self, r: Result<T, String>) {
        match r {
            Ok(_) => self.mark_dirty(),
            Err(e) => {
                self.state.status = e.clone();
                self.state.log.push(format!("gagal: {e}"));
            }
        }
    }

    /// Seluruh UI satu frame. Dipakai jendela eframe dan mode
    /// screenshot headless.
    pub fn ui(&mut self, ctx: &egui::Context) {
        apply_theme(ctx);
        let now = ctx.input(|i| i.time);
        if self.state.playing && self.last_time > 0.0 {
            let (start, end, fps) = self.state.frame_range();
            let mut f = self.state.frame + (now - self.last_time) * fps;
            if f > end {
                f = start + (f - start) % (end - start).max(1.0);
            }
            self.state.set_frame(f);
            self.mark_dirty();
            ctx.request_repaint();
        }
        self.last_time = now;

        self.toolbar(ctx);
        self.left_panel(ctx);
        self.right_panel(ctx);
        self.bottom_panel(ctx);
        self.viewport(ctx);
    }

    fn toolbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.heading("Sculpta");
                ui.separator();
                if ui.button("Baru").on_hover_text("Scene baru: lantai + lampu").clicked() {
                    self.state = GuiState::new_empty();
                    self.mark_dirty();
                }
                ui.label("Berkas:");
                ui.add(egui::TextEdit::singleline(&mut self.path_script).desired_width(150.0));
                if ui.button("Buka").on_hover_text("Buka script .sculpt").clicked() {
                    let p = std::path::PathBuf::from(&self.path_script);
                    let r = self.state.load_file(&p);
                    self.act(r);
                }
                if ui.button("Simpan").on_hover_text("Simpan script .sculpt (semua langkahmu)").clicked() {
                    let p = std::path::PathBuf::from(&self.path_script);
                    let r = self.state.save_file(&p);
                    self.act(r);
                }
                ui.separator();
                if ui.add_enabled(self.state.can_undo(), egui::Button::new("Urung"))
                    .on_hover_text("Batalkan langkah terakhir").clicked() {
                    self.state.undo();
                    self.mark_dirty();
                }
                if ui.add_enabled(self.state.can_redo(), egui::Button::new("Ulangi"))
                    .on_hover_text("Ulangi langkah yang diurungkan").clicked() {
                    self.state.redo();
                    self.mark_dirty();
                }
                ui.separator();
                ui.label("Export:");
                ui.add(egui::TextEdit::singleline(&mut self.path_export).desired_width(130.0));
                if ui.button("Export").on_hover_text("GLB / OBJ / STL / USDA / FBX dari ekstensi").clicked() {
                    let p = std::path::PathBuf::from(&self.path_export);
                    let r = self.state.export_file(&p);
                    self.act(r);
                }
                if ui.button("Render").on_hover_text("Render PNG raster").clicked() {
                    let p = std::path::PathBuf::from(&self.path_render);
                    let r = self.state.render_png(&p, false);
                    self.act(r);
                }
            });
            ui.horizontal(|ui| {
                for mode in Mode::all() {
                    let sel = self.state.mode == mode;
                    if ui.selectable_label(sel, mode.label())
                        .on_hover_text(mode_hint(mode)).clicked() {
                        self.state.mode = mode;
                    }
                }
                ui.separator();
                ui.label(&self.state.status);
            });
        });
    }

    fn left_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("kiri").resizable(true).default_width(215.0).show(ctx, |ui| {
            ui.heading("Tambah Objek");
            let prims: [(&str, &str, &str); 6] = [
                ("box", "Kotak", "Tambah kotak"),
                ("sphere", "Bola", "Tambah bola"),
                ("cylinder", "Silinder", "Tambah silinder"),
                ("cone", "Kerucut", "Tambah kerucut"),
                ("plane", "Bidang", "Tambah bidang datar"),
                ("torus", "Cincin", "Tambah cincin (torus)"),
            ];
            egui::Grid::new("prim").num_columns(2).spacing([6.0, 6.0]).show(ui, |ui| {
                for (i, (kind, label, hint)) in prims.iter().enumerate() {
                    if ui.add_sized([92.0, 36.0], egui::Button::new(*label))
                        .on_hover_text(*hint).clicked() {
                        let r = self.state.add_primitive(kind);
                        self.act(r);
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
            ui.separator();
            ui.heading("Daftar Objek");
            ui.label("Klik nama atau klik objeknya di viewport.");
            let names: Vec<(String, bool)> = self.state.scene().objects.iter()
                .map(|o| (o.name.clone(), o.visible)).collect();
            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                for (name, visible) in names {
                    let sel = self.state.selected.as_deref() == Some(&name);
                    let label = if visible { name.clone() } else { format!("{name} (sembunyi)") };
                    if ui.selectable_label(sel, label).clicked() {
                        self.state.select(Some(name));
                        self.mark_dirty();
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("Gandakan").clicked() {
                    let r = self.state.duplicate_selected();
                    self.act(r);
                }
                if ui.button("Hapus").clicked() {
                    let r = self.state.delete_selected();
                    self.act(r);
                }
                if ui.button("Sembunyi/Tampil").clicked() {
                    let r = self.state.toggle_visible_selected();
                    self.act(r);
                }
            });
            ui.separator();
            ui.heading("Cek Mesh");
            for line in self.state.audit_lines() {
                ui.small(line);
            }
        });
    }

    fn right_panel(&mut self, ctx: &egui::Context) {
        egui::SidePanel::right("kanan").resizable(true).default_width(255.0).show(ctx, |ui| {
            ui.heading("Properti");
            match self.state.selected_object().cloned() {
                None => {
                    ui.label("Belum ada objek terpilih.\nKlik objek di viewport atau daftar kiri.");
                }
                Some(o) => {
                    ui.label(format!("Objek: {}", o.name));
                    let c = o.mesh.centroid();
                    let mut pos = [c[0] as f32, c[1] as f32, c[2] as f32];
                    ui.label("Posisi");
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        for (i, axis) in ["X", "Y", "Z"].iter().enumerate() {
                            ui.label(*axis);
                            if ui.add(egui::DragValue::new(&mut pos[i]).speed(0.05)).changed() {
                                changed = true;
                            }
                        }
                    });
                    if changed {
                        let r = self.state.set_position([pos[0] as f64, pos[1] as f64, pos[2] as f64]);
                        self.act(r);
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Putar 15°").on_hover_text("Putar mengelilingi sumbu Z").clicked() {
                            let r = self.state.rotate_selected([0.0, 0.0, 15.0]);
                            self.act(r);
                        }
                        if ui.button("Besar").clicked() {
                            let r = self.state.scale_selected(1.15);
                            self.act(r);
                        }
                        if ui.button("Kecil").clicked() {
                            let r = self.state.scale_selected(1.0 / 1.15);
                            self.act(r);
                        }
                    });
                    ui.separator();
                    ui.label("Warna & Material");
                    let mut rgb = [o.color[0] as f32, o.color[1] as f32, o.color[2] as f32];
                    if ui.color_edit_button_rgb(&mut rgb).changed() {
                        let r = self.state.set_color([rgb[0] as f64, rgb[1] as f64, rgb[2] as f64]);
                        self.act(r);
                    }
                    let mut rough = o.roughness as f32;
                    let mut metal = o.metallic as f32;
                    let mut mchanged = false;
                    ui.horizontal(|ui| {
                        ui.label("Kasar");
                        if ui.add(egui::Slider::new(&mut rough, 0.0..=1.0)).changed() { mchanged = true; }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Logam");
                        if ui.add(egui::Slider::new(&mut metal, 0.0..=1.0)).changed() { mchanged = true; }
                    });
                    if mchanged {
                        let r = self.state.set_material(rough as f64, metal as f64);
                        self.act(r);
                    }
                    let mut sss = o.sss_strength as f32;
                    ui.horizontal(|ui| {
                        ui.label("SSS");
                        if ui.add(egui::Slider::new(&mut sss, 0.0..=1.0))
                            .on_hover_text("Subsurface scattering: cahaya menembus material (kulit/lilin)")
                            .changed() {
                            let r = self.state.set_sss(sss as f64);
                            self.act(r);
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (label, col, r_, m_) in [
                            ("Emas", [1.0, 0.71, 0.29], 0.18, 1.0),
                            ("Plastik", [0.85, 0.2, 0.18], 0.35, 0.0),
                            ("Matte", [0.55, 0.58, 0.62], 0.9, 0.0),
                            ("Chrome", [0.9, 0.92, 0.95], 0.05, 1.0),
                        ] {
                            if ui.button(label).clicked() {
                                let _ = self.state.set_color(col);
                                let r = self.state.set_material(r_, m_);
                                self.act(r);
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        let mut unlit = o.unlit;
                        if ui.checkbox(&mut unlit, "Unlit")
                            .on_hover_text("Warna rata seperti kartun, tidak terpengaruh lampu")
                            .changed() {
                            let r = self.state.set_unlit(unlit);
                            self.act(r);
                        }
                        let mut bb = o.billboard;
                        if ui.checkbox(&mut bb, "Billboard")
                            .on_hover_text("Selalu menghadap kamera (karakter 2D tidak gepeng)")
                            .changed() {
                            let r = self.state.set_billboard(bb);
                            self.act(r);
                        }
                    });
                    ui.separator();
                    ui.label("Kamera — Blur Kedalaman");
                    let mut aperture =
                        self.state.scene().camera.aperture as f32;
                    ui.horizontal(|ui| {
                        ui.label("Bukaan");
                        if ui.add(egui::Slider::new(
                                &mut aperture, 0.0..=0.4))
                            .on_hover_text("Depth of field: 0 = semua tajam, makin besar latar makin blur")
                            .changed() {
                            let r = self.state
                                .set_aperture(aperture as f64);
                            self.act(r);
                        }
                    });
                }
            }
            ui.separator();
            self.mode_buttons(ui);
        });
    }

    fn mode_buttons(&mut self, ui: &mut egui::Ui) {
        let sel = self.state.selected.clone().unwrap_or_default();
        let has = !sel.is_empty();
        ui.heading(format!("Mode {}", self.state.mode.label()));
        match self.state.mode {
            Mode::Model => {
                ui.label("Ubah bentuk objek terpilih:");
                for (label, line, hint) in [
                    ("Bevel (tumpulkan tepi)", format!("bevel {sel} 0.08 2"), "Tepi tajam jadi melengkung"),
                    ("Extrude (tarik ke atas)", format!("extrude {sel} 0.5"), "Tarik muka atas"),
                    ("Haluskan (subdivision)", format!("subdivision {sel} 1"), "Permukaan lebih halus"),
                    ("Cermin (mirror X)", format!("mirror {sel} x 0"), "Cerminkan di sumbu X"),
                    ("Deret (array x4)", format!("array {sel} 4 1.6 0 0"), "Ulangi berderet"),
                    ("Padatkan (solidify)", format!("solidify {sel} 0.15"), "Beri ketebalan"),
                    ("Sculpt tonjol", format!("sculpt {sel} draw at 0 0 1.5 radius 1 strength 0.3"), "Tonjolkan permukaan"),
                    ("Remesh voxel", format!("remesh {sel} voxel 0.15"), "Bangun ulang permukaan"),
                ] {
                    if ui.add_enabled(has, egui::Button::new(label)).on_hover_text(hint).clicked() {
                        let r = self.state.apply_line(&line);
                        self.act(r);
                    }
                }
            }
            Mode::Material => {
                ui.label("Tekstur & cahaya:");
                for (label, line) in [
                    ("Tekstur kotak-kotak", format!("texture {sel} checker 2 0.15 0.15 0.18")),
                    ("Tekstur noise", format!("texture {sel} noise 3 0.2 0.2 0.25")),
                    ("Bercahaya (emisi)", format!("material {sel} emission 1.2 0.7 0.25")),
                    ("Lampu matahari", "light sun -0.45 0.35 -1 energy 3".to_string()),
                    ("Lampu titik hangat", "light point -4 -3 5 energy 40 color 1 0.9 0.8".to_string()),
                    ("Latar gelap", "background 0.05 0.06 0.1".to_string()),
                    ("Latar terang", "background 0.75 0.8 0.88".to_string()),
                ] {
                    if ui.button(label).clicked() {
                        let r = self.state.apply_line(&line);
                        self.act(r);
                    }
                }
            }
            Mode::Animasi => {
                ui.label("Gerakkan objek & kamera:");
                if ui.add_enabled(has, egui::Button::new("Keyframe di frame ini")).clicked() {
                    let r = self.state.add_keyframe_selected();
                    self.act(r);
                }
                for (label, preset, hint) in [
                    ("Kamera orbit 360°", "orbit", "Kamera mengelilingi scene"),
                    ("Kamera dolly masuk", "dolly", "Kamera mendekat"),
                    ("Kamera geser (pan)", "pan", "Kamera bergeser menyamping"),
                    ("Kamera zoom", "zoom", "Zoom masuk lalu keluar"),
                ] {
                    if ui.button(label).on_hover_text(hint).clicked() {
                        let r = self.state.camera_preset(preset);
                        self.act(r);
                    }
                }
                ui.label("Atur frame di timeline bawah, lalu Putar.");
            }
            Mode::Render => {
                ui.label("Hasil akhir gambar/video:");
                if ui.button("Render PNG (cepat)").clicked() {
                    let p = std::path::PathBuf::from(&self.path_render);
                    let r = self.state.render_png(&p, false);
                    self.act(r);
                }
                if ui.button("Render realistis (path tracer)").clicked() {
                    let p = std::path::PathBuf::from(&self.path_render);
                    let r = self.state.render_png(&p, true);
                    self.act(r);
                }
                if ui.button("Render animasi MP4").clicked() {
                    let (s, e, fps) = self.state.frame_range();
                    let line = format!(
                        "renderanim out/gui-frame {} {} 640 480 aa 2 fps {} mp4 out/gui-animasi.mp4",
                        s as i64, e as i64, fps as i64);
                    let r = self.state.apply_line(&line);
                    self.act(r);
                }
                ui.label(format!("Tujuan: {}", self.path_render));
            }
            Mode::Simulasi => {
                ui.label("Fisika & partikel:");
                for (label, line) in [
                    ("Jatuhkan objek terpilih", format!("rigidbody {sel} frames 1 61 floor 0 bounce 0.55")),
                    ("Kain tertiup angin", "cloth kain 3 2 16 12 at 0 0 3 pin top frames 1 61 wind 1.5 0 0".to_string()),
                    ("Semburan partikel", "particles percik count 300 at 0 0 1 vel 0 0 4 spread 1.2 life 2 size 0.05".to_string()),
                    ("Blok air menyebar", "fluid air count 600 at 0 0 1.2 size 1.6 1.6 1.6 bounds 3 3 floor 0".to_string()),
                ] {
                    if ui.button(label).clicked() {
                        let r = self.state.apply_line(&line);
                        self.act(r);
                    }
                }
            }
        }
    }

    fn bottom_panel(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("bawah").resizable(true).default_height(190.0).show(ctx, |ui| {
            let (start, end, fps) = self.state.frame_range();
            ui.horizontal(|ui| {
                if ui.button(if self.state.playing { "Jeda" } else { "Putar" }).clicked() {
                    self.state.playing = !self.state.playing;
                }
                let mut f = self.state.frame as f32;
                if ui.add(egui::Slider::new(&mut f, start as f32..=end as f32)
                    .text("Frame")).changed() {
                    self.state.set_frame(f as f64);
                    self.mark_dirty();
                }
                ui.label(format!("{:.0} / {:.0}  ({:.0} fps)", self.state.frame, end, fps));
                ui.separator();
                ui.label(format!("{} langkah tercatat", self.state.line_count()));
            });
            ui.horizontal(|ui| {
                ui.label("Perintah:");
                let edit = ui.add(egui::TextEdit::singleline(&mut self.state.console)
                    .desired_width(520.0)
                    .hint_text("ketik perintah, mis. box kotak 2 2 2 lalu Enter"));
                if (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    || ui.button("Jalankan").clicked() {
                    let r = self.state.console_submit();
                    self.act(r);
                }
            });
            egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                let lines: Vec<&String> = self.state.log.iter().rev().take(60).collect();
                for line in lines.iter().rev() {
                    ui.monospace(line.as_str());
                }
            });
        });
    }

    fn viewport(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            let avail = ui.available_size();
            let (rect, resp) = ui.allocate_exact_size(avail, egui::Sense::click_and_drag());
            if resp.dragged_by(egui::PointerButton::Primary) {
                let d = resp.drag_delta();
                if ui.input(|i| i.modifiers.shift) {
                    self.orbit.pan(d.x, d.y);
                } else {
                    self.orbit.orbit(d.x, d.y);
                }
                self.mark_dirty();
            }
            if resp.dragged_by(egui::PointerButton::Secondary) {
                let d = resp.drag_delta();
                self.orbit.pan(d.x, d.y);
                self.mark_dirty();
            }
            if resp.hovered() {
                let scroll = ui.input(|i| i.smooth_scroll_delta.y);
                if scroll != 0.0 {
                    self.orbit.zoom(scroll * 0.01);
                    self.mark_dirty();
                }
            }
            if resp.clicked() {
                if let Some(p) = resp.interact_pointer_pos() {
                    let scene = self.state.evaluated_scene();
                    let mesh = mesh_from_scene(&scene);
                    let hit = pick_pixel(&mesh, &self.orbit,
                        p.x - rect.min.x, p.y - rect.min.y, rect.width(), rect.height());
                    self.state.select(hit.and_then(|h| h.object));
                    self.mark_dirty();
                }
            }
            if self.tex_dirty || self.tex.is_none() {
                let img = self.viewport_image(720, 540);
                match &mut self.tex {
                    Some(t) => t.set(img, egui::TextureOptions::LINEAR),
                    None => {
                        self.tex = Some(ctx.load_texture("viewport", img, egui::TextureOptions::LINEAR));
                    }
                }
                self.tex_dirty = false;
            }
            if let Some(tex) = &self.tex {
                ui.painter().image(tex.id(), rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::WHITE);
            }
            self.draw_gizmo(ui, rect);
            ui.painter().text(rect.min + egui::vec2(10.0, 8.0), egui::Align2::LEFT_TOP,
                "Seret: putar kamera · Shift+seret: geser · Roda: zoom · Klik: pilih objek",
                egui::FontId::proportional(14.0), egui::Color32::from_rgb(220, 225, 235));
        });
    }

    /// Gizmo sumbu XYZ overlay di pusat objek terpilih.
    fn draw_gizmo(&self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(o) = self.state.selected_object() else { return };
        let scene = self.state.evaluated_scene();
        let Some(eo) = scene.get(&o.name) else { return };
        let c = eo.mesh.centroid();
        let project = |p: [f64; 3]| -> Option<egui::Pos2> {
            let eye = self.orbit.eye();
            let fwd = norm3f(sub3f(self.orbit.target, eye));
            let right = norm3f(cross3f(fwd, [0.0, 0.0, 1.0]));
            let up = cross3f(right, fwd);
            let d = [p[0] as f32 - eye[0], p[1] as f32 - eye[1], p[2] as f32 - eye[2]];
            let z = dot3f(d, fwd);
            if z <= 0.01 { return None; }
            let tan = (self.orbit.fov_y_deg.to_radians() * 0.5).tan();
            let aspect = rect.width() / rect.height().max(1.0);
            let nx = dot3f(d, right) / (z * tan * aspect);
            let ny = dot3f(d, up) / (z * tan);
            Some(egui::pos2(
                rect.center().x + nx * rect.width() * 0.5,
                rect.center().y - ny * rect.height() * 0.5,
            ))
        };
        let Some(origin) = project(c) else { return };
        let painter = ui.painter();
        for (axis, color, label) in [
            ([0.9, 0.0, 0.0], egui::Color32::from_rgb(255, 80, 80), "X"),
            ([0.0, 0.9, 0.0], egui::Color32::from_rgb(90, 230, 110), "Y"),
            ([0.0, 0.0, 0.9], egui::Color32::from_rgb(90, 150, 255), "Z"),
        ] {
            let end = [c[0] + axis[0], c[1] + axis[1], c[2] + axis[2]];
            if let Some(ep) = project(end) {
                painter.line_segment([origin, ep], egui::Stroke::new(2.5_f32, color));
                painter.circle_filled(ep, 4.0, color);
                painter.text(ep + egui::vec2(6.0, -6.0), egui::Align2::LEFT_CENTER,
                    label, egui::FontId::proportional(15.0), color);
            }
        }
        painter.circle_filled(origin, 4.0, ACCENT);
    }
}

impl eframe::App for SculptaApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui(ctx);
    }
}

fn mode_hint(mode: Mode) -> &'static str {
    match mode {
        Mode::Model => "Bentuk & ubah objek",
        Mode::Material => "Warna, tekstur, cahaya",
        Mode::Animasi => "Keyframe & kamera bergerak",
        Mode::Render => "Gambar & video hasil akhir",
        Mode::Simulasi => "Fisika, kain, partikel, air",
    }
}

/// Tema gelap modern, aksen oranye, font besar terbaca.
pub fn apply_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.text_styles = [
        (egui::TextStyle::Heading, egui::FontId::proportional(21.0)),
        (egui::TextStyle::Body, egui::FontId::proportional(16.0)),
        (egui::TextStyle::Button, egui::FontId::proportional(16.0)),
        (egui::TextStyle::Small, egui::FontId::proportional(13.0)),
        (egui::TextStyle::Monospace, egui::FontId::monospace(13.5)),
    ].into();
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    let mut v = egui::Visuals::dark();
    v.panel_fill = egui::Color32::from_rgb(26, 28, 34);
    v.window_fill = egui::Color32::from_rgb(30, 32, 40);
    v.extreme_bg_color = egui::Color32::from_rgb(18, 19, 24);
    v.selection.bg_fill = ACCENT;
    v.selection.stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
    v.hyperlink_color = ACCENT;
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.bg_fill = ACCENT;
    style.visuals = v;
    ctx.set_style(style);
}

fn sub3f(a: [f32; 3], b: [f32; 3]) -> [f32; 3] { [a[0]-b[0], a[1]-b[1], a[2]-b[2]] }
fn cross3f(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]
}
fn dot3f(a: [f32; 3], b: [f32; 3]) -> f32 { a[0]*b[0]+a[1]*b[1]+a[2]*b[2] }
fn norm3f(a: [f32; 3]) -> [f32; 3] {
    let l = dot3f(a, a).sqrt().max(1e-9);
    [a[0]/l, a[1]/l, a[2]/l]
}
