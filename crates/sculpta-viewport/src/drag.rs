//! State machine drag mouse murni (tanpa winit/GPU): orbit, pan,
//! deteksi klik vs drag, dan zoom roda. Lapisan winit di `lib.rs`
//! hanya menerjemahkan event menjadi panggilan di sini, sehingga
//! seluruh logikanya teruji unit test tanpa jendela.
//!
//! Aturan (sama seperti handler winit sebelumnya):
//! - Drag kiri = orbit; lepas kiri dengan gerak < [`CLICK_MAX_MOVE`]
//!   piksel = klik (untuk picking).
//! - Shift+drag kiri, drag kanan, drag tengah = pan (bukan klik).
//! - Tombol kedua saat drag aktif diabaikan; lepas tombol yang
//!   bukan tombol aktif tidak mengakhiri drag.
//! - Shift dibaca saat tombol ditekan; mengubah Shift di tengah
//!   drag tidak mengganti mode.

use crate::OrbitCamera;

/// Gerak maksimum (piksel) agar lepas tombol kiri masih dihitung klik.
pub const CLICK_MAX_MOVE: f64 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragButton {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragMode {
    Idle,
    Orbit,
    Pan,
}

/// Hasil lepas tombol mouse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DragEvent {
    None,
    /// Klik kiri tanpa drag berarti: posisi kursor saat lepas
    /// (untuk ray picking oleh pemanggil).
    Click { x: f64, y: f64 },
}

#[derive(Clone, Copy, Debug)]
pub struct DragState {
    mode: DragMode,
    button: Option<DragButton>,
    shift: bool,
    last: Option<(f64, f64)>,
    press_pos: Option<(f64, f64)>,
    /// Jarak gerak terbesar dari titik tekan (deteksi klik).
    press_moved: f64,
}

impl Default for DragState {
    fn default() -> Self {
        DragState {
            mode: DragMode::Idle,
            button: None,
            shift: false,
            last: None,
            press_pos: None,
            press_moved: 0.0,
        }
    }
}

