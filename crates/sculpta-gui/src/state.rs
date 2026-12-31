//! State GUI Sculpta: daftar baris DSL sebagai sumber kebenaran.
//!
//! Setiap aksi GUI menambah/mengganti baris DSL lalu me-replay seluruh
//! script lewat [`sculpta_core::run_script`]. Bila replay gagal, baris
//! di-rollback (state tidak berubah) dan error masuk ke log/status.
//! Ini ciri Sculpta: langkah teks yang bisa disimpan, di-undo, dan
//! diedit manual lewat konsol.
//!
//! Modul ini sengaja tidak bergantung pada egui — hanya `sculpta-core`
//! dan `std` — supaya bisa diuji tanpa jendela.

use std::path::Path;

pub use sculpta_core::{Object, Scene};

/// Mode kerja GUI (tab utama).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Model,
    Material,
    Animasi,
    Render,
    Simulasi,
}

impl Mode {
    pub fn label(&self) -> &'static str {
        match self {
            Mode::Model => "Model",
            Mode::Material => "Material",
            Mode::Animasi => "Animasi",
            Mode::Render => "Render",
            Mode::Simulasi => "Simulasi",
        }
    }

    pub fn all() -> [Mode; 5] {
        [
            Mode::Model,
            Mode::Material,
            Mode::Animasi,
            Mode::Render,
            Mode::Simulasi,
        ]
    }
}

/// Script scene contoh: lantai checker, bola emas, kotak merah bevel,
/// cincin biru berdiri, lampu matahari, kamera orbit + keyframe bola
/// memantul dan kotak berputar.
const DEMO_SCRIPT: &str = "\
# Scene contoh Sculpta — edit bebas lewat konsol
background 0.05 0.07 0.11
anim range 1 61 fps 24 loop
plane lantai 16 16
color lantai 0.85 0.85 0.88
texture lantai checker 2 0.12 0.13 0.18
sphere bola_emas 1.1 40 24 at -2.2 0 1.1
color bola_emas 1 0.71 0.29
material bola_emas roughness 0.25 metallic 1
box kotak_merah 1.8 1.8 1.8 at 0.4 0.6 0.9
bevel kotak_merah 0.18 3
color kotak_merah 0.85 0.15 0.12
material kotak_merah roughness 0.45 metallic 0
torus cincin_biru 1.15 0.38 48 24
rotate cincin_biru 70 0 0
move cincin_biru 2.6 -0.4 1.55
color cincin_biru 0.15 0.35 0.9
material cincin_biru roughness 0.3 metallic 0.1
light sun -0.45 0.35 -1 energy 3
keyframe bola_emas 1 loc 0 0 0
keyframe bola_emas 31 loc 0 0 1.6
keyframe bola_emas 61 loc 0 0 0
keyframe kotak_merah 1 rot 0 0 0
keyframe kotak_merah 61 rot 0 0 360
cameraorbit 1 61 center 0 0 0.8 radius 9 height 3.4 from -50 to 310 look 0 0 0.8";

/// Script awal kosong: lantai + lampu saja.
const EMPTY_SCRIPT: &str = "\
background 0.05 0.07 0.11
anim range 1 61 fps 24 loop
plane lantai 16 16
color lantai 0.8 0.8 0.83
texture lantai checker 2 0.15 0.16 0.2
light sun -0.45 0.35 -1 energy 3";

/// Format angka untuk baris DSL: 6 desimal, nol ekor dibuang,
/// `-0` dinormalkan jadi `0`.
fn fmt(v: f64) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".to_string()
    } else {
        s.to_string()
    }
}

fn fmt3(v: [f64; 3]) -> String {
    format!("{} {} {}", fmt(v[0]), fmt(v[1]), fmt(v[2]))
}

/// State lengkap GUI. Field publik adalah yang dibaca/ditulis app.rs;
/// daftar baris DSL dan tumpukan undo/redo privat.
pub struct GuiState {
    pub mode: Mode,
    /// Frame animasi kini (di-clamp ke range anim).
    pub frame: f64,
    pub playing: bool,
    /// Isi kotak input konsol DSL.
    pub console: String,
    /// Gabungan log `run_script` terakhir + pesan GUI (Bahasa Indonesia).
    pub log: Vec<String>,
    /// Pesan terakhir untuk status bar.
    pub status: String,
    /// Nama objek terpilih, bila ada.
    pub selected: Option<String>,

    /// Baris-baris DSL — sumber kebenaran scene.
    lines: Vec<String>,
    /// Hasil replay terakhir dari `lines`.
    scene: Scene,
    /// Log mentah dari replay terakhir (bagian pertama `log`).
    run_log: Vec<String>,
    /// Pesan-pesan GUI terakumulasi (bagian kedua `log`).
    gui_notes: Vec<String>,
    undo_stack: Vec<Vec<String>>,
    redo_stack: Vec<Vec<String>>,
    /// Tag aksi coalesced terakhir (untuk slider), bila ada.
    last_tag: Option<String>,
    /// Penghitung posisi spawn primitif baru supaya tidak bertumpuk.
    spawn_count: usize,
}

impl GuiState {
    /// Scene contoh menarik, frame = 1, bola emas terpilih.
    pub fn new_demo() -> Self {
        let mut st = Self::from_script(DEMO_SCRIPT, "Scene contoh dimuat");
        st.selected = Some("bola_emas".to_string());
        st
    }

