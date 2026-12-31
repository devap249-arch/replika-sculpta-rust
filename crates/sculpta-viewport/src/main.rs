//! CLI viewport: jendela interaktif atau render headless GPU.
//!
//! ```text
//! sculpta-viewport [scene.sculpt]                 # jendela (demo bila tanpa berkas)
//! sculpta-viewport scene.sculpt --screenshot keluar.png [--width 960 --height 720]
//! sculpta-viewport scene.sculpt --turntable out/putar [--frames 24 --fps 12 --gif --mp4]
//! ```
//!
//! Headless: kamera/lampu/latar diambil dari scene, panel status
//! teks digambar di pojok kiri atas (`--no-overlay` untuk mati,
//! `--no-gizmo`, `--frame-camera` untuk mengabaikan kamera DSL dan
//! membingkai mesh). Perintah `render`/`export*` di dalam script
//! dilewati saat memuat (dilaporkan), bukan dijalankan.
//! Kontrol jendela: drag kiri orbit, roda mouse zoom, drag
//! kanan/Shift+drag kiri pan, panah/WASD orbit, +/- zoom, klik
//! pilih objek, F wireframe, G gizmo, R reset kamera, Esc/Q keluar.

use std::path::PathBuf;

use sculpta_viewport::{
    load_scene_file, load_scene_script, render_scene_headless, render_turntable, run_scene,
    HeadlessOptions, LoadedScene,
};

const DEMO_SCRIPT: &str = "\
plane lantai 10 10
color lantai 0.45 0.47 0.52
sphere emas 1 48 24 at -1.9 0.2 1
color emas 1 0.71 0.29
box merah 1.7 1.7 1.7 at 1.5 0.5 0.85
bevel merah 0.12 2
color merah 0.8 0.15 0.12
paint merah face top 0.95 0.8 0.2
torus cincin 0.8 0.25 48 24
rotate cincin 70 0 20
move cincin 0.1 -1.9 1.35
color cincin 0.2 0.5 0.9
camera 6.8 -7.8 4.6 look 0 0 0.9 fov 45
light sun -0.45 0.35 -1 energy 3
";

struct Cli {
    scene_path: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    turntable: Option<PathBuf>,
    width: u32,
    height: u32,
    frames: usize,
    fps: f64,
    gif: bool,
    mp4: bool,
    overlay: bool,
    gizmo: bool,
    frame_camera: bool,
}

