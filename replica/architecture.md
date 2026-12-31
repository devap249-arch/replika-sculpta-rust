# Arsitektur — Replika Sculpta + Blender, full Rust

## Prinsip

- 100% Rust, tanpa dependensi eksternal di MVP (std saja) supaya build
  cepat dan tidak rapuh. Crate eksternal hanya bila perlu (wgpu untuk
  viewport/render GPU tahap lanjut).
- Clean-room: semua kode ditulis dari nol.
- Headless-first: inti mesh/ops tidak tahu soal GUI; CLI dan (nanti)
  viewport adalah kulit di atas library yang sama.
- Setiap operasi yang merusak mesh (berlubang/non-manifold) dilaporkan,
  bukan diam-diam diteruskan — ciri khas Sculpta.

## Workspace crate

```
replika-sculpta-rust/
  Cargo.toml                  workspace
  crates/
    sculpta-core/             mesh, primitif, transform, CSG, audit,
                              material, exporter OBJ/STL/GLB, parser DSL
    sculpta-cli/              binary `sculpta` (run script, export)
    (render tahap 3 + anim tahap 4 masih modul di sculpta-core)
    (sim tahap 5 masih modul `sim` di sculpta-core)
  examples/                   script .sculpt contoh
  replica/                    recon.md, features.csv, architecture.md
```

MVP menggabungkan core+io+ops dalam `sculpta-core` (modul terpisah di
dalamnya: `mesh`, `prim`, `ops`, `csg`, `export`, `import`, `render`, `dsl`); dipecah jadi crate
sendiri saat ukurannya menuntut. Modul kini: `mesh`, `prim`, `ops`,
`csg`, `export`, `import`, `render`, `anim`, `sim`, `dsl`.

## Data inti

- `Mesh { vertices: Vec<[f64;3]>, faces: Vec<[u32;3]>, face_group: Vec<u32>,
  groups: Vec<String> }` — segitiga saja; grup = named faces.
- `Object { name, mesh, color, roughness, metallic, emission, texture, .. }`,
  `Scene { objects, camera, lights, background, anim }`. Mesh juga membawa
  UV + warna cat per-vertex/per-face.
- Animasi (tahap 4, modul `anim`): mesh tersimpan rest pose dunia;
  `Animation { tracks, frame range/fps/loop, parents, bones, weights,
  shape_keys }`. Track = target+kanal+keyframe (nilai + easing segmen).
  `evaluate(scene, frame)` membake Scene baru: shape key blend ->
  linear blend skinning -> transform objek (delta loc/rot/scale
  mengelilingi centroid) -> rantai induk; kamera loc/look/fov.
  Preset kamera orbit/dolly/pan/zoom menghasilkan keyframe kamera.
  GIF animasi: palet median-cut + LZW ditulis dari nol. MP4 H.264
  di-encode FFmpeg eksternal dari PNG sequence. Animasi GLB dibake
  per frame: transform objek, node parenting bersarang, kamera,
  morph weights, skinning joints. IK dua tulang (hukum kosinus).
- Audit: hitung edge berarah; manifold tertutup bila tiap edge punya
  pasangan berlawanan arah; lubang = edge tanpa pasangan. Volume via
  teorema divergensi.

## Boolean CSG

BSP-tree CSG (polygon clipping klasik, ditulis dari nol): union,
difference, intersect untuk mesh tertutup. Kasus koplanar:
epsilon konsisten berskala model + snap titik ke bidang, normal
Newell, post-proses las/T-junction/kulit, urutan bidang pembelah
alternatif dipilih dari skor audit. Bukan robust-exact — audit
setelah boolean tetap wajib, kegagalan dilaporkan & di-rollback.

## Perbaikan kekurangan tahap 1-4

Subdivision Catmull-Clark (rekonstruksi quad koplanar + CC
poligon), bevel profil busur, extrude/inset seleksi face/grup,
teks stroke, denoiser a-trous joint-bilateral, tekstur PPM,
env map prosedural raster, shadow-size/ao-radius, GLB
parenting/kamera/morph/skinning, IK dua tulang + boneloc,
MP4 via FFmpeg eksternal, CSG koplanar. 97 tes lulus.

## Roadmap bertahap (target akhir: semuanya)