    /// Lantai + lampu saja, frame = 1.
    pub fn new_empty() -> Self {
        Self::from_script(EMPTY_SCRIPT, "Scene kosong baru")
    }

    fn from_script(script: &str, status: &str) -> Self {
        let lines: Vec<String> = script.lines().map(|l| l.to_string()).collect();
        let mut st = GuiState {
            mode: Mode::Model,
            frame: 1.0,
            playing: false,
            console: String::new(),
            log: Vec::new(),
            status: status.to_string(),
            selected: None,
            lines,
            scene: Scene::default(),
            run_log: Vec::new(),
            gui_notes: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            last_tag: None,
            spawn_count: 0,
        };
        // Script bawaan seharusnya selalu valid; bila tidak, jangan
        // panik — tampilkan errornya di log/status.
        match sculpta_core::run_script(&st.script_text()) {
            Ok(r) => {
                st.scene = r.scene;
                st.run_log = r.log;
            }
            Err(e) => {
                st.status = format!("Gagal memuat scene awal: {e}");
                st.gui_notes.push(st.status.clone());
            }
        }
        st.rebuild_log();
        st.clamp_frame();
        st
    }

    // ---------- akses dasar ----------

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    pub fn script_text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn select(&mut self, name: Option<String>) {
        match name {
            Some(n) if self.scene.get(&n).is_some() => {
                self.status = format!("Terpilih: {n}");
                self.selected = Some(n);
            }
            Some(n) => {
                self.selected = None;
                self.status = format!("Objek '{n}' tidak ada");
            }
            None => {
                self.selected = None;
                self.status = "Tidak ada objek terpilih".to_string();
            }
        }
    }

    pub fn selected_object(&self) -> Option<&Object> {
        self.selected
            .as_deref()
            .and_then(|n| self.scene.get(n))
    }

    // ---------- mesin replay ----------

    fn rebuild_log(&mut self) {
        self.log = self
            .run_log
            .iter()
            .cloned()
            .chain(self.gui_notes.iter().cloned())
            .collect();
    }

    fn note(&mut self, msg: String) {
        self.status = msg.clone();
        self.gui_notes.push(msg);
        if self.gui_notes.len() > 200 {
            let excess = self.gui_notes.len() - 200;
            self.gui_notes.drain(..excess);
        }
        self.rebuild_log();
    }

    fn fail(&mut self, msg: String) -> String {
        self.note(format!("Gagal: {msg}"));
        msg
    }

    fn clamp_frame(&mut self) {
        let (start, end, _) = self.frame_range();
        let (lo, hi) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        self.frame = self.frame.clamp(lo, hi);
    }

    /// Perbaiki seleksi & frame setelah scene berganti.
    fn after_scene_change(&mut self) {
        if let Some(n) = &self.selected {
            if self.scene.get(n).is_none() {
                self.selected = None;
            }
        }
        self.clamp_frame();
    }

    /// Coba commit daftar baris kandidat: replay dulu, hanya bila
    /// sukses state benar-benar berubah. `push_undo` false dipakai
    /// untuk penggantian baris coalesced (satu undo untuk satu drag
    /// slider utuh).
    fn try_commit(
        &mut self,
        candidate: Vec<String>,
        push_undo: bool,
        ok_msg: String,
    ) -> Result<(), String> {
        let text = candidate.join("\n");
        match sculpta_core::run_script(&text) {
            Ok(r) => {
                if push_undo {
                    self.undo_stack.push(std::mem::replace(
                        &mut self.lines,
                        candidate,
                    ));
                    self.redo_stack.clear();
                } else {
                    self.lines = candidate;
                }
                self.scene = r.scene;
                self.run_log = r.log;
                self.after_scene_change();
                self.note(ok_msg);
                Ok(())
            }
            Err(e) => Err(self.fail(e)),
        }
    }

    /// Tambah satu baris DSL (boleh multi-baris: semua baris non-kosong
    /// ditambahkan atomik). Gagal → rollback, state utuh.
    pub fn apply_line(&mut self, line: &str) -> Result<(), String> {
        let new_lines: Vec<String> = line
            .lines()
            .map(|l| l.trim_end().to_string())
            .filter(|l| !l.trim().is_empty())
            .collect();
        if new_lines.is_empty() {
            self.status = "Baris kosong diabaikan".to_string();
            return Ok(());
        }
        let mut candidate = self.lines.clone();
        candidate.extend(new_lines.iter().cloned());
        let msg = format!("Baris ditambah: {}", new_lines.join(" ; "));
        self.try_commit(candidate, true, msg)?;
        self.last_tag = None;
        Ok(())
    }

    /// Seperti `apply_line`, tapi bila aksi terakhir memakai `tag`
    /// yang sama, baris terakhir diganti alih-alih menambah baris
    /// baru. Untuk slider: drag panjang = satu baris, satu undo.
    pub fn apply_coalesced(
        &mut self,
        tag: &str,
        line: &str,
    ) -> Result<(), String> {
        let line = line.trim();
        if line.is_empty() {
            self.status = "Baris kosong diabaikan".to_string();
            return Ok(());
        }
        let replace = self.last_tag.as_deref() == Some(tag)
            && !self.lines.is_empty();
        let mut candidate = self.lines.clone();
        if replace {
            let last = candidate.len() - 1;
            candidate[last] = line.to_string();
        } else {
            candidate.push(line.to_string());
        }
        let msg = format!("Diperbarui: {line}");
        self.try_commit(candidate, !replace, msg)?;
        self.last_tag = Some(tag.to_string());
        Ok(())
    }