fn main() {
    let cli = parse_args(&std::env::args().skip(1).collect::<Vec<_>>());

    let loaded: LoadedScene = match &cli.scene_path {
        Some(path) => match load_scene_file(path) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        },
        None => match load_scene_script(DEMO_SCRIPT, "demo") {
            Ok(l) => l,
            Err(e) => {
                eprintln!("script demo gagal: {e}");
                std::process::exit(1);
            }
        },
    };
    if !loaded.skipped.is_empty() {
        eprintln!(
            "catatan: {} perintah berefek samping dilewati saat memuat scene:",
            loaded.skipped.len()
        );
        for line in &loaded.skipped {
            eprintln!("  dilewati: {line}");
        }
    }

    if let Some(path) = &cli.screenshot {
        let options = HeadlessOptions {
            width: cli.width,
            height: cli.height,
            overlay: cli.overlay,
            gizmo: cli.gizmo,
            use_scene_camera: !cli.frame_camera,
        };
        match render_scene_headless(&loaded.scene, &loaded.name, path, &options) {
            Ok(info) => println!(
                "render headless OK: {} ({}x{}, {} byte) adapter={} backend={} tipe={}",
                info.path.display(),
                info.width,
                info.height,
                info.file_bytes,
                info.adapter_name,
                info.backend,
                info.device_type
            ),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if let Some(prefix) = &cli.turntable {
        match render_turntable(
            &loaded.scene,
            &loaded.name,
            prefix,
            cli.frames,
            cli.fps,
            cli.width,
            cli.height,
            cli.overlay,
            cli.gif,
            cli.mp4,
        ) {
            Ok(info) => {
                println!(
                    "turntable OK: {} frame PNG {}-0001.png..{}-{:04}.png ({}x{}) \
                     adapter={} backend={} tipe={}",
                    info.png_paths.len(),
                    prefix.display(),
                    prefix.display(),
                    info.png_paths.len(),
                    cli.width,
                    cli.height,
                    info.adapter_name,
                    info.backend,
                    info.device_type
                );
                if let Some(gif) = &info.gif_path {
                    println!("turntable GIF: {}", gif.display());
                }
                if let Some(mp4) = &info.mp4_path {
                    println!("turntable MP4: {}", mp4.display());
                }
                for warning in &info.warnings {
                    eprintln!("peringatan: {warning}");
                }
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }

    if let Err(e) = run_scene(&loaded.scene) {
        eprintln!("viewport tidak bisa dibuka: {e}");
        eprintln!("(butuh display + GPU/driver yang didukung wgpu)");
        std::process::exit(1);
    }
}

fn parse_args(args: &[String]) -> Cli {
    let mut cli = Cli {
        scene_path: None,
        screenshot: None,
        turntable: None,
        width: 960,
        height: 720,
        frames: 24,
        fps: 12.0,
        gif: false,
        mp4: false,
        overlay: true,
        gizmo: true,
        frame_camera: false,
    };
    let mut i = 0;
    let next = |i: &mut usize, flag: &str| -> String {
        *i += 1;
        match args.get(*i) {
            Some(v) => v.clone(),
            None => usage_error(&format!("{flag} butuh nilai")),
        }
    };
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" => cli.screenshot = Some(PathBuf::from(next(&mut i, "--screenshot"))),
            "--turntable" => cli.turntable = Some(PathBuf::from(next(&mut i, "--turntable"))),
            "--width" => cli.width = parse_dim(&next(&mut i, "--width"), "--width"),
            "--height" => cli.height = parse_dim(&next(&mut i, "--height"), "--height"),
            "--frames" => {
                let v = next(&mut i, "--frames");
                cli.frames = v
                    .parse::<usize>()
                    .ok()
                    .filter(|n| *n >= 1 && *n <= 720)
                    .unwrap_or_else(|| usage_error("--frames butuh bilangan 1..=720"));
            }
            "--fps" => {
                let v = next(&mut i, "--fps");
                cli.fps = v
                    .parse::<f64>()
                    .ok()
                    .filter(|f| *f > 0.0 && *f <= 120.0)
                    .unwrap_or_else(|| usage_error("--fps butuh bilangan 0<fps<=120"));
            }
            "--gif" => cli.gif = true,
            "--mp4" => cli.mp4 = true,
            "--no-overlay" => cli.overlay = false,
            "--no-gizmo" => cli.gizmo = false,
            "--frame-camera" => cli.frame_camera = true,
            "--help" | "-h" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            other if !other.starts_with('-') && cli.scene_path.is_none() => {
                cli.scene_path = Some(PathBuf::from(other));
            }
            other => usage_error(&format!("argumen tidak dikenal: {other}")),
        }
        i += 1;
    }
    if cli.screenshot.is_some() && cli.turntable.is_some() {
        usage_error("--screenshot dan --turntable tidak bisa digabung");
    }
    cli
}

const USAGE: &str = "\
pakai: sculpta-viewport [scene.sculpt] [opsi]
  (tanpa opsi render)          buka jendela viewport (demo bila tanpa berkas)
  --screenshot <png>           render headless GPU satu gambar ke PNG
  --turntable <prefix>         orbit 360 derajat: <prefix>-0001.png dst.
  --frames N                   frame turntable (bawaan 24)
  --fps N                      fps GIF/MP4 turntable (bawaan 12)
  --gif / --mp4                buat juga GIF/MP4 via ffmpeg
  --width N --height N         ukuran render (bawaan 960x720)
  --no-overlay                 tanpa panel teks status
  --no-gizmo                   tanpa gizmo sumbu
  --frame-camera               abaikan kamera DSL, bingkai mesh otomatis";

fn parse_dim(value: &str, flag: &str) -> u32 {
    match value.parse::<u32>().ok().filter(|v| *v > 0 && *v <= 8192) {
        Some(v) => v,
        None => usage_error(&format!("{flag} butuh bilangan 1..=8192")),
    }
}

fn usage_error(msg: &str) -> ! {
    eprintln!("{msg}");
    eprintln!("{USAGE}");
    std::process::exit(2);
}
