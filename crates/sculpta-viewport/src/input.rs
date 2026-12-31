//! Kontrol keyboard murni (tanpa winit): pemetaan tombol -> aksi dan
//! penerapan aksi ke kamera/status viewport. Lapisan winit di
//! `lib.rs` hanya menerjemahkan `KeyCode` menjadi [`Key`].

use crate::OrbitCamera;

/// Tombol yang dikenali viewport (abstraksi dari winit `KeyCode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    W,
    A,
    S,
    D,
    Plus,
    Minus,
    R,
    F,
    G,
    Escape,
    Q,
    Other,
}

/// Aksi viewport dari satu ketukan tombol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    /// Orbit: delta yaw/pitch dalam "langkah" (tanda saja di sini;
    /// besar langkah di [`apply_action`]).
    Orbit { yaw_steps: i32, pitch_steps: i32 },
    /// Zoom: +1 mendekat, -1 menjauh.
    Zoom(i32),
    ResetCamera,
    ToggleWireframe,
    ToggleGizmo,
    Quit,
    None,
}

pub fn action_for_key(key: Key) -> KeyAction {
    match key {
        // Panah & WASD: kiri/A orbit ke kiri, dst. W/Atas menaikkan
        // kamera (pitch +), S/Bawah menurunkan.
        Key::Left | Key::A => KeyAction::Orbit { yaw_steps: 1, pitch_steps: 0 },
        Key::Right | Key::D => KeyAction::Orbit { yaw_steps: -1, pitch_steps: 0 },
        Key::Up | Key::W => KeyAction::Orbit { yaw_steps: 0, pitch_steps: 1 },
        Key::Down | Key::S => KeyAction::Orbit { yaw_steps: 0, pitch_steps: -1 },
        Key::Plus => KeyAction::Zoom(1),
        Key::Minus => KeyAction::Zoom(-1),
        Key::R => KeyAction::ResetCamera,
        Key::F => KeyAction::ToggleWireframe,
        Key::G => KeyAction::ToggleGizmo,
        Key::Escape | Key::Q => KeyAction::Quit,
        Key::Other => KeyAction::None,
    }
}

/// Status tampilan yang bisa diubah keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewState {
    pub wireframe: bool,
    pub gizmo: bool,
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState { wireframe: false, gizmo: true }
    }
}

/// Satu langkah orbit keyboard, radian (~7,5°).
pub const ORBIT_STEP_RAD: f32 = 0.13;
/// Satu langkah zoom keyboard (faktor jarak per ketukan).
pub const ZOOM_STEP: f32 = 1.0;

/// Terapkan aksi; mengembalikan `true` bila tampilan berubah
/// (perlu redraw) — `Quit`/`None` mengembalikan `false` di sini,
/// pemanggil menangani keluar sendiri.
pub fn apply_action(
    action: KeyAction,
    camera: &mut OrbitCamera,
    initial_camera: &OrbitCamera,
    state: &mut ViewState,
) -> bool {
    match action {
        KeyAction::Orbit { yaw_steps, pitch_steps } => {
            // OrbitCamera::orbit memakai piksel (0,008 rad/piksel);
            // balik ke piksel supaya batas pitch sama persis.
            let px = ORBIT_STEP_RAD / 0.008;
            camera.orbit(-yaw_steps as f32 * px, pitch_steps as f32 * px);
            true
        }
        KeyAction::Zoom(steps) => {
            camera.zoom(steps as f32 * ZOOM_STEP);
            true
        }
        KeyAction::ResetCamera => {
            *camera = *initial_camera;
            true
        }
        KeyAction::ToggleWireframe => {
            state.wireframe = !state.wireframe;
            true
        }
        KeyAction::ToggleGizmo => {
            state.gizmo = !state.gizmo;
            true
        }
        KeyAction::Quit | KeyAction::None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (OrbitCamera, OrbitCamera, ViewState) {
        let cam = OrbitCamera::framing([0.0; 3], 2.0);
        (cam, cam, ViewState::default())
    }

    #[test]
    fn pemetaan_tombol() {
        assert_eq!(action_for_key(Key::Left), action_for_key(Key::A));
        assert_eq!(action_for_key(Key::Up), action_for_key(Key::W));
        assert_eq!(action_for_key(Key::Plus), KeyAction::Zoom(1));
        assert_eq!(action_for_key(Key::Minus), KeyAction::Zoom(-1));
        assert_eq!(action_for_key(Key::R), KeyAction::ResetCamera);
        assert_eq!(action_for_key(Key::F), KeyAction::ToggleWireframe);
        assert_eq!(action_for_key(Key::Escape), KeyAction::Quit);
        assert_eq!(action_for_key(Key::Other), KeyAction::None);
    }

    #[test]
    fn orbit_keyboard_menggeser_yaw_pitch_dan_terbatas() {
        let (mut cam, init, mut state) = setup();
        let (yaw0, pitch0) = (cam.yaw, cam.pitch);
        assert!(apply_action(action_for_key(Key::D), &mut cam, &init, &mut state));
        assert!((cam.yaw - (yaw0 - ORBIT_STEP_RAD)).abs() < 1e-5);
        assert!(apply_action(action_for_key(Key::W), &mut cam, &init, &mut state));
        assert!((cam.pitch - (pitch0 + ORBIT_STEP_RAD)).abs() < 1e-5);
        // Pitch tidak pernah melewati batas walau ditekan terus.
        for _ in 0..100 {
            apply_action(action_for_key(Key::W), &mut cam, &init, &mut state);
        }
        assert!(cam.pitch <= 1.45);
    }

    #[test]
    fn zoom_reset_dan_toggle() {
        let (mut cam, init, mut state) = setup();
        let d0 = cam.distance;
        apply_action(action_for_key(Key::Plus), &mut cam, &init, &mut state);
        assert!(cam.distance < d0, "+ harus mendekat");
        apply_action(action_for_key(Key::Minus), &mut cam, &init, &mut state);
        apply_action(action_for_key(Key::Minus), &mut cam, &init, &mut state);
        assert!(cam.distance > d0, "- harus menjauh");
        cam.orbit(50.0, 50.0);
        apply_action(action_for_key(Key::R), &mut cam, &init, &mut state);
        assert_eq!(cam.yaw, init.yaw);
        assert_eq!(cam.distance, init.distance);
        assert!(!state.wireframe && state.gizmo);
        apply_action(action_for_key(Key::F), &mut cam, &init, &mut state);
        apply_action(action_for_key(Key::G), &mut cam, &init, &mut state);
        assert!(state.wireframe && !state.gizmo);
        // Quit/None tidak mengubah apa pun.
        assert!(!apply_action(KeyAction::Quit, &mut cam, &init, &mut state));
        assert!(!apply_action(KeyAction::None, &mut cam, &init, &mut state));
    }
}
