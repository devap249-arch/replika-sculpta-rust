# sculpta-viewport

Viewport GUI **opsional** untuk replika Sculpta: jendela interaktif
(winit) + render GPU (wgpu). Mesh segitiga berwarna per-vertex, depth
buffer, shading Lambert sederhana, kamera orbit, gizmo sumbu,
seleksi objek klik (ray picking), wireframe, dan alat headless:
render berkas `.sculpt` ke PNG dan turntable orbit (PNG sequence +
GIF/MP4) tanpa jendela, lengkap dengan panel teks status.

Crate ini sengaja **di luar `default-members`** workspace, jadi
`cargo test` / `cargo build` biasa hanya membangun `sculpta-core` +
`sculpta-cli` dan tidak menarik dependensi GUI/GPU. Bangun/jalankan
eksplisit:

```bash
cargo run -p sculpta-viewport                          # demo scene contoh
cargo run -p sculpta-viewport -- examples/tahap3-render.sculpt   # jendela scene itu
cargo check -p sculpta-viewport --all-targets
cargo test -p sculpta-viewport
```

## Headless: render `.sculpt` ke PNG + turntable

```bash
# Satu gambar GPU dari berkas scene (kamera/lampu/latar dari DSL):
cargo run -p sculpta-viewport -- examples/tahap3-render.sculpt \
  --screenshot out/perbaikan4-viewport.png [--width 960 --height 720]

# Turntable orbit 360 derajat: PNG sequence + GIF + MP4 (ffmpeg):
cargo run -p sculpta-viewport -- examples/tahap3-render.sculpt \
  --turntable out/putar [--frames 24] [--fps 12] [--gif] [--mp4] \
  [--width 640 --height 480]
# -> out/putar-0001.png .. out/putar-0024.png, out/putar.gif, out/putar.mp4
```

Opsi lain: `--no-overlay` (tanpa panel teks status), `--no-gizmo`,
`--frame-camera` (abaikan kamera DSL, bingkai mesh otomatis).
Tanpa berkas scene, scene demo bawaan yang dipakai.

Memuat script: perintah berefek samping di dalam `.sculpt`
(`render`, `renderanim`, `exportusd`, `exportfbx`, `grease
render/anim`, `seq render`, `comp output`) **dilewati dan
dilaporkan**, bukan dijalankan — membuka scene tidak ikut
menjalankan render CPU/export/ffmpeg script-nya. Perintah lain
dijalankan sculpta-core apa adanya (`import` membaca berkas
relatif terhadap direktori kerja).

Kamera DSL menjadi kamera orbit awal (target/jarak/yaw/pitch/fov);
lampu pertama (sun didahulukan, lalu spot, lalu point) menjadi arah
cahaya Lambert. Panel status di pojok kiri atas (font bitmap 5x7
tulisan sendiri di `src/font.rs`, digambar CPU-side ke hasil
readback) menampilkan nama scene, jumlah objek/vertex/segitiga,
kamera, lampu, dan nomor frame turntable.

Render offscreen (tekstur wgpu + readback + encoder PNG internal
tanpa dependensi baru; PNG tidak terkompresi jadi berkasnya besar).
Adapter **software/CPU didahulukan** (llvmpipe, SwiftShader, WARP)
supaya jalan di VM/headless; bila tidak ada adapter sama sekali,
error-nya merinci hasil enumerasi, bukan panic. GIF/MP4 dibuat
ffmpeg (`SCULPTA_FFMPEG` untuk path lain); bila ffmpeg tidak ada
atau gagal, PNG sequence tetap dihasilkan dan kegagalannya
dilaporkan sebagai peringatan.

Bukti di VM pengembangan (31 Des 2026): tanpa driver software,
enumerasi adapter kosong → error jelas. Dengan ICD SwiftShader yang
sudah ada di mesin diarahkan lewat `VK_ICD_FILENAMES`, render
berhasil: adapter `SwiftShader Device (Subzero)`, backend Vulkan,
tipe Cpu — hasilnya [screenshot-headless.png](screenshot-headless.png)
(800x600, scene demo + gizmo sumbu terlihat).

