//! CLI sculpta: `sculpta run <script.sculpt> [--out file.obj|.stl|.glb|.usda|.fbx]`
use sculpta_core::{audit, export, run_script, stage6};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 || args[1] != "run" {
        eprintln!("pakai: sculpta run <script.sculpt> [--out model.obj|model.stl|model.glb|model.usda|model.fbx]");
        return ExitCode::from(2);
    }
    let src = match std::fs::read_to_string(&args[2]) {
        Ok(s) => s,
        Err(e) => { eprintln!("gagal baca {}: {}", args[2], e); return ExitCode::from(1); }
    };
    let result = match run_script(&src) {
        Ok(r) => r,
        Err(e) => { eprintln!("ERROR: {}", e); return ExitCode::from(1); }
    };
    for l in &result.log { println!("{}", l); }
    println!("--- ringkasan scene: {} objek", result.scene.objects.len());
    for o in &result.scene.objects {
        println!("  {}: {}", o.name, audit(&o.mesh).summary());
    }

    if let Some(p) = args.iter().position(|a| a == "--out") {
        let out = match args.get(p + 1) {
            Some(o) => o.clone(),
            None => { eprintln!("--out butuh nama file"); return ExitCode::from(2); }
        };
        let lower = out.to_lowercase();
        let write_res = if lower.ends_with(".obj") {
            let mtl = out.trim_end_matches(".obj").to_string() + ".mtl";
            let mtl_name = std::path::Path::new(&mtl)
                .file_name().unwrap().to_string_lossy().to_string();
            std::fs::write(&mtl, export::to_mtl(&result.scene))
                .and_then(|_| std::fs::write(&out, export::to_obj(&result.scene, &mtl_name)))
        } else if lower.ends_with(".stl") {
            std::fs::write(&out, export::to_stl_binary(&result.scene))
        } else if lower.ends_with(".glb") {
            std::fs::write(&out, export::to_glb(&result.scene))
        } else if lower.ends_with(".usda") || lower.ends_with(".usd") {
            std::fs::write(&out, stage6::to_usda(&result.scene))
        } else if lower.ends_with(".fbx") {
            std::fs::write(&out, stage6::to_fbx_ascii(&result.scene))
        } else {
            eprintln!("format tidak dikenal (pakai .obj/.stl/.glb/.usda/.fbx): {}", out);
            return ExitCode::from(2);
        };
        match write_res {
            Ok(_) => println!("export tertulis: {}", out),
            Err(e) => { eprintln!("gagal tulis {}: {}", out, e); return ExitCode::from(1); }
        }
    }
    ExitCode::SUCCESS
}
