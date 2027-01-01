# Replika Sculpta + fitur Blender — full Rust

Target akhir (keputusan Black: "clon semuanya"): semua fitur Sculpta
(tool modeling 3D berbasis teks untuk AI) + Blender, dibangun bertahap,
100% Rust, clean-room (kode ditulis dari nol, tidak menyalin
Sculpta/Blender).

Status: **SEMUA 6 TAHAP + 4 PUTARAN PERBAIKAN + GUI SELESAI** (228 tes inti+CLI + 32 viewport + 18 GUI lulus, tanpa warning). Matriks fitur: 56 yes, 17 partial, 0 no, 3 skip dari 76 baris — detail `replica/features.csv`. Export FBX/GLB/OBJ/USDA terverifikasi terbaca Blender 4.5.17; render GPU headless terbukti. Target berikutnya: full-stack menyamai Blender (`replica/fullstack-roadmap.md`). Agent AI: baca `AGENTS.md` dulu. Perbaikan laporan uji eksternal 2026-12-31: GLB COLOR_0 import/export, batas anti-OOM (2 jt vertex/face per objek, 8 jt per scene), validasi angka (negatif/nan/inf/exposure/resolusi ditolak dengan nomor baris), noise shader 3D, bump & pantulan diperkuat, denoise default AOV.
Roadmap lengkap di `replica/architecture.md`, matriks fitur di
`replica/features.csv`, recon di `replica/recon.md`.

## Cara menjalankan

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cd replika-sculpta-rust
cargo test --release
cargo build --release
./target/release/sculpta run examples/tahap6-node.sculpt
./target/release/sculpta run examples/tahap5-simulasi.sculpt
./target/release/sculpta run examples/tahap4-animasi.sculpt --out out/tahap4-animasi.glb
./target/release/sculpta run examples/tahap3-render.sculpt
./target/release/sculpta run examples/tahap2-modeling.sculpt --out out/tahap2-modeling.glb
./target/release/sculpta run examples/perbaikan.sculpt
./target/release/sculpta run examples/perbaikan-mp4.sculpt
./target/release/sculpta run examples/meja.sculpt --out out/meja.glb
./target/release/sculpta run examples/import-obj.sculpt
```

Export mendukung `.obj` (+`.mtl`, termasuk UV + PBR Pr/Pm/Ke), `.stl`
(binary), `.glb` (termasuk TEXCOORD_0 + metallicRoughness + emisi).
Import mendukung `.obj`, `.stl` (binary & ASCII), `.glb` (termasuk
material PBR), `.usda` (USD teks), `.fbx` (ASCII subset).
Export CLI `--out` juga mendukung `.usda` dan `.fbx`.
Contoh tahap 6 menghasilkan `out/tahap6-comp.png` (kota geometry
nodes + bola shader fresnel + glare/vignette/grease compositor),
`out/tahap6-grease.gif`/`.mp4`, `out/tahap6-seq.mp4` (sequencer
crossfade + teks), `out/tahap6-scene.usda`, `out/tahap6-scene.fbx`. Contoh tahap 3 menghasilkan `out/tahap3-raster.png`
(960x720) dan `out/tahap3-pathtrace.png` (640x480, 48 sampel;
path tracer CPU di VM ini ~1-2 menit, raster <1 detik). Contoh
tahap 4 menghasilkan 60 frame PNG `out/tahap4-frame-NNNN.png` +
GIF animasi `out/tahap4-kamera-bergerak.gif` (640x480, 24 fps,
kamera orbit 360 derajat + zoom) dan GLB beranimasi. Contoh
perbaikan: `out/perbaikan-raster.png` (subdivision Catmull-Clark,
bevel busur, bola emas env map, teks stroke),
`out/perbaikan-pathtrace-noise.png` vs `out/perbaikan-denoise.png`
(12 sampel, sebelum/sesudah denoiser), dan MP4 kamera bergerak
`out/tahap4-kamera-bergerak.mp4` (H.264 via FFmpeg eksternal).
Contoh tahap 5 menghasilkan 72 frame PNG `out/tahap5-frame-NNNN.png` +
GIF `out/tahap5-simulasi.gif` + MP4 `out/tahap5-simulasi.mp4`
(bola memantul, kain tertiup angin, soft body, partikel, fluid SPH,
patung sculpt+remesh; kamera orbit).

## Bahasa perintah (.sculpt)

Tahap 1:
```
box      <nama> <w> <d> <h>          [at x y z]
cylinder <nama> <r> <h> [segmen]     [at x y z]
sphere   <nama> <r> [segmen] [ring]  [at x y z]
cone     <nama> <r> <h> [segmen]     [at x y z]
plane    <nama> <w> <d>              [at x y z]
torus    <nama> <R> <r> [seg] [sisi] [at x y z]
move / rotate (derajat) / scale / color <nama> <x> <y> <z>
duplicate <sumber> <nama-baru>
union|difference|intersect <hasil> <a> <b>
delete <nama>        check [nama]
```

Tahap 2 (modeling):
```
extrude  <nama> <jarak> [x|y|z|face 0,1,2|group <nama>]
inset    <nama> <amount> [x|y|z|face 0,1,2|group <nama>]
bevel    <nama> <width> [segments]  1=chamfer, >=2 profil busur sejati
subdivide <nama> [levels]           manual/linear, bentuk tetap
subdivision <nama> [levels] [cc|loop]  halus (default Catmull-Clark)
loopcut  <nama> <x|y|z> <posisi>    belah bidang tegak lurus sumbu
knife    <nama> <nx> <ny> <nz> <px> <py> <pz>
mirror   <nama> <x|y|z> [posisi]
array    <nama> <count> <dx> <dy> <dz>
solidify <nama> <ketebalan>
screw    <nama> <sudut> <steps> <naik>   putar profil keliling sumbu Z
displace <nama> <amplitudo> <frekuensi>
curve    <nama> x1 y1 z1 x2 y2 z2 x3 y3 z3 x4 y4 z4 [seg] [radius] [sisi]
text     <nama> <tinggi> <tebal> <teks...>   font piksel A-Z 0-9
textstroke <nama> <tinggi> <tebal> <teks...> font garis halus
import   <nama> <path.obj|.stl|.glb>
uv       <nama> box|planar [skala]
undo | redo
distance <a> <b>     angle <a> <b> <c>
snap <nama> <grid>   grid <ukuran|off>   unit mm|cm|m|<faktor>
collection <objek> <koleksi>   hide|show <nama>   list
```

Tahap 3 (material & render):
```
camera <x> <y> <z> [look x y z] [fov derajat]
       [focus jarak] [aperture radius|fstop N]   depth of field