| Tahap | Isi | Status |
|-------|-----|--------|
| 1 MVP | DSL teks, primitif (box/cylinder/sphere/cone/plane/torus), transform, duplicate, boolean CSG, named faces/groups, warna/material dasar, audit manifold/lubang, volume/bbox, export OBJ+MTL/STL/GLB | **selesai, teruji** |
| 2 Modeling | extrude, bevel, inset, loop cut, knife, mirror/array/subdivision (Loop)/solidify/screw/displace modifier, kurva Bezier, teks 3D font piksel, UV unwrap dasar, import OBJ/STL/GLB, undo/redo + rollback, ukur/snap/grid/unit, koleksi | **selesai, teruji (20 tes)** |
| 3 Render | raster CPU (z-buffer, shadow map PCF, SSAO, supersampling, PNG encoder sendiri), kamera+lampu point/sun/spot, material PBR GGX+emisi+tekstur prosedural, paint/UV editor teks, path tracer Monte Carlo BVH+NEE; fondasi viewport OrbitCamera+turntable, trait Renderer (wgpu belum: tidak ada GPU) | **selesai, teruji (33 tes)** |
| 4 Animasi | keyframe+easing+loop/pingpong, kamera bergerak (dolly/pan/orbit/zoom + keyframe loc/look/fov), F-curve teks, rigging/armature+skinning, shape keys, parenting, render frame sequence PNG + GIF animasi, animasi GLB | **selesai, teruji (46 tes)** |
| — Perbaikan | CC, bevel busur, seleksi face, denoise, PPM, env map, GLB lengkap, IK, MP4 FFmpeg, CSG koplanar | **selesai, teruji (97 tes)** |
| 5 Sculpt & sim | sculpt brush (7 brush), remesh voxel marching tetrahedra, rigid body bola pembatas, cloth Verlet, soft body massa-pegas+tekanan, particle balistik, fluid SPH skala kecil; bake keyframe/shape key | **selesai, teruji (109 tes)** |
| 6 Lanjut | shader node graph, geometry nodes, compositor, video sequencer, grease pencil, motion tracking, USD/FBX import/export | **selesai, teruji (118 tes)** |

## Sculpt & simulasi (tahap 5, modul `sim`)

Brush bekerja pada vertex yang ada dengan falloff halus (draw/clay/
smooth/flatten/inflate/pinch/grab); resolusi = kerapatan mesh.
Remesh voxel: okupansi via ray parity per baris, medan dihaluskan,
marching tetrahedra iso 0,5, las vertex berimpit -> manifold.
Simulasi di-bake ke animasi tahap 4 (rigid = keyframe loc; cloth/
soft/particle/fluid = shape key per frame dengan crossfade linear).
Rigid: bola pembatas + lantai + antar-bola. Cloth: Verlet +
constraint edge + pin + angin + lantai/bola. Soft: pegas edge +
tekanan volume. Particle: balistik + umur + emisi tersebar.
Fluid: SPH (densitas poly6, tekanan, viskositas) + koreksi posisi
anti-tumpang-tindih, dinding+lantai, render bola kecil.
Skala jujur: ratusan partikel, tanpa CCD/self-collision/permukaan
fluid halus.

## Risiko teknis

1. CSG robust (koplanar, presisi f64) — mitigasi: audit + tolak hasil rusak.
2. Render berkualitas setara Cycles — bertahap, mulai raster lalu path tracer CPU, GPU via wgpu/Colab.
3. Simulasi — mulai dari yang sederhana (rigid body) sebelum cairan.

## Node graph & tahap 6 (modul `stage6`)

Shader graph per objek dievaluasi per titik shading menjadi
permukaan PBR (base/roughness/metallic/emisi + bump normal),
dipakai raster dan path tracer lewat `render::surface_of`.
Geometry nodes: nilai Mesh/Points, distribute berbobot luas
deterministik (hash seed), instance merge, boolean memakai CSG
yang sama. Compositor: CompImage RGB+alpha; alpha render =
aproksimasi beda terhadap latar, layer grease alpha sejati.
Grease pencil: stroke ternormalisasi dirasterisasi jarak-segmen
+ fill point-in-polygon. Sequencer: filter_complex FFmpeg
(trim/setpts/scale/pad/xfade/concat/drawtext). Tracking:
template matching SSD luma + estimasi translasi/skala 2D.
USD: USDA teks tulis+parser subset; FBX: ASCII subset
tulis+parser, binary ditolak. Final: 48 yes / 13 partial /
1 no (GPU) / 3 skip dari 65 baris fitur.

## Perbaikan kekurangan 2

