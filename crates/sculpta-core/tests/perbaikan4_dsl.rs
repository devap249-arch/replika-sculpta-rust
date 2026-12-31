//! Integrasi DSL putaran 4: perintah baru benar-benar bisa dipanggil
//! dari script .sculpt (bukan hanya fungsi library).
use sculpta_core::run_script;

#[test]
fn dsl_putaran4() {
    let script = "\
box kotak 2 2 2 at 0 0 1
uv kotak box
uvpack kotak 0.02
sphere bola 0.9 at 2.6 0 1
sculpt bola draw at 2.6 0 1.9 radius 0.7 strength 0.2 dyntopo 0.12
cloth kain 2 1.6 8 6 at -3 0 3 pin top frames 1 12 floor 0 thickness 0.08
fluid air count 216 at 3.6 0 1.4 size 1 1 1 bounds 1 1 floor 0 frames 1 16 flip surface
comp node dasar render width 160 height 120
comp node kunci chromakey dasar key 0.1 0.8 0.1 tolerance 0.35 feather 0.2
comp node lensa lensdistortion kunci k1 0.15
comp output lensa ../../out/perbaikan4-dsl-comp.png
grease stroke frame 1 color 1 0 0 width 5 points 0.2 0.3 0.6 0.6
grease stroke frame 5 color 0 0 1 width 5 points 0.3 0.5 0.7 0.8 0.9 0.4
grease render ../../out/perbaikan4-dsl-onion.png width 160 height 120 frame 3 onion
grease anim ../../out/perbaikan4-dsl-tween 1 5 width 160 height 120 tween
seq clip ../../out/perbaikan4-fluid.mp4 duration 2
seq clip ../../out/perbaikan4-putar.mp4 duration 2
seq transition wipeleft 0.3
seq speed 0 2
seq speedramp 1 0.5 1.5
box dinding 4 4 0.000000001 at 0 6 2
box pemotong 2 6 4 at 0 6 2
difference sisa dinding pemotong exact
render ../../out/perbaikan4-dsl-pt.png pathtrace 96 72 samples 4 caustics 2000 caustic-bounces 2 mis on
";
    let r = run_script(script).expect("script putaran 4");
    let (scene, log) = (&r.scene, &r.log);
    let joined = log.join("\n");
    for needle in [
        "UV per-corner",
        "6 island",
        "dyntopo bola",
        "cloth kain",
        "fluid air surface",
        "comp node kunci chromakey ok",
        "comp node lensa lensdistortion ok",
        "grease render",
        "seq transition wipeleft",
        "seq speed klip 0",
        "seq speedramp klip 1",
        "boolean exact: fallback=0",
    ] {
        assert!(joined.contains(needle), "log tidak memuat {needle}:\n{joined}");
    }
    assert!(scene.get("sisa").is_some());
    assert!(scene.get("air").is_some());
}

#[test]
fn dsl_textttfshape_bila_font_ada() {
    let font = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf";
    if !std::path::Path::new(font).exists() {
        return; // font sistem tidak ada di mesin ini; parser diuji di perbaikan4_misc
    }
    let script = format!(
        "textttfshape judul {font} 1 0.2 ffi AV\ncheck judul\n");
    let r = run_script(&script).expect("textttfshape");
    let log = &r.log;
    assert!(log.join("\n").contains("textttfshape judul ligature GSUB="),
            "{log:?}");
}