light point <x> <y> <z> [color r g b] [energy e]
light sun <dx> <dy> <dz> [color r g b] [energy e]   arah cahaya berjalan
light spot <x> <y> <z> [dir dx dy dz] [angle derajat] [color r g b] [energy e]
light clear                 background <r> <g> <b>
material <nama> [roughness v] [metallic v] [emission r g b] [color r g b]
         [sss v] [ssscolor r g b] [sssradius r g b] [sssscale v]
         [unlit on|off] [billboard on|off] [alphacutoff v]
texture <nama> checker|noise|none [skala] [r g b]
texture <nama> image <path.ppm|png> [skala]  PNG ber-alpha = transparan
sprite <nama> <path.png> [lebar tinggi] [at x y z] [unlit] [billboard]
unlit <nama> on|off   billboard <nama> on|off
fog <r> <g> <b> [start jarak] [end jarak]    kabut jarak; fog off
subtitle <path.srt> [font <path.ttf>] [size px]
paint <nama> face|vertex all|top|bottom|side <r> <g> <b>
uvtransform <nama> [scale su sv] [offset ou ov] [rotate derajat]
uvcheck <nama>
render <path.png> [raster|pathtrace] [lebar tinggi] [samples n]
       [aa n] [shadow on|off] [ao on|off] [exposure e] [smooth|flat]
       [denoise [kekuatan]] [shadow-size n] [ao-radius r]