    // ---------- primitif & edit objek terpilih ----------

    /// Tambah primitif baru dengan nama unik Bahasa Indonesia
    /// (kotak1, bola1, silinder1, kerucut1, bidang1, cincin1),
    /// sedikit di atas lantai, langsung terpilih.
    pub fn add_primitive(&mut self, kind: &str) -> Result<String, String> {
        let base = match kind {
            "box" => "kotak",
            "sphere" => "bola",
            "cylinder" => "silinder",
            "cone" => "kerucut",
            "plane" => "bidang",
            "torus" => "cincin",
            other => {
                return Err(self.fail(format!(
                    "jenis primitif '{other}' tidak dikenal \
                     (box|sphere|cylinder|cone|plane|torus)"
                )))
            }
        };
        let mut n = 1usize;
        let name = loop {
            let candidate = format!("{base}{n}");
            if self.scene.get(&candidate).is_none() {
                break candidate;
            }
            n += 1;
        };
        // Sebar posisi spawn di grid kecil supaya tidak bertumpuk.
        let gx = (self.spawn_count % 4) as f64 * 2.2 - 3.3;
        let gy = ((self.spawn_count / 4) % 3) as f64 * 2.2 - 2.2;
        let line = match kind {
            "box" => format!(
                "box {name} 1.6 1.6 1.6 at {} {} 0.8",
                fmt(gx),
                fmt(gy)
            ),
            "sphere" => format!(
                "sphere {name} 0.9 32 20 at {} {} 0.9",
                fmt(gx),
                fmt(gy)
            ),
            "cylinder" => format!(
                "cylinder {name} 0.8 1.8 32 at {} {} 0.9",
                fmt(gx),
                fmt(gy)
            ),
            "cone" => format!(
                "cone {name} 0.9 1.8 32 at {} {} 0.9",
                fmt(gx),
                fmt(gy)
            ),
            "plane" => format!(
                "plane {name} 3 3 at {} {} 0.01",
                fmt(gx),
                fmt(gy)
            ),
            // torus berbaring rata (sumbu Z): pusat setinggi jari-jari minor.
            _ => format!(
                "torus {name} 1.1 0.35 48 24 at {} {} 0.35",
                fmt(gx),
                fmt(gy)
            ),
        };
        self.apply_line(&line)?;
        self.spawn_count += 1;
        self.selected = Some(name.clone());
        self.note(format!("Primitif ditambah: {name}"));
        Ok(name)
    }

    fn selected_name(&mut self) -> Result<String, String> {
        match &self.selected {
            Some(n) if self.scene.get(n).is_some() => Ok(n.clone()),
            _ => Err(self.fail("tidak ada objek terpilih".to_string())),
        }
    }

    /// Pindahkan objek terpilih sehingga centroid-nya di `pos`
    /// (diterjemahkan jadi baris `move` delta; coalesced untuk slider).
    pub fn set_position(&mut self, pos: [f64; 3]) -> Result<(), String> {
        let name = self.selected_name()?;
        let tag = format!("pos:{name}");
        // Bila baris terakhir adalah move coalesced kita, centroid
        // acuan adalah centroid TANPA baris itu — kalau tidak, delta
        // baru akan dihitung dari posisi yang sudah bergeser lalu
        // barisnya diganti, dan hasil akhir meleset.
        let base_centroid = if self.last_tag.as_deref() == Some(tag.as_str())
            && !self.lines.is_empty()
        {
            let without_last = self.lines[..self.lines.len() - 1].join("\n");
            sculpta_core::run_script(&without_last)
                .ok()
                .and_then(|r| {
                    r.scene.get(&name).map(|o| o.mesh.centroid())
                })
        } else {
            None
        };
        let centroid = base_centroid.unwrap_or_else(|| {
            self.scene
                .get(&name)
                .map(|o| o.mesh.centroid())
                .unwrap_or([0.0; 3])
        });
        let delta = [
            pos[0] - centroid[0],
            pos[1] - centroid[1],
            pos[2] - centroid[2],
        ];
        self.apply_coalesced(&tag, &format!("move {name} {}", fmt3(delta)))
    }

    pub fn set_color(&mut self, rgb: [f64; 3]) -> Result<(), String> {
        let name = self.selected_name()?;
        let c = [
            rgb[0].clamp(0.0, 1.0),
            rgb[1].clamp(0.0, 1.0),
            rgb[2].clamp(0.0, 1.0),
        ];
        let tag = format!("warna:{name}");
        self.apply_coalesced(&tag, &format!("color {name} {}", fmt3(c)))
    }

    pub fn set_material(
        &mut self,
        roughness: f64,
        metallic: f64,
    ) -> Result<(), String> {
        let name = self.selected_name()?;
        let tag = format!("material:{name}");
        self.apply_coalesced(
            &tag,
            &format!(
                "material {name} roughness {} metallic {}",
                fmt(roughness.clamp(0.0, 1.0)),
                fmt(metallic.clamp(0.0, 1.0))
            ),
        )
    }