```bash
VK_ICD_FILENAMES=/path/ke/vk_swiftshader_icd.json \
  cargo run -p sculpta-viewport -- examples/tahap3-render.sculpt \
  --screenshot out/perbaikan4-viewport.png
```

Di Linux tanpa GPU, alternatifnya pasang `mesa-vulkan-drivers`
(llvmpipe). API: `load_scene_file(path)`,
`render_scene_headless(&scene, nama, path, &HeadlessOptions)`,
`render_turntable(&scene, nama, prefix, frames, fps, w, h,
overlay, gif, mp4)`, plus kompatibilitas lama
`render_screenshot(mesh, clear, path, w, h)` dan
`render_scene_screenshot(&scene, path, w, h)`.

## Kontrol

| Input | Aksi |
|---|---|
| Drag kiri | Orbit kamera |
| Roda mouse | Zoom |
| Drag kanan/tengah, atau Shift+drag kiri | Pan |
| Panah / `W` `A` `S` `D` | Orbit keyboard |
| `+` / `-` | Zoom masuk/keluar |
| Klik kiri (tanpa drag) | Pilih objek (ray picking); klik kosong = bersihkan |
| `F` | Toggle wireframe (butuh `POLYGON_MODE_LINE`; bila adapter tidak mendukung, pesan di stderr) |
| `G` | Toggle gizmo sumbu |
| `R` | Reset kamera |
| `Esc` / `Q` | Keluar |

Objek terpilih di-highlight oranye, namanya tampil di judul jendela
dan stdout, gizmo berpindah ke titik klik. Gizmo: sumbu X merah,
Y hijau, Z biru dengan mata panah, di pusat mesh (atau titik
seleksi). Sumbu mengikuti sculpta-core: **Z ke atas**.

Logika murni terpisah dari GPU/winit dan teruji unit test:
`src/drag.rs` (state machine drag orbit/pan/klik/wheel — handler
winit hanya menerjemahkan event ke sini), `src/picking.rs` (sinar
kamera + Möller–Trumbore + rentang objek), `src/input.rs`
(pemetaan tombol → aksi → kamera/status), `src/font.rs` (font
bitmap + panel status), `src/headless.rs` (muat script aman,
kamera/lampu dari scene, turntable), `src/gizmo.rs` (vertex garis
sumbu), `src/png.rs` (encoder PNG).

## API

```rust
// Dari Scene sculpta-core (objek visible; warna vertex > face > objek,
// latar dari scene.background; rentang segitiga per objek terisi
// untuk picking):
sculpta_viewport::run_scene(&scene)?;

// Dari mesh mentah (colors boleh kosong = abu seragam):
sculpta_viewport::run_viewport(vertices, indices, colors)?;

// Konversi tanpa membuka jendela:
let mesh = sculpta_viewport::mesh_from_scene(&scene);

// Picking murni:
let hit = sculpta_viewport::pick_pixel(&mesh, &camera, x, y, w, h);
```

`run_*` memblokir sampai jendela ditutup dan mengembalikan
`Result<(), ViewportError>` (mesh tidak valid, tidak ada display,
tidak ada adapter GPU, dst. — bukan panic).

## Keterbatasan

- Jendela interaktif butuh display + GPU/driver yang didukung wgpu
  (Vulkan/Metal/DX12/WebGPU). Di VM/headless pakai mode screenshot;
  GUI-nya sendiri belum terverifikasi visual di VM tanpa display.
- Satu mesh gabungan statis: seleksi hanya highlight + nama (belum
  editing/transform gizmo seret), belum tekstur/PBR, bayangan, atau
  animasi — itu tetap wilayah render CPU sculpta-core. Normal
  dihitung halus per-vertex. Headless pun begitu: dari scene hanya
  geometri+warna, kamera, arah lampu pertama, dan latar yang
  diambil; material PBR/tekstur/emisi tidak ikut.
- Wireframe bergantung fitur native `POLYGON_MODE_LINE` (tidak ada
  di WebGPU/GLES); gizmo berupa garis 1 piksel.
- Warna ditampilkan apa adanya (half-Lambert), tanpa tone mapping.
  PNG screenshot tanpa kompresi (blok DEFLATE stored).