```
Render raster: z-buffer, shading PBR GGX per piksel, shadow map PCF
(point = cube 6 sisi), SSAO, supersampling AA, PNG ditulis encoder
sendiri (deflate fixed-Huffman). Path tracer: Monte Carlo BVH,
next-event estimation ke lampu, pantulan diffuse+GGX, multi-thread,
deterministik per seed. Tanpa lampu di script, render memakai satu
sun bawaan. **Blur kedalaman (DOF)**: `focus` = jarak fokus (0 =
otomatis ke target), `aperture` = radius bukaan lensa satuan
dunia (0 = pinhole semua tajam), `fstop N` = aperture 0.5/N.
Path tracer menyample lensa tipis (thin-lens, bokeh alami);
raster memakai DOF pasca-proses dari depth pass (radius
circle-of-confusion, dibatasi 18 piksel). **SSS (subsurface
scattering)**: `sss` kekuatan 0..1, `ssscolor` warna hamburan,
`sssradius` radius per kanal RGB, `sssscale` skala satuan dunia
(mean free path = radius x scale). Path tracer: random walk di
dalam material + translucency ketebalan untuk cahaya belakang;
raster: translucency ketebalan + wrap terminator. Bukan BSSRDF
penuh — lihat keterbatasan di `crates/sculpta-core/src/dof_sss.rs`.
Contoh: `examples/demo-dof.sculpt`, `examples/demo-sss.sculpt`
(hasil `out/demo-dof-*.png`, `out/demo-sss-*.png`). GUI: slider
SSS per objek + slider Bukaan kamera di panel properti.

**Karakter 2D di adegan 3D** (`crates/sculpta-core/src/karakter2d.rs`,
contoh `examples/karakter2d.sculpt` -> `out/karakter2d.mp4`;
PNG karakternya tidak ikut di repo, buat dulu dari root repo
dengan `python3 tools-buat-karakter.py` — butuh Pillow):
`sprite` = bidang tegak bertekstur PNG alpha (bagian transparan
tembus di raster + path tracer, bayangan mengikuti bentuk alpha
di shadow map dan shadow ray; cutout `alphacutoff`, bukan blend
semi-transparan). `unlit` = warna hasil render persis warna
gambar asli apa pun lampunya (inverse tonemap). `billboard` =
selalu menghadap kamera secara silindris (sumbu Z tegak, tidak
gepeng saat kamera bergerak menyamping). Ganti ekspresi:
`keyframe <obj> <frame> texture <png>` (semantik step, berlaku
dari frame itu sampai keyframe tekstur berikutnya). `subtitle`
membaca .srt + font TTF (outline hitam + isi putih + kotak
gelap) dan digambar di tiap frame `renderanim` pada waktu
frame/fps. `fog` kabut jarak linear-smoothstep warna/start/end.
`bloom` di `renderanim`/`render` memakai glare compositor yang
sama tanpa olah manual per frame. `cache` (default on) memakai
ulang hasil render frame sebelumnya bila scene terevaluasi tidak
berubah (signature hash kamera/objek/tekstur/lampu/fog; subtitle
dan bloom tetap per frame) — terukur demo 48 frame 360x640:
94,05 dtk cache off -> 22,17 dtk cache on (42/48 frame dipakai
ulang, hasil identik). **Variabel + loop** di .sculpt:
`let jarak = 2.5`, `for i in 0..4` ... `endfor` (eksklusif,
`0..=4` inklusif, `step s`), `repeat 3 as j` ... `endrepeat`,
substitusi `$nama` dan `${i * jarak}` (aritmetika + - * / %);
contoh `examples/demo-loop.sculpt` -> `out/demo-loop.png`.

Tahap 4 (animasi + kamera bergerak):
```
anim [range f0 f1] [fps n] [loop|pingpong|once]
keyframe <objek> <frame> [loc x y z] [rot x y z] [scale x y z] [ease ..]
keyframe camera <frame> [loc x y z] [look x y z] [fov derajat] [ease ..]
keyframe bone <tulang> <frame> [rot x y z] [loc x y z] [ease ..]
ik <tulang-root> <tulang-mid> x y z [frame n] [pole x y z]
keyframe <objek> <frame> shapekey <nama> <nilai> [ease ..]
cameraorbit <f0> <f1> [center x y z] [radius r] [radius2 r] [height h]
            [height2 h] [from derajat] [to derajat] [look x y z] [ease ..]
cameradolly <f0> <f1> <jarak>|to x y z [ease ..]
camerapan <f0> <f1> dx dy dz [ease ..]
camerazoom <f0> <f1> <fov0> <fov1> [ease ..]
fcurve <target>            dump keyframe; fcurve <target> delete|ease ..
parent <anak> <induk|none>
bone <nama> hx hy hz tx ty tz [parent <tulang>]
weight <objek> <tulang> all|top|bottom|left|right|front|back <bobot> [smooth lebar]
shapekey <objek> <nama>    simpan bentuk saat ini; shapekeyvalue <objek> <nama> <v>
evaluate <frame>           log kamera + centroid hasil animasi
keyframe <objek> <frame> texture <path.png>  ganti gambar per frame
texturekey <objek> <frame> <path.png>        bentuk singkatnya
renderanim <prefix> <f0> <f1> [step n] [lebar tinggi] [aa n] [fps n]
           [gif path.gif] [mp4 path.mp4] [shadow on|off] [ao on|off]
           [bloom on|off] [bloom-threshold v] [bloom-strength v]
           [bloom-radius n] [cache on|off]   cache default on