    /// Kekuatan subsurface scattering objek terpilih (0..1).
    pub fn set_sss(&mut self, strength: f64) -> Result<(), String> {
        let name = self.selected_name()?;
        let tag = format!("sss:{name}");
        self.apply_coalesced(
            &tag,
            &format!("material {name} sss {}",
                     fmt(strength.clamp(0.0, 1.0))),
        )
    }

    /// Material unlit (warna rata kartun) objek terpilih.
    pub fn set_unlit(&mut self, on: bool) -> Result<(), String> {
        let name = self.selected_name()?;
        self.apply_line(&format!("unlit {name} {}",
                                 if on { "on" } else { "off" }))
    }

    /// Billboard (selalu menghadap kamera) objek terpilih.
    pub fn set_billboard(&mut self, on: bool)
        -> Result<(), String> {
        let name = self.selected_name()?;
        self.apply_line(&format!("billboard {name} {}",
                                 if on { "on" } else { "off" }))
    }

    /// Bukaan lensa depth of field kamera (radius, 0 = pinhole).
    /// Posisi/look/fov kamera scene dipertahankan; fokus otomatis
    /// ke target (viewport orbit menimpa posisi saat menggambar,
    /// aperture/fokus dari scene tetap dipakai raster DOF).
    pub fn set_aperture(&mut self, aperture: f64) -> Result<(), String> {
        let cam = self.scene.camera.clone();
        self.apply_coalesced(
            "aperture",
            &format!(
                "camera {} look {} fov {} focus {} aperture {}",
                fmt3(cam.position), fmt3(cam.target),
                fmt(cam.fov_deg), fmt(cam.focus_distance),
                fmt(aperture.clamp(0.0, 1.0))),
        )
    }

    /// Putar objek terpilih sebesar `deg` derajat (delta, per sumbu).
    pub fn rotate_selected(&mut self, deg: [f64; 3]) -> Result<(), String> {
        let name = self.selected_name()?;
        self.apply_line(&format!("rotate {name} {}", fmt3(deg)))
    }

    /// Skala seragam objek terpilih dengan faktor `f` (> 0).
    pub fn scale_selected(&mut self, f: f64) -> Result<(), String> {
        let name = self.selected_name()?;
        if !f.is_finite() || f <= 0.0 {
            return Err(self.fail(format!(
                "faktor skala harus positif, dapat {f}"
            )));
        }
        self.apply_line(&format!(
            "scale {name} {} {} {}",
            fmt(f),
            fmt(f),
            fmt(f)
        ))
    }

    /// Gandakan objek terpilih (nama `{nama}_salinan`, digeser sedikit
    /// supaya terlihat), salinan langsung terpilih.
    pub fn duplicate_selected(&mut self) -> Result<String, String> {
        let name = self.selected_name()?;
        let mut new_name = format!("{name}_salinan");
        let mut n = 2usize;
        while self.scene.get(&new_name).is_some() {
            new_name = format!("{name}_salinan{n}");
            n += 1;
        }
        self.apply_line(&format!(
            "duplicate {name} {new_name}\nmove {new_name} 0.6 0.6 0"
        ))?;
        self.selected = Some(new_name.clone());
        self.note(format!("Digandakan: {name} -> {new_name}"));
        Ok(new_name)
    }

    pub fn delete_selected(&mut self) -> Result<(), String> {
        let name = self.selected_name()?;
        self.apply_line(&format!("delete {name}"))?;
        self.selected = None;
        self.note(format!("Dihapus: {name}"));
        Ok(())
    }

    pub fn toggle_visible_selected(&mut self) -> Result<(), String> {
        let name = self.selected_name()?;
        let visible = self
            .scene
            .get(&name)
            .map(|o| o.visible)
            .unwrap_or(true);
        let cmd = if visible { "hide" } else { "show" };
        self.apply_line(&format!("{cmd} {name}"))?;
        self.note(format!(
            "{}: {name}",
            if visible { "Disembunyikan" } else { "Ditampilkan" }
        ));
        Ok(())
    }