impl DragState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mode(&self) -> DragMode {
        self.mode
    }

    pub fn is_dragging(&self) -> bool {
        self.mode != DragMode::Idle
    }

    /// Perbarui status Shift (dari event modifier). Hanya memengaruhi
    /// drag berikutnya, bukan drag yang sedang berjalan.
    pub fn set_shift(&mut self, shift: bool) {
        self.shift = shift;
    }

    pub fn shift(&self) -> bool {
        self.shift
    }

    /// Posisi kursor terakhir yang diketahui (untuk picking dsb.).
    pub fn last_cursor(&self) -> Option<(f64, f64)> {
        self.last
    }

    /// Tombol ditekan di (x, y). Diabaikan bila drag lain aktif.
    pub fn mouse_down(&mut self, button: DragButton, x: f64, y: f64) {
        self.last = Some((x, y));
        if self.is_dragging() {
            return;
        }
        self.button = Some(button);
        self.mode = match button {
            DragButton::Left if !self.shift => DragMode::Orbit,
            _ => DragMode::Pan,
        };
        self.press_pos = Some((x, y));
        self.press_moved = 0.0;
    }

    /// Kursor bergerak ke (x, y): terapkan orbit/pan ke kamera.
    /// Mengembalikan `true` bila kamera berubah (perlu redraw).
    pub fn mouse_move(&mut self, x: f64, y: f64, camera: &mut OrbitCamera) -> bool {
        if let Some((px, py)) = self.press_pos {
            let moved = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
            self.press_moved = self.press_moved.max(moved);
        }
        let mut changed = false;
        if let Some((lx, ly)) = self.last {
            let (dx, dy) = ((x - lx) as f32, (y - ly) as f32);
            match self.mode {
                DragMode::Orbit => {
                    camera.orbit(dx, dy);
                    changed = dx != 0.0 || dy != 0.0;
                }
                DragMode::Pan => {
                    camera.pan(dx, dy);
                    changed = dx != 0.0 || dy != 0.0;
                }
                DragMode::Idle => {}
            }
        }
        self.last = Some((x, y));
        changed
    }

    /// Tombol dilepas di (x, y). Hanya tombol aktif yang mengakhiri
    /// drag. Klik terdeteksi untuk orbit kiri bergerak kecil.
    pub fn mouse_up(&mut self, button: DragButton, x: f64, y: f64) -> DragEvent {
        self.last = Some((x, y));
        if self.button != Some(button) {
            return DragEvent::None;
        }
        // Gerak sampai titik lepas ikut dihitung untuk deteksi klik.
        if let Some((px, py)) = self.press_pos {
            let moved = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
            self.press_moved = self.press_moved.max(moved);
        }
        let event = if self.mode == DragMode::Orbit && self.press_moved < CLICK_MAX_MOVE {
            DragEvent::Click { x, y }
        } else {
            DragEvent::None
        };
        self.mode = DragMode::Idle;
        self.button = None;
        self.press_pos = None;
        self.press_moved = 0.0;
        event
    }

    /// Roda mouse: delta positif = zoom mendekat.
    /// Mengembalikan `true` bila jarak kamera berubah.
    pub fn wheel(&mut self, delta: f32, camera: &mut OrbitCamera) -> bool {
        let before = camera.distance;
        camera.zoom(delta);
        camera.distance != before
    }

    /// Batalkan drag aktif tanpa klik (mis. jendela kehilangan fokus).
    pub fn cancel(&mut self) {
        self.mode = DragMode::Idle;
        self.button = None;
        self.press_pos = None;
        self.press_moved = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam() -> OrbitCamera {
        OrbitCamera::framing([0.0; 3], 2.0)
    }

    #[test]
    fn drag_kiri_orbit_dan_bukan_klik() {
        let (mut drag, mut camera) = (DragState::new(), cam());
        let (yaw0, pitch0, target0) = (camera.yaw, camera.pitch, camera.target);
        drag.mouse_down(DragButton::Left, 100.0, 100.0);
        assert_eq!(drag.mode(), DragMode::Orbit);
        assert!(drag.mouse_move(150.0, 80.0, &mut camera));
        // Seret kanan = yaw berkurang; seret atas (dy<0) = pitch turun.
        assert!(camera.yaw < yaw0, "yaw {} !< {yaw0}", camera.yaw);
        assert!(camera.pitch < pitch0);
        assert_eq!(camera.target, target0, "orbit tidak menggeser target");
        assert_eq!(drag.mouse_up(DragButton::Left, 150.0, 80.0), DragEvent::None);
        assert_eq!(drag.mode(), DragMode::Idle);
    }

    #[test]
    fn klik_kecil_terdeteksi_drag_besar_tidak() {
        let (mut drag, mut camera) = (DragState::new(), cam());
        drag.mouse_down(DragButton::Left, 50.0, 50.0);
        drag.mouse_move(52.0, 51.0, &mut camera);
        assert_eq!(
            drag.mouse_up(DragButton::Left, 52.0, 51.0),
            DragEvent::Click { x: 52.0, y: 51.0 }
        );
        // Bergerak jauh lalu kembali ke titik awal tetap bukan klik
        // (gerak terbesar yang dihitung).
        drag.mouse_down(DragButton::Left, 50.0, 50.0);
        drag.mouse_move(90.0, 50.0, &mut camera);
        drag.mouse_move(50.0, 50.0, &mut camera);
        assert_eq!(drag.mouse_up(DragButton::Left, 50.0, 50.0), DragEvent::None);
    }

    #[test]
    fn shift_drag_kiri_pan_bukan_orbit_bukan_klik() {
        let (mut drag, mut camera) = (DragState::new(), cam());
        let (yaw0, target0) = (camera.yaw, camera.target);
        drag.set_shift(true);
        drag.mouse_down(DragButton::Left, 10.0, 10.0);
        assert_eq!(drag.mode(), DragMode::Pan);
        assert!(drag.mouse_move(60.0, 10.0, &mut camera));
        assert_eq!(camera.yaw, yaw0, "pan tidak mengubah yaw");
        assert_ne!(camera.target, target0, "pan menggeser target");
        // Lepas di dekat titik tekan pun bukan klik (mode pan).
        assert_eq!(drag.mouse_up(DragButton::Left, 11.0, 10.0), DragEvent::None);
        // Shift dilepas: drag kiri berikutnya orbit lagi.
        drag.set_shift(false);
        drag.mouse_down(DragButton::Left, 0.0, 0.0);
        assert_eq!(drag.mode(), DragMode::Orbit);
    }

    #[test]
    fn drag_kanan_dan_tengah_pan() {
        for button in [DragButton::Right, DragButton::Middle] {
            let (mut drag, mut camera) = (DragState::new(), cam());
            let target0 = camera.target;
            drag.mouse_down(button, 0.0, 0.0);
            assert_eq!(drag.mode(), DragMode::Pan);
            assert!(drag.mouse_move(0.0, 40.0, &mut camera));
            assert_ne!(camera.target, target0);
            assert_eq!(drag.mouse_up(button, 0.0, 40.0), DragEvent::None);
        }
    }

    #[test]
    fn shift_di_tengah_drag_tidak_mengganti_mode() {
        let (mut drag, mut camera) = (DragState::new(), cam());
        drag.mouse_down(DragButton::Left, 0.0, 0.0);
        drag.set_shift(true);
        assert_eq!(drag.mode(), DragMode::Orbit);
        let yaw0 = camera.yaw;
        drag.mouse_move(30.0, 0.0, &mut camera);
        assert_ne!(camera.yaw, yaw0, "tetap orbit walau Shift ditekan");
    }

    #[test]
    fn tombol_kedua_dan_lepas_salah_diabaikan() {
        let (mut drag, mut camera) = (DragState::new(), cam());
        drag.mouse_down(DragButton::Left, 0.0, 0.0);
        drag.mouse_down(DragButton::Right, 5.0, 5.0); // diabaikan
        assert_eq!(drag.mode(), DragMode::Orbit);
        // Lepas kanan tidak mengakhiri orbit kiri.
        assert_eq!(drag.mouse_up(DragButton::Right, 5.0, 5.0), DragEvent::None);
        assert_eq!(drag.mode(), DragMode::Orbit);
        drag.mouse_move(40.0, 0.0, &mut camera);
        assert_eq!(drag.mouse_up(DragButton::Left, 40.0, 0.0), DragEvent::None);
        assert!(!drag.is_dragging());
        // Lepas tanpa tekan: tidak ada klik hantu.
        assert_eq!(drag.mouse_up(DragButton::Left, 0.0, 0.0), DragEvent::None);
    }

    #[test]
    fn gerak_tanpa_drag_dan_wheel_zoom() {
        let (mut drag, mut camera) = (DragState::new(), cam());
        let (yaw0, dist0) = (camera.yaw, camera.distance);
        assert!(!drag.mouse_move(100.0, 100.0, &mut camera));
        assert_eq!(camera.yaw, yaw0);
        assert_eq!(drag.last_cursor(), Some((100.0, 100.0)));
        // Roda ke atas (delta +) mendekat, ke bawah menjauh.
        assert!(drag.wheel(1.0, &mut camera));
        assert!(camera.distance < dist0);
        assert!(drag.wheel(-2.0, &mut camera));
        assert!(camera.distance > dist0);
        // Zoom mentok di batas: tidak berubah lagi.
        for _ in 0..50 {
            drag.wheel(10.0, &mut camera);
        }
        assert_eq!(camera.distance, camera.min_distance);
        assert!(!drag.wheel(10.0, &mut camera));
    }

    #[test]
    fn cancel_membatalkan_tanpa_klik() {
        let (mut drag, mut camera) = (DragState::new(), cam());
        drag.mouse_down(DragButton::Left, 10.0, 10.0);
        drag.mouse_move(11.0, 10.0, &mut camera);
        drag.cancel();
        assert!(!drag.is_dragging());
        assert_eq!(drag.mouse_up(DragButton::Left, 11.0, 10.0), DragEvent::None);
    }
}