```
Nilai keyframe objek adalah delta dari rest pose: `loc` geser,
`rot` derajat mengelilingi centroid, `scale` faktor mengelilingi
centroid. Easing: linear, ease-in, ease-out, ease-in-out, constant,
atau `bezier x1 y1 x2 y2`. Animasi objek ikut export GLB (dibake
per frame, easing ikut; GLB juga memuat node parenting bersarang,
kamera + animasinya, morph target shape key + weights, dan
skinning joints/inverse-bind). `renderanim` menulis PNG berurutan
dan, bila diminta, GIF animasi (encoder sendiri) dan/atau MP4
H.264 yuv420p yang di-encode **FFmpeg eksternal** dari PNG
sequence (fps mengikuti animasi; env `SCULPTA_FFMPEG` mengganti
path binary; bila ffmpeg tidak ditemukan, error jelas dan
PNG/GIF tetap dihasilkan).

Setiap langkah diaudit: vertex/face, volume, bbox, lubang (edge
terbuka), manifold tertutup ya/tidak. Langkah yang membuat objek
yang tadinya manifold tertutup menjadi rusak **di-rollback** dan
dilaporkan sebagai error. `undo`/`redo` menyimpan riwayat scene
(maks 100 langkah).

## API library (Rust)

Crate `sculpta-core` bisa dipakai crate lain:

```rust
use sculpta_core::{run_script, audit, ops, prim, import, export, render, anim};
let r = run_script("box kotak 2 2 2\nbevel kotak 0.2\n").unwrap();
assert!(audit(&r.scene.objects[0].mesh).is_closed_manifold());
```

Modul: `mesh` (Mesh/Object/Scene/Camera/Light/audit), `prim`
(primitif), `ops` (operasi modeling tahap 2 + UV editor/paint),
`csg` (boolean), `export` (OBJ/STL/GLB), `import` (OBJ/STL/GLB),
`render` (raster, path tracer, OrbitCamera, trait Renderer, PNG),
`anim` (keyframe/easing, kamera bergerak, rigging+skinning,
shape keys, parenting, GIF), `dsl` (bahasa perintah).
Dokumentasi lengkap: `cargo doc --open -p sculpta-core`.

## Struktur

- `crates/sculpta-core` — mesh+named faces+UV+cat warna, primitif,
  operasi modeling, CSG boolean, audit manifold, import/export,
  render raster+path tracer, parser DSL. Tanpa dependensi eksternal.
- `crates/sculpta-cli` — binary `sculpta`.
- `examples/` — script contoh; `out/` — hasil export contoh.

Tahap 5 (sculpt + simulasi; hasil di-bake ke keyframe/shape key):
```
sculpt <obj> draw|clay|smooth|flatten|inflate|pinch|grab at x y z
       [radius r] [strength s] [dir x y z] [repeat n]
remesh <obj> [voxel] <ukuran>
rigidbody <obj...> frames f0 f1 [gravity g] [floor z] [bounce e]
       [friction f] [vel <obj> vx vy vz]
cloth <nama> <w> <h> <nx> <ny> at x y z [pin top|corners|none]
       [horizontal] [frames f0 f1] [gravity g] [wind x y z]
       [floor z] [sphere x y z r] [damping d]
softbody <obj> [frames f0 f1] [gravity g] [floor z] [bounce e]
       [stiffness k] [pressure p]
particles <nama> count n at x y z [vel x y z] [spread s] [gravity g]
       [life detik] [size r] [frames f0 f1] [floor z] [bounce e]
       [emit span-frame] [seed n]
fluid <nama> count n at x y z [size sx sy sz] [frames f0 f1]
       [gravity g] [floor z] [bounds bx by] [viscosity v]
       [particle-size r] [seed n]
```
Sculpt hanya menggerakkan vertex yang ada — subdivide dulu supaya
mesh rapat. Simulasi skala kecil-menengah: rigid body memakai bola
pembatas (tanpa rotasi tumbukan), cloth Verlet tanpa self-collision,
fluid SPH ratusan partikel dirender bola kecil (bukan permukaan
halus). Semua hasil bake bisa di-`renderanim` GIF/MP4.

Tahap 6 (node graph, sequencer, grease, tracking, USD/FBX):
```
shader <obj> node <id> principled|diffuse|glossy|emission|color
       [color r g b] [roughness v] [metallic v] [strength v]