    // ---------- undo / redo ----------

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = "Tidak ada yang bisa di-undo".to_string();
            return false;
        };
        // Snapshot berasal dari state yang pernah valid, replay
        // seharusnya selalu sukses; bila tidak, kembalikan snapshot.
        match sculpta_core::run_script(&prev.join("\n")) {
            Ok(r) => {
                self.redo_stack
                    .push(std::mem::replace(&mut self.lines, prev));
                self.scene = r.scene;
                self.run_log = r.log;
                self.last_tag = None;
                self.after_scene_change();
                self.note("Undo".to_string());
                true
            }
            Err(e) => {
                self.undo_stack.push(prev);
                self.fail(e);
                false
            }
        }
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = "Tidak ada yang bisa di-redo".to_string();
            return false;
        };
        match sculpta_core::run_script(&next.join("\n")) {
            Ok(r) => {
                self.undo_stack
                    .push(std::mem::replace(&mut self.lines, next));
                self.scene = r.scene;
                self.run_log = r.log;
                self.last_tag = None;
                self.after_scene_change();
                self.note("Redo".to_string());
                true
            }
            Err(e) => {
                self.redo_stack.push(next);
                self.fail(e);
                false
            }
        }
    }

    // ---------- muat / simpan / ekspor / render ----------

    /// Ganti seluruh script. Gagal → state lama utuh. Sukses bisa
    /// di-undo kembali ke script sebelumnya.
    pub fn load_script(&mut self, text: &str) -> Result<(), String> {
        let candidate: Vec<String> = text
            .lines()
            .map(|l| l.trim_end().to_string())
            .filter(|l| !l.trim().is_empty())
            .collect();
        let n = candidate.len();
        self.try_commit(
            candidate,
            true,
            format!("Script dimuat ({n} baris)"),
        )?;
        self.last_tag = None;
        self.playing = false;
        self.frame = self.frame_range().0;
        self.clamp_frame();
        Ok(())
    }

    pub fn load_file(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| {
            self.fail(format!("gagal membaca {}: {e}", path.display()))
        })?;
        self.load_script(&text)?;
        self.note(format!("Dimuat dari {}", path.display()));
        Ok(())
    }

    pub fn save_file(&self, path: &Path) -> Result<(), String> {
        let mut text = self.script_text();
        text.push('\n');
        std::fs::write(path, text).map_err(|e| {
            format!("gagal menyimpan {}: {e}", path.display())
        })
    }

    /// Ekspor scene kini (pose istirahat) menurut ekstensi file:
    /// `.obj` (+ `.mtl` pendamping), `.stl`, `.glb`, `.usda`, `.fbx`.
    pub fn export_file(&self, path: &Path) -> Result<(), String> {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let write = |p: &Path, bytes: &[u8]| -> Result<(), String> {
            std::fs::write(p, bytes).map_err(|e| {
                format!("gagal menulis {}: {e}", p.display())
            })
        };
        match ext.as_str() {
            "obj" => {
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "scene".to_string());
                let mtl_name = format!("{stem}.mtl");
                write(
                    path,
                    sculpta_core::export::to_obj(&self.scene, &mtl_name)
                        .as_bytes(),
                )?;
                write(
                    &path.with_extension("mtl"),
                    sculpta_core::export::to_mtl(&self.scene).as_bytes(),
                )
            }
            "stl" => write(
                path,
                &sculpta_core::export::to_stl_binary(&self.scene),
            ),
            "glb" => write(path, &sculpta_core::export::to_glb(&self.scene)),
            "usda" => write(
                path,
                sculpta_core::stage6::to_usda(&self.scene).as_bytes(),
            ),
            "fbx" => write(
                path,
                sculpta_core::stage6::to_fbx_ascii(&self.scene).as_bytes(),
            ),
            _ => Err(format!(
                "ekstensi '.{ext}' tidak didukung untuk ekspor \
                 (pakai .obj, .stl, .glb, .usda, atau .fbx)"
            )),
        }
    }

    /// Render PNG dengan menjalankan script + satu baris `render`
    /// tambahan (baris itu TIDAK disimpan ke daftar baris).
    pub fn render_png(
        &mut self,
        path: &Path,
        pathtrace: bool,
    ) -> Result<(), String> {
        let path_str = path.to_string_lossy();
        if path_str.chars().any(|c| c.is_whitespace()) {
            return Err(self.fail(format!(
                "path render tidak boleh mengandung spasi: {path_str}"
            )));
        }
        let render_line = if pathtrace {
            format!("render {path_str} pathtrace 640 480 samples 32 denoise 1.0")
        } else {
            format!("render {path_str} raster 960 720 aa 2")
        };
        let script = format!("{}\n{render_line}", self.script_text());
        match sculpta_core::run_script(&script) {
            Ok(r) => {
                let kind = if pathtrace { "pathtrace" } else { "raster" };
                self.note(format!(
                    "Render {kind} selesai: {}",
                    r.renders
                        .first()
                        .cloned()
                        .unwrap_or_else(|| path_str.into_owned())
                ));
                Ok(())
            }
            Err(e) => Err(self.fail(e)),
        }
    }

    // ---------- animasi ----------

    /// (frame awal, frame akhir, fps) dari animasi scene.
    pub fn frame_range(&self) -> (f64, f64, f64) {
        let a = &self.scene.anim;
        (a.frame_start, a.frame_end, a.fps)
    }

    pub fn set_frame(&mut self, frame: f64) {
        self.frame = frame;
        self.clamp_frame();
    }

    /// Scene hasil evaluasi animasi pada frame kini.
    pub fn evaluated_scene(&self) -> Scene {
        sculpta_core::anim::evaluate(&self.scene, self.frame)
    }

    /// Keyframe lokasi nol (delta pose istirahat) untuk objek
    /// terpilih pada frame kini.
    pub fn add_keyframe_selected(&mut self) -> Result<(), String> {
        let name = self.selected_name()?;
        let frame = self.frame;
        self.apply_line(&format!(
            "keyframe {name} {} loc 0 0 0",
            fmt(frame)
        ))?;
        self.note(format!(
            "Keyframe {name} di frame {}",
            fmt(frame)
        ));
        Ok(())
    }

    /// Preset gerakan kamera atas seluruh range animasi:
    /// `"orbit" | "dolly" | "pan" | "zoom"`.
    pub fn camera_preset(&mut self, preset: &str) -> Result<(), String> {
        let (f0, f1, _) = self.frame_range();
        let (f0, f1) = (fmt(f0), fmt(f1));
        let line = match preset {
            "orbit" => format!(
                "cameraorbit {f0} {f1} center 0 0 0.8 radius 9 \
                 height 3.4 from -50 to 310 look 0 0 0.8"
            ),
            "dolly" => format!("cameradolly {f0} {f1} 3"),
            "pan" => format!("camerapan {f0} {f1} 2.5 0 0"),
            "zoom" => format!("camerazoom {f0} {f1} 55 32"),
            other => {
                return Err(self.fail(format!(
                    "preset kamera '{other}' tidak dikenal \
                     (orbit|dolly|pan|zoom)"
                )))
            }
        };
        self.apply_line(&line)?;
        self.note(format!("Preset kamera: {preset}"));
        Ok(())
    }

    // ---------- audit & konsol ----------

    /// Satu baris audit per objek: `"nama: summary"`.
    pub fn audit_lines(&self) -> Vec<String> {
        self.scene
            .objects
            .iter()
            .map(|o| {
                format!(
                    "{}: {}",
                    o.name,
                    sculpta_core::audit(&o.mesh).summary()
                )
            })
            .collect()
    }

    /// Ambil isi `console`, kosongkan, lalu jalankan sebagai baris DSL.
    pub fn console_submit(&mut self) -> Result<(), String> {
        let line = std::mem::take(&mut self.console);
        if line.trim().is_empty() {
            self.status = "Konsol kosong".to_string();
            return Ok(());
        }
        self.apply_line(&line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "sculpta-gui-state-test-{}-{name}",
            std::process::id()
        ))
    }

    fn centroid_of(st: &GuiState, name: &str) -> [f64; 3] {
        st.scene()
            .get(name)
            .unwrap_or_else(|| panic!("objek {name} tidak ada"))
            .mesh
            .centroid()
    }

    #[test]
    fn mode_label_dan_all() {
        assert_eq!(Mode::all().len(), 5);
        assert_eq!(Mode::Model.label(), "Model");
        assert_eq!(Mode::Animasi.label(), "Animasi");
        assert_eq!(Mode::Simulasi.label(), "Simulasi");
    }

    #[test]
    fn demo_tidak_kosong_dan_manifold() {
        let st = GuiState::new_demo();
        assert!(st.scene().objects.len() >= 4);
        assert_eq!(st.frame, 1.0);
        assert_eq!(st.selected.as_deref(), Some("bola_emas"));
        // Benda padat demo harus manifold tertutup (lantai plane terbuka).
        for name in ["bola_emas", "kotak_merah", "cincin_biru"] {
            let o = st.scene().get(name).expect(name);
            assert!(
                sculpta_core::audit(&o.mesh).is_closed_manifold(),
                "{name} harus manifold tertutup: {}",
                sculpta_core::audit(&o.mesh).summary()
            );
        }
        let lines = st.audit_lines();
        assert_eq!(lines.len(), st.scene().objects.len());
        assert!(lines
            .iter()
            .any(|l| l.starts_with("bola_emas:") && l.contains("manifold tertutup=YA")));
        assert!(!st.scene().lights.is_empty());
        assert!(!st.log.is_empty());
    }

    #[test]
    fn empty_hanya_lantai_dan_lampu() {
        let st = GuiState::new_empty();
        assert_eq!(st.scene().objects.len(), 1);
        assert_eq!(st.scene().objects[0].name, "lantai");
        assert_eq!(st.scene().lights.len(), 1);
        assert_eq!(st.frame_range(), (1.0, 61.0, 24.0));
    }

    #[test]
    fn add_primitive_menambah_dan_memilih() {
        let mut st = GuiState::new_empty();
        let before = st.line_count();
        let name = st.add_primitive("box").unwrap();
        assert_eq!(name, "kotak1");
        assert_eq!(st.line_count(), before + 1);
        assert_eq!(st.selected.as_deref(), Some("kotak1"));
        assert!(st.selected_object().is_some());
        // Di atas lantai: centroid z positif.
        assert!(centroid_of(&st, "kotak1")[2] > 0.0);

        let name2 = st.add_primitive("box").unwrap();
        assert_eq!(name2, "kotak2");
        let bola = st.add_primitive("sphere").unwrap();
        assert_eq!(bola, "bola1");
        for kind in ["cylinder", "cone", "plane", "torus"] {
            st.add_primitive(kind).unwrap();
        }
        assert!(st.add_primitive("piramida").is_err());
    }

    #[test]
    fn apply_line_gagal_rollback() {
        let mut st = GuiState::new_demo();
        let lines_before = st.line_count();
        let objects_before = st.scene().objects.len();
        let script_before = st.script_text();

        assert!(st.apply_line("perintah_ngawur x y z").is_err());
        assert!(st.apply_line("move tidak_ada 1 0 0").is_err());
        assert!(st.apply_line("box").is_err());

        assert_eq!(st.line_count(), lines_before);
        assert_eq!(st.scene().objects.len(), objects_before);
        assert_eq!(st.script_text(), script_before);
        assert!(st.status.starts_with("Gagal"));
        assert!(!st.can_undo() || st.line_count() == lines_before);
    }

    #[test]
    fn set_position_menggeser_centroid() {
        let mut st = GuiState::new_empty();
        st.add_primitive("box").unwrap();
        st.set_position([2.0, -1.0, 1.5]).unwrap();
        let c = centroid_of(&st, "kotak1");
        assert!((c[0] - 2.0).abs() < 1e-3, "x={}", c[0]);
        assert!((c[1] + 1.0).abs() < 1e-3, "y={}", c[1]);
        assert!((c[2] - 1.5).abs() < 1e-3, "z={}", c[2]);
        // Panggilan coalesced kedua: posisi akhir tetap tepat
        // (delta dihitung dari centroid sebelum baris move pertama).
        st.set_position([-3.0, 2.0, 0.8]).unwrap();
        let c = centroid_of(&st, "kotak1");
        assert!((c[0] + 3.0).abs() < 1e-3, "x={}", c[0]);
        assert!((c[1] - 2.0).abs() < 1e-3, "y={}", c[1]);
        assert!((c[2] - 0.8).abs() < 1e-3, "z={}", c[2]);
    }

    #[test]
    fn set_color_dan_material_berubah() {
        let mut st = GuiState::new_empty();
        st.add_primitive("sphere").unwrap();
        st.set_color([0.2, 0.4, 0.9]).unwrap();
        let o = st.selected_object().unwrap();
        assert!((o.color[0] - 0.2).abs() < 1e-6);
        assert!((o.color[1] - 0.4).abs() < 1e-6);
        assert!((o.color[2] - 0.9).abs() < 1e-6);

        st.set_material(0.15, 0.85).unwrap();
        let o = st.selected_object().unwrap();
        assert!((o.roughness - 0.15).abs() < 1e-6);
        assert!((o.metallic - 0.85).abs() < 1e-6);
    }

    #[test]
    fn coalesced_tidak_menambah_baris() {
        let mut st = GuiState::new_empty();
        st.add_primitive("box").unwrap();
        let base = st.line_count();

        st.set_color([1.0, 0.0, 0.0]).unwrap();
        assert_eq!(st.line_count(), base + 1);
        st.set_color([0.0, 1.0, 0.0]).unwrap();
        st.set_color([0.0, 0.0, 1.0]).unwrap();
        assert_eq!(st.line_count(), base + 1, "slider warna = 1 baris");

        // Tag berbeda menambah baris baru.
        st.set_material(0.5, 0.5).unwrap();
        assert_eq!(st.line_count(), base + 2);

        // API coalesced generik juga.
        st.apply_coalesced("uji", "color kotak1 0.1 0.1 0.1").unwrap();
        assert_eq!(st.line_count(), base + 3);
        st.apply_coalesced("uji", "color kotak1 0.2 0.2 0.2").unwrap();
        assert_eq!(st.line_count(), base + 3);

        // Satu undo mengembalikan seluruh drag coalesced terakhir.
        assert!(st.undo());
        assert_eq!(st.line_count(), base + 2);
    }

    #[test]
    fn undo_redo() {
        let mut st = GuiState::new_empty();
        assert!(!st.can_undo());
        assert!(!st.undo());

        st.add_primitive("box").unwrap();
        assert!(st.can_undo());
        assert!(st.scene().get("kotak1").is_some());

        assert!(st.undo());
        assert!(st.scene().get("kotak1").is_none());
        assert!(st.can_redo());

        assert!(st.redo());
        assert!(st.scene().get("kotak1").is_some());
        assert!(!st.can_redo());
        assert!(!st.redo());

        // Aksi baru setelah undo membersihkan redo.
        assert!(st.undo());
        st.add_primitive("sphere").unwrap();
        assert!(!st.can_redo());
    }

    #[test]
    fn console_submit() {
        let mut st = GuiState::new_empty();
        st.console = "box konsol 1 1 1 at 0 0 0.5".to_string();
        st.console_submit().unwrap();
        assert!(st.console.is_empty());
        assert!(st.scene().get("konsol").is_some());

        // Konsol kosong: Ok, tidak menambah baris.
        let n = st.line_count();
        st.console_submit().unwrap();
        assert_eq!(st.line_count(), n);

        // Baris salah: Err, konsol tetap dikosongkan, state utuh.
        st.console = "ngawur sekali".to_string();
        assert!(st.console_submit().is_err());
        assert!(st.console.is_empty());
        assert_eq!(st.line_count(), n);
    }

    #[test]
    fn set_frame_clamp_dan_evaluated_beda() {
        let mut st = GuiState::new_demo();
        st.set_frame(999.0);
        assert_eq!(st.frame, 61.0);
        st.set_frame(-10.0);
        assert_eq!(st.frame, 1.0);

        // Di frame 31 bola emas terangkat 1.6 oleh keyframe.
        st.set_frame(31.0);
        let rest = centroid_of(&st, "bola_emas");
        let evaluated = st.evaluated_scene();
        let lifted = evaluated.get("bola_emas").unwrap().mesh.centroid();
        assert!(
            lifted[2] > rest[2] + 1.0,
            "evaluated z={} harus di atas rest z={}",
            lifted[2],
            rest[2]
        );
        // Kamera orbit juga bergerak dari posisi istirahat.
        assert_ne!(evaluated.camera.position, st.scene().camera.position);
    }

    #[test]
    fn camera_preset_menambah_track_kamera() {
        let mut st = GuiState::new_empty();
        assert!(st
            .scene()
            .anim
            .tracks
            .iter()
            .all(|t| t.target != "camera"));
        st.camera_preset("orbit").unwrap();
        assert!(st
            .scene()
            .anim
            .tracks
            .iter()
            .any(|t| t.target == "camera" && t.channel == "loc"));
        for preset in ["dolly", "pan", "zoom"] {
            st.camera_preset(preset).unwrap();
        }
        assert!(st.camera_preset("terbang").is_err());
    }

    #[test]
    fn add_keyframe_selected() {
        let mut st = GuiState::new_empty();
        assert!(st.add_keyframe_selected().is_err(), "belum ada pilihan");
        st.add_primitive("box").unwrap();
        st.set_frame(12.0);
        st.add_keyframe_selected().unwrap();
        assert!(st
            .scene()
            .anim
            .tracks
            .iter()
            .any(|t| t.target == "kotak1" && t.channel == "loc"));
    }

    #[test]
    fn export_glb_dan_obj_ke_temp() {
        let st = GuiState::new_demo();

        let glb = temp_path("scene.glb");
        st.export_file(&glb).unwrap();
        let bytes = std::fs::read(&glb).unwrap();
        assert!(bytes.len() > 20);
        assert_eq!(&bytes[0..4], b"glTF");
        let _ = std::fs::remove_file(&glb);

        let obj = temp_path("scene.obj");
        st.export_file(&obj).unwrap();
        let text = std::fs::read_to_string(&obj).unwrap();
        assert!(text.contains("\nv ") || text.starts_with("v "));
        let mtl = obj.with_extension("mtl");
        assert!(mtl.exists(), "file .mtl pendamping harus ada");
        let _ = std::fs::remove_file(&obj);
        let _ = std::fs::remove_file(&mtl);

        for ext in ["stl", "usda", "fbx"] {
            let p = temp_path(&format!("scene.{ext}"));
            st.export_file(&p).unwrap();
            assert!(std::fs::metadata(&p).unwrap().len() > 0);
            let _ = std::fs::remove_file(&p);
        }
        assert!(st.export_file(&temp_path("scene.xyz")).is_err());
    }

    #[test]
    fn save_load_roundtrip() {
        let mut st = GuiState::new_demo();
        st.add_primitive("cone").unwrap();
        let path = temp_path("roundtrip.sculpta");
        st.save_file(&path).unwrap();

        let mut loaded = GuiState::new_empty();
        loaded.load_file(&path).unwrap();
        assert_eq!(loaded.line_count(), st.line_count());
        assert_eq!(
            loaded.scene().objects.len(),
            st.scene().objects.len()
        );
        assert!(loaded.scene().get("kerucut1").is_some());
        assert_eq!(loaded.script_text(), st.script_text());
        let _ = std::fs::remove_file(&path);

        // load_script rusak: Err dan state lama utuh.
        let before = loaded.script_text();
        assert!(loaded.load_script("box rusak").is_err());
        assert_eq!(loaded.script_text(), before);
    }

    #[test]
    fn duplicate_dan_delete() {
        let mut st = GuiState::new_empty();
        st.add_primitive("box").unwrap();
        let copy = st.duplicate_selected().unwrap();
        assert_eq!(copy, "kotak1_salinan");
        assert!(st.scene().get("kotak1").is_some());
        assert!(st.scene().get(&copy).is_some());
        assert_eq!(st.selected.as_deref(), Some(copy.as_str()));

        // Duplikat lagi dari salinan: nama unik berikutnya.
        let copy2 = st.duplicate_selected().unwrap();
        assert_ne!(copy2, copy);
        assert!(st.scene().get(&copy2).is_some());

        st.delete_selected().unwrap();
        assert!(st.scene().get(&copy2).is_none());
        assert!(st.selected.is_none());
        assert!(st.delete_selected().is_err(), "tidak ada pilihan lagi");
    }

    #[test]
    fn rotate_scale_toggle_visible() {
        let mut st = GuiState::new_empty();
        st.add_primitive("box").unwrap();
        let before = centroid_of(&st, "kotak1");
        st.rotate_selected([0.0, 0.0, 45.0]).unwrap();
        st.scale_selected(2.0).unwrap();
        assert!(st.scale_selected(0.0).is_err());
        assert!(st.scale_selected(-1.0).is_err());
        let _ = before;

        assert!(st.selected_object().unwrap().visible);
        st.toggle_visible_selected().unwrap();
        assert!(!st.selected_object().unwrap().visible);
        st.toggle_visible_selected().unwrap();
        assert!(st.selected_object().unwrap().visible);
    }

    #[test]
    fn render_png_tidak_menyimpan_baris() {
        let mut st = GuiState::new_empty();
        let n = st.line_count();
        let path = temp_path("render-uji.png");
        st.render_png(&path, false).unwrap();
        assert_eq!(st.line_count(), n, "baris render tidak disimpan");
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[0..4], b"\x89PNG");
        let _ = std::fs::remove_file(&path);
    }
}