Inti tetap std saja. Modul `perbaikan2` (PnP Gauss-Newton,
USD timeSamples, FBX binary 7400 subset + ASCII animasi,
paintbrush UV), `perbaikan2_media` (PNG decoder inflate/
unfilter/Adam7, TTF cmap/glyf extrude). Render: Image.alpha
coverage sejati raster+pathtrace, volume homogen
atenuasi+inscatter, photon caustics 1 pantulan specular.
Sim: SelfCollider spatial-hash cloth/soft, fluid surface
marching tetrahedra dari medan densitas partikel.
Stage6: alpha compositor sejati, grease layer/pressure,
sequencer audio FFmpeg. Crate opsional `sculpta-viewport`
(wgpu+winit) di luar default-members: compile terverifikasi,
runtime display/GPU belum teruji di VM. Matriks final:
50 yes / 12 partial / 0 no / 3 skip, 143 tes inti + 4 viewport.

## Perbaikan kekurangan 3

Inti tetap std saja. Modul baru `perbaikan3`: noise 3D value
noise deterministik (fbm 3 oktaf) untuk volumetrik heterogen
(integral transmittance numerik; amp 0 = homogen eksak),
denoise AOV joint-bilateral à-trous dari buffer albedo+normal
path tracer, grid densitas photon caustics (splat kernel
kerucut radius adaptif dari kerapatan, gather trilinear O(1);
default 24.000 photon/lampu), thicken solidify hasil bake
(manifold, shape key + bobot skinning ikut), fluid SPH
spatial-hash (`fast`, sampai 12.000 partikel; permukaan
smoothing medan dapat diatur `surface smooth/cell`), UV island
pack shelf, paint3d titik permukaan (vertex color falloff),
fcurve copy/mirror, shadergroup simpan/pakai graph, bundle
adjustment bergantian pose kamera + titik 3D (kamera pertama
jangkar gauge, intrinsik tetap), TTF kerning tabel `kern` +
ligature codepoint U+FB00–FB04 (GSUB tidak diparse), USDA
animasi material + kamera lengkap (USDC biner belum, ditolak
jelas), boolean terpusat ke origin agar fitur tipis jauh dari
origin bertahan (fitur < ~1e-8 × diagonal tetap ter-snap).
GLB: morph TANGENT delta, fov via KHR_animation_pointer
(`/cameras/0/perspective/yfov`, extras lama dipertahankan),
skin+parenting mode wrapper untuk satu objek ber-skin
(induk/anak/transform sendiri; multi-objek ber-skin berbagi
skin tetap mode lama). Status matriks tidak berubah
(50 yes / 12 partial / 0 no / 3 skip): baris terkait tetap
partial karena batas di atas, catatannya diperbarui.

## Perbaikan kekurangan 4

UV per-corner (`Mesh.face_uvs`, fallback per-vertex tersinkron;
render/export/import menghormati seam), FBX binary penuh
(tekstur/skinning/blendshape/easing, teruji Blender), GLB skin
multi-objek, path tracer MIS + caustics 2 pantulan, fluid
FLIP/PIC MAC grid PCG, cloth thickness collision saat sim,
sculpt dyntopo lokal, bundle distorsi k1/k2 + Huber, TTF
GSUB/GPOS, grease onion/tween, sequencer wipe/slide/speedramp,
compositor chromakey/lensdistortion, boolean exact i128,
USDA references/variant (USDC dianalisis tidak feasible:
usdc-analysis.md), viewport headless .sculpt/turntable/panel
status + drag state machine. 192 tes inti + 32 viewport lulus;
matriks 51 yes/11 partial/0 no/3 skip.

## Fondasi full-stack: GUI desktop (crate sculpta-gui)

Keputusan Black: GUI gaya sendiri yang lebih gampang, target
full-stack menyamai Blender (roadmap: replica/fullstack-roadmap.md).
Crate `sculpta-gui` (egui/eframe backend wgpu, di luar
default-members): `state.rs` logika murni tanpa egui — daftar
baris DSL + replay `run_script` tiap aksi, rollback bila gagal,
coalescing slider, undo/redo langkah, timeline evaluate,
konsol; `app.rs` layout Bahasa Indonesia (toolbar, panel
objek, viewport raster CPU inti sebagai tekstur + picking/
orbit/gizmo dari sculpta-viewport, panel properti, tab mode,
timeline+konsol+log); `headless.rs` screenshot UI egui asli
via egui-wgpu ke tekstur wgpu (SwiftShader) untuk bukti tanpa
display. Inti tetap std; GUI tidak punya kemampuan di luar DSL.
Belum: jendela teruji di display sungguhan, edit mode, node
editor visual, sculpt brush mouse, backend/web/plugin.