shader <obj> node <id> mix <a> <b> [fac v] [facnode <id>]
shader <obj> node <id> fresnel [ior v]
shader <obj> node <id> noise|checker [scale v] [color..] [color2..]
shader <obj> node <id> ramp <input> [color..] [color2..]
shader <obj> node <id> bump <input> [strength v] [scale v]
shader <obj> output <id> | clear | list
geonodes <hasil> node <id> input <objek>
geonodes <hasil> node <id> distribute <input> [count n] [seed n]
geonodes <hasil> node <id> grid <nx> <ny> [spacing v] [z v]
geonodes <hasil> node <id> instance <titik> <objek> [scale v] [random v]
geonodes <hasil> node <id> transform <input> [move..] [rotate..] [scale..]
geonodes <hasil> node <id> join <a> <b>
geonodes <hasil> node <id> boolean <a> <b> union|difference|intersect
geonodes <hasil> node <id> extrude <input> [dist v]
geonodes <hasil> output <id>
comp node <id> render [pathtrace] [width w] [height h] [samples n]
comp node <id> grease [width w] [height h] [frame n]
comp node <id> blur|glare|colorbalance|vignette <input> [opsi]
comp node <id> alphaover <bg> <fg> [opacity v]
comp output <id> <path.png>
grease stroke [frame n] [color r g b] [width w] [fill] points x y ..
grease render <path.png> [width w] [height h] [frame n] [over]
grease anim <prefix> <f0> <f1> [gif path] [mp4 path] [over]
seq clip <path> [trim s] [duration s]
seq text <kata..> ; seq crossfade <detik> ; seq clear
seq render <out.mp4> [fps n] [width w] [height h]
trackpoint <nama> <x> <y>
track <prefix> <f0> <f1> [ext png|ppm] [template r] [search r] [apply]
exportusd <path.usda> ; exportfbx <path.fbx>
```
Node graph semuanya versi teks (bukan editor GUI). Shader
dievaluasi sebagai permukaan PBR di raster + path tracer.
Sequencer + MP4 grease memakai FFmpeg eksternal. Motion tracking
template matching skala kecil + estimasi gerak kamera 2D.
USD = USDA teks; FBX = ASCII subset (binary proprietary ditolak).

## Ringkasan akhir proyek (6 tahap)

48 fitur yes, 13 partial, 1 no, 3 skip (65 baris matriks).
Partial terutama: teks 3D bukan TTF, UV editor/painting/F-curve
versi teks, path tracer tanpa volumetrik/caustics, viewport GUI
baru fondasi OrbitCamera, cloth/soft/fluid skala kecil, tekstur
gambar PPM saja, animasi GLB terbatas, motion tracking 2D,
FBX ASCII subset. Satu-satunya "no": render GPU wgpu (tidak ada
GPU di VM asisten + wgpu dependensi eksternal; fondasi trait
Renderer ada, `GpuRenderer` menolak jujur). Skip clean-room:
kode/aset/logo asli, kompatibilitas .blend byte-identik, add-on
pihak ketiga. Viewport GUI + GPU belum teruji karena VM asisten
tanpa display/GPU — pembuktiannya di komputer pengguna.

## Keterbatasan jujur (setelah perbaikan tahap 1-4)

- Bevel busur: eksak di edge prismatik/reguler, pendekatan dekat di
  vertex tak beraturan; mesh harus tertutup; width harus muat di
  face terkecil. Inset seleksi face menyusut ke centroid batas,
  bukan offset edge sejati.
- Subdivision Catmull-Clark sejati (quad direkonstruksi dari
  segitiga koplanar): kubus menyusut sesuai aturan CC standar
  (sudut valensi-3 tertarik; volume level 2 kubus sisi 2 = 2,801).
  Itu sifat CC, bukan bug; opsi `loop` mempertahankan skema lama.
- Teks 3D: font piksel (`text`) dan font garis single-stroke
  (`textstroke`, segmen saling menembus tanpa boolean union),
  bukan font TTF/OTF.
- Kurva Bezier: satu segmen kubik, penampang lingkaran.
  Displace gelombang sinus.
- Tekstur gambar: PPM saja (P6/P3, maxval 255, tanpa konversi
  sRGB-linear); decoder PNG belum (std saja).
- Render raster: env map prosedural generik (bukan HDRI);
  SSAO screen-space kasar. Path tracer: denoiser image-space
  a-trous (tekstur halus bisa ikut terhalus, hasil agak lunak),
  belum volumetrik/caustics khusus; CPU saja.
- Viewport GUI interaktif belum ada (VM tanpa display) — fondasi
  OrbitCamera + turntable headless. Render GPU wgpu belum ada
  (tidak ada GPU; wgpu = dependensi eksternal) — `GpuRenderer`
  menolak dengan pesan jelas.
- UV editor & texture painting versi teks/region, bukan brush GUI.
- Animasi: keyframe delta dari rest pose; F-curve versi teks;
  IK dua tulang saja (leluhur root dianggap tidak berpose);
  bobot skinning per region. GIF maks 256 warna. MP4 butuh
  FFmpeg eksternal terpasang. GLB: fov kamera tidak teranimasi
  (glTF tidak punya channel-nya), morph hanya POSITION,
  objek ber-skin + parenting/transform terbatas, maks 4 pengaruh
  tulang per vertex. Sculpt tanpa dyntopo (mesh harus rapat dulu); simulasi skala
  kecil (rigid bola pembatas, cloth tanpa self-collision, fluid
  SPH ratusan partikel bola kecil).
- Boolean CSG koplanar sudah jauh lebih tahan (15 tes kasus),
  tapi CSG BSP tetap bukan robust-exact; audit + rollback tetap
  pengaman terakhir.
- GLB/OBJ hasil export belum diuji dibuka di Blender sungguhan;
  format divalidasi struktural + roundtrip import sendiri.
- Tahap 6: node graph teks bukan GUI; alpha compositor dari
  render = aproksimasi beda-latar; sequencer tanpa audio;
  grease tanpa layer/brush pressure; tracking tanpa bundle
  adjustment 3D; USD tanpa USDC/animasi; FBX ASCII subset
  tanpa animasi/tulang.

## Perbaikan kekurangan 2 (setelah 6 tahap)

50 fitur yes, 12 partial, 0 no, 3 skip (65 baris). Tes inti
143 lulus + 4 tes crate viewport opsional.

- **Viewport GUI + render GPU (opsional)**: crate terpisah
  `crates/sculpta-viewport` (wgpu + winit, satu-satunya
  dependensi eksternal; inti tetap std saja dan
  `default-members` tidak menariknya). Jendela orbit/pan/zoom,
  mesh berwarna + depth. Compile terverifikasi; runtime
  display/GPU belum teruji di VM asisten — jalankan
  `cargo run -p sculpta-viewport` di komputer pengguna.
- **PNG decoder sendiri** (inflate stored/fixed/dynamic,
  unfilter, Adam7, palet/tRNS, 16-bit) untuk
  `texture <obj> image <file.png>` dan tracking; **teks TTF
  asli** `textttf <nama> <font.ttf> <tinggi> <tebal> <teks>`
  (cmap 4/12, glyf sederhana+komposit, extrude manifold;
  tanpa shaping/kerning, CFF/OTF ditolak).
- **Volumetrik homogen** `volume <densitas> [color..] [min..]
  [max..]`: atenuasi + inscatter di raster & path tracer.
  **Caustics kasar**: photon 1 pantulan specular, gather
  radius tetap. Belum heterogen/MIS.
- **Self-collision cloth/soft** (spatial hash, default aktif;
  `no-self-collision`, `self-collision <jarak>`) dan
  **fluid permukaan halus** `fluid ... surface` (marching
  tetrahedra dari medan partikel, bake shape key).
- **Motion tracking 3D PnP**: `pnp_point x y z u v` +
  `pnp_solve <focal> <cx> <cy> [apply]` (Gauss-Newton, rms px;
  bukan bundle adjustment).
- **USD animasi** timeSamples translate + focalLength
  (USDC biner belum). **FBX** ASCII + animasi loc/kamera dan
  `exportfbx <path> binary` (7400 subset tulis+parser;
  bukan kompatibilitas penuh Autodesk, array zlib belum).
- **Sequencer audio** `seq audio <path> [fadein s]
  [fadeout s] [volume v]` via FFmpeg. **Grease layer +
  pressure** (`layer n`, `pressure p..`, `grease layer n
  hide|show`). **Alpha sejati** render (`render ... alpha`
  = PNG RGBA dari coverage hit; compositor memakainya).
- **GLB**: morph NORMAL delta + track fov di
  `extras.sculpta_fov_track` (glTF tanpa channel yfov;
  morph TANGENT belum). **Paintbrush UV** + `fcurve insert`.

Contoh: `examples/perbaikan2.sculpt`,
`examples/perbaikan2-fluid.sculpt`; hasil di
`out/perbaikan2-*.png/mp4/usda/fbx`.

## Perbaikan kekurangan 3 (inti)

Matriks tetap 50 fitur yes, 12 partial, 0 no, 3 skip (65 baris);
catatan baris terkait diperbarui. Tes inti 158 lulus
(14 baru di `tests/perbaikan3.rs`) + doctest, tanpa warning,
`cargo doc` bersih.

- **Path tracer**: volumetrik heterogen
  `volume <densitas> ... noise <skala> <amp>` (value noise 3D
  deterministik, integral transmittance; amp 0 = homogen
  eksak), denoise berbasis AOV albedo+normal
  `render ... pathtrace denoise-aov [kekuatan]`, caustics
  photon 24.000/lampu (atur `render ... caustics <n>`) dengan
  radius kernel adaptif grid densitas. Tetap CPU, tanpa MIS,
  denoise bukan OIDN/ML.
- **Ketebalan cloth/soft**: `thicken <obj> <tebal>` solidify
  hasil bake jadi manifold tertutup (basis+frame shape key dan
  bobot skinning ikut); iterasi self-collision `sciter <n>`
  pada `cloth`/`softbody`.
- **Fluid skala besar**: `fluid ... fast` spatial-hash sampai
  12.000 partikel (tes 9.000), permukaan
  `surface smooth <n> cell <x>` smoothing medan. SPH sederhana,
  bukan FLIP.
- **UV/paint/fcurve/shader**: `uvpack <obj> [margin]` island
  shelf-pack 0..1, `paint3d <obj> x y z <radius> r g b
  [strength]` titik permukaan 3D, `fcurve <src> copy <dst>
  [kanal] [offset n]` + `fcurve <target> mirror <f0> <f1>
  [kanal]`, `shadergroup save|apply|list` memakai ulang graph.
- **Bundle adjustment**: `bundle_point/cam/obs` +
  `bundle_solve <focal> <cx> <cy> [rounds n] [apply]`, optimasi
  bergantian pose kamera + titik 3D, log rms sebelum -> sesudah
  (contoh: 12,864px -> 0,019px). Kamera pertama jangkar,
  intrinsik tetap, tanpa distorsi/robust loss.
- **GLB**: morph TANGENT delta, fov `KHR_animation_pointer`
  (`/cameras/0/perspective/yfov`, extras lama dipertahankan),
  skin+parenting mode wrapper satu objek ber-skin
  (induk/anak/transform sendiri; multi-objek ber-skin berbagi
  skin tetap mode lama).
- **TTF**: `textttfkern <nama> <font.ttf> <tinggi> <tebal>
  <teks>` kerning tabel `kern` + ligature fi/fl/ff/ffi/ffl via
  codepoint U+FB00–FB04 bila cmap mendukung (GSUB tidak
  diparse).
- **USD**: `exportusd <path.usda>` animasi lengkap
  timeSamples material (diffuse/roughness/metallic/emissive,
  keyframe `color|emission|roughness|metallic`) + transform
  objek + kamera focalLength/translate/rotate. USDC biner
  belum — path `.usdc` ditolak dengan pesan jelas.
- **Boolean fitur tipis**: operan dipusatkan ke origin sebelum
  CSG; dinding sisa 1e-7 jauh dari origin (x=1e6) bertahan
  manifold. Fitur < ~1e-8 × diagonal bbox tetap ter-snap
  (hasil tetap manifold/kosong).

Contoh: `examples/perbaikan3.sculpt`; hasil
`out/perbaikan3-volume-noise.png`,
`out/perbaikan3-denoise-aov.png`,
`out/perbaikan3-fluid-besar.mp4` (+ frame PNG),
`out/perbaikan3-scene.usda`.

## Perbaikan kekurangan 4

Matriks kini **56 fitur yes, 17 partial, 0 no, 3 skip** (76
baris). Tes inti **192 lulus** (33 baru: render 9, io 8, sim 6,
misc 8, dsl 2) + viewport **32 lulus**, tanpa warning,
`cargo doc` bersih. Contoh: `examples/perbaikan4.sculpt`,
hasil `out/perbaikan4-*`.

- **Viewport headless nyata**: `cargo run -p sculpta-viewport --
  <scene.sculpt> --screenshot out.png` / `--turntable <prefix>
  [--frames n] [--gif] [--mp4]`, panel teks status, drag orbit
  state machine teruji unit. Perintah berefek samping di script
  dilewati+terlaporkan. Jendela interaktif tetap belum teruji
  (VM tanpa display); headless hanya geometri+warna+kamera+
  arah lampu pertama, bukan PBR/tekstur/bayangan.
- **Path tracer MIS + caustics 2 pantulan**:
  `render ... pathtrace mis on|off caustics <n>
  caustic-bounces <n>`. MIS power heuristic NEE vs BRDF untuk
  emisi area (lampu delta bobot 1, tidak double-count);
  photon specular->specular->diffuse dan
  specular->diffuse->specular->diffuse.
- **Fluid FLIP/PIC**: `fluid ... flip|pic [flip-cell x]
  [flip-ratio r] [surface]` — MAC grid, Poisson PCG,
  divergensi sesudah proyeksi ~1e-6. Rintangan hanya kotak
  domain.
- **UV per-corner seam**: `uv <obj> box|planar` menulis
  face_uvs (atlas 6 muka), `uvpack` island seam (kubus=6),
  paintbrush per-corner; export/import OBJ/GLB/USDA
  (faceVarying)/FBX dan render menghormati seam.
- **Bundle distorsi+Huber**: `bundle_solve <focal> <cx> <cy>
  distorsi huber <delta> [k1 v] [k2 v] [apply]` — radial
  k1/k2 + IRLS Huber.
- **FBX penuh**: `exportfbx <path> binary` kini tekstur
  tertanam, skinning, blendshape, easing cubic; teruji
  diimpor Blender 4.5.17. GLB skin multi-objek+parenting.
- **TTF shaping**: `textttfshape <nama> <font> <tinggi>
  <tebal> <teks>` GSUB ligature + GPOS kerning asli font.
- **USDC**: tidak feasible dalam sesi (analisis
  `replica/usdc-analysis.md`); USDA references + variant set
  terverifikasi Blender/pxr.
- **Boolean eksak**: `union|difference|intersect <hasil> <a>
  <b> exact` klasifikasi orient3d rasional i128; dinding
  1e-9 bertahan, fallback terlaporkan.
- **Cloth thickness sim**: `cloth ... thickness <t>` offset
  collision selama simulasi.
- **Sequencer/compositor/grease**: `seq transition
  wipeleft|... <detik>`, `seq speed <klip> <faktor>`,
  `seq speedramp <klip> <dari> <ke>`; node comp `chromakey`,
  `lensdistortion`; `grease render ... onion`,
  `grease anim ... tween`.
- **Sculpt dyntopo**: `sculpt ... dyntopo <detail>
  [dyntopo-max n]` subdivisi adaptif lokal, manifold terjaga.

## GUI desktop (fondasi full-stack)

Keputusan Black: GUI **gaya sendiri yang lebih gampang** (bukan
meniru Blender), Bahasa Indonesia, target jangka panjang
full-stack menyamai Blender — roadmap di
`replica/fullstack-roadmap.md`.

```bash
cargo run -p sculpta-gui --release                 # jendela GUI
cargo run -p sculpta-gui --release -- --screenshot out/gui-screenshot.png
```

Layout: toolbar atas (Baru/Buka/Simpan script, Urung/Ulangi,
Export, Render), tab mode Model/Material/Animasi/Render/
Simulasi, panel kiri (tombol tambah primitif besar, daftar
objek, cek mesh), viewport tengah (orbit/pan/zoom, klik pilih
objek, gizmo sumbu XYZ), panel kanan (posisi, putar/skala,
warna, slider kasar/logam, preset material, tombol fitur per
mode), panel bawah (timeline + Putar/Jeda, konsol perintah
teks, log audit). Tema gelap aksen oranye, font besar.

Prinsip: **semua aksi GUI adalah baris DSL** yang tercatat dan
di-replay lewat inti yang sama dengan CLI (`GuiState` menyimpan
daftar langkah; simpan = file `.sculpt`). Konsol perintah tetap
warga kelas satu. Viewport digambar raster CPU inti sebagai
tekstur egui di atas backend wgpu eframe; screenshot headless
merender UI egui yang sama via egui-wgpu (SwiftShader di VM) —
bukti layout, bukan mock. Jendela interaktif belum dibuka di
display sungguhan (VM tanpa display); crate GUI tidak masuk
default-members, inti tetap std tanpa dependensi.
