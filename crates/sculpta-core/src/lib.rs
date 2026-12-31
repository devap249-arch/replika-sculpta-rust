//! sculpta-core: inti replika Sculpta + fitur Blender, full Rust,
//! tanpa dependensi eksternal. Clean-room, ditulis dari nol.
//!
//! API publik:
//! - [`run_script`] — jalankan script perintah teks `.sculpt`
//!   (lihat dokumentasi modul [`dsl`] untuk daftar perintah).
//! - [`mesh`] — `Mesh`, `Object`, `Scene`, [`audit`] manifold.
//! - [`prim`] — primitif box/cylinder/sphere/cone/plane/torus.
//! - [`ops`] — operasi modeling tahap 2 (extrude, bevel, modifier,
//!   kurva Bezier, teks 3D piksel+stroke, UV, pengukuran, snap,
//!   subdivision Catmull-Clark, bevel busur, seleksi face).
//! - [`csg`] — boolean union/difference/intersect.
//! - [`export`] — OBJ+MTL, STL binary, GLB (termasuk UV + PBR).
//! - [`import`] — OBJ, STL, GLB.
//! - [`render`] — raster CPU (shadow map, SSAO, env map, supersampling),
//!   path tracer Monte Carlo + denoiser, material PBR GGX,
//!   tekstur PPM, kamera orbit, PNG encoder. Tahap 3 + perbaikan.
//! - [`stage6`] — shader/geometry/compositor node graph teks,
//!   video sequencer (FFmpeg), grease pencil 2D, motion
//!   tracking, USD (USDA) + FBX ASCII import/export. Tahap 6.
//! - [`anim`] — keyframe + easing, kamera bergerak (dolly/pan/
//!   orbit/zoom), F-curve teks, rigging + skinning + IK dua
//!   tulang, shape keys, parenting, encoder GIF. Tahap 4.
//!
//! Contoh:
//! ```
//! use sculpta_core::{run_script, audit};
//! let r = run_script("box kotak 2 2 2\nbevel kotak 0.2\n").unwrap();
//! assert!(audit(&r.scene.objects[0].mesh).is_closed_manifold());
//! ```
pub mod anim;
pub mod csg;
pub mod dof_sss;
pub mod dsl;
pub mod export;
pub mod import;
pub mod karakter2d;
pub mod mesh;
pub mod ops;
pub mod perbaikan2;
pub mod perbaikan2_media;
pub mod perbaikan3;
pub mod prim;
pub mod render;
pub mod script_expand;
pub mod sim;
pub mod stage6;

pub use dsl::{run_script, RunResult};
pub use mesh::{audit, Audit, Mesh, Object, Scene};
