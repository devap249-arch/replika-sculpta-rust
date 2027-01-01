# AGENTS.md — panduan agent AI memakai repo ini

Repo ini adalah aplikasi modeling 3D berbasis teks (full Rust, clean-room).
Agent AI bisa memakainya tanpa GUI: tulis file `.sculpt`, jalankan CLI,
baca laporan auditnya, ambil hasil export/render.

## Mulai cepat (teruji)

```bash
git clone https://github.com/devap249-arch/replika-sculpta-rust
cd replika-sculpta-rust
cargo build --release
./target/release/sculpta run examples/meja.sculpt --out out/meja.glb
```

Syarat: Rust (cargo). FFmpeg hanya perlu untuk output MP4.
Binary CLI sekitar 2,5 MB, tanpa API key.

## Cara kerja untuk agent

1. Tulis perintah satu per baris di file `.sculpt`, contoh:

   ```
   box kotak 2 2 2
   sphere bola 1 at 0 0 2
   color bola 0.85 0.2 0.2
   check
   ```

2. Jalankan: `./target/release/sculpta run file.sculpt --out out/model.glb`
   Format export dari `--out`: `.glb`, `.obj`, `.stl`, `.usda`, `.fbx`.
3. Baca output audit tiap langkah: vertex, face, volume, bbox,
   lubang (edge terbuka), edge rusak, manifold tertutup YA/TIDAK.
   Langkah yang merusak mesh ditolak otomatis (rollback) — perbaiki
   perintahnya lalu jalankan ulang, jangan paksa.
4. Render dan animasi juga dari perintah teks (kamera, lampu, material,
   `renderanim ... mp4 ...`); daftar perintah lengkap ada di README.md,
   contoh siap jalan di folder `examples/` (14 file `.sculpt`).
   Khusus `examples/karakter2d.sculpt`: PNG karakternya tidak ikut
   di repo — jalankan `python3 tools-buat-karakter.py` dulu dari
   root repo (butuh Pillow) untuk membuat
   `examples/karakter-senyum/kedip/mulut.png`, baru contohnya jalan.

## Status jujur

6 tahap fitur + 4 putaran perbaikan + DOF/SSS + karakter 2D
(alpha/unlit/billboard/keyframe tekstur/subtitle/bloom/fog/
cache/loop) selesai: 228 tes inti+CLI + 32 tes viewport + 18
tes GUI lulus, matriks 56 fitur penuh / 17 sebagian / 0 belum /
3 sengaja tidak di-clone dari 76 fitur (detail `replica/features.csv`).
Export FBX/GLB/OBJ/USDA terverifikasi terbaca Blender 4.5.17.
Kedalaman fitur belum menyamai Blender; target jangka panjangnya
full-stack (backend, web, plugin API) menyusul putaran demi putaran.

GUI desktop (opsional, untuk manusia): `cargo run -p sculpta-gui --release`
