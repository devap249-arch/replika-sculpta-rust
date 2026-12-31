# Recon — Replika Sculpta + fitur Blender (full Rust)

Tanggal: 31 Des 2026. Clean-room: fitur/alur ditiru, kode Sculpta/Blender
TIDAK disalin, repo Sculpta tidak di-clone. Sumber: pengetahuan publik
tentang Blender (dokumentasi/fitur umum) + deskripsi publik Sculpta
(tool modeling 3D berbasis teks untuk AI, tanpa GUI, named faces,
cek lubang/manifold, ditulis Rust).

## Scope (keputusan Black: "clon semuanya")

- Target akhir: semua fitur Sculpta + Blender, dibangun bertahap.
- Platform: CLI/library Rust (headless, untuk AI/agent + manusia via teks).
  GUI viewport = tahap lanjut (wgpu), bukan MVP.
- Pengguna: Black + AI agent (japra) membuat model 3D dari perintah teks,
  hasil diekspor ke Blender/format umum, render berat bisa di Colab GPU.

## Core loop

```
tulis perintah teks -> bangun mesh -> cek manifold/lubang -> export OBJ/STL/GLB
     ^                                                    |
     +------------ perbaiki langkah yang ditolak ----------+
```

## "Screens" (permukaan interaksi, karena tanpa GUI)

| ID | Permukaan | Tujuan | Komponen | State |
|----|-----------|--------|----------|-------|
| S01 | CLI `sculpta run <script>` | jalankan script modeling | parser DSL, laporan per langkah | ok / error baris N |
| S02 | DSL teks (.sculpt) | bahasa perintah | primitif, transform, boolean, material | — |
| S03 | Laporan cek | manifold, volume, bbox | edge audit, lubang | tertutup / berlubang |
| S04 | Export | OBJ/STL/GLB (+MTL) | writer per format | file tertulis |
| S05 | (nanti) Viewport wgpu | preview 3D interaktif | kamera orbit, gizmo | tahap 3 |
| S06 | (nanti) Render | Cycles-like path tracer / raster | material PBR, lampu | tahap 3-4 |

## Flows

```
F01 Buat model dari teks
    S02 tulis script -> S01 run -> S03 cek manifold -> S04 export
    edge: langkah menghasilkan mesh berlubang -> ditolak/dilaporkan, script berhenti
F02 Boolean (potong lubang)
    box + cylinder -> difference -> cek -> export
F03 (nanti) Animasi keyframe -> render frame -> video
F04 (nanti) Sculpt brush -> remesh -> export
```

## Komponen (modul)

Mesh (vertex/face/group bernama), primitif, transform, CSG boolean,
audit manifold, material/warna, exporter OBJ/STL/GLB, parser DSL, CLI.
Nanti: modifier stack, UV unwrap, shader graph, renderer, animasi,
rigging, simulasi, sculpt.

## Data model (inferensi)

```
Object   name, mesh, material(color), transform asal
Mesh     vertices[], faces[] (segitiga), face_group[] -> nama grup (named faces)
Material name, base_color RGB, roughness, metallic (tahap lanjut: node graph)
Scene    objects[], kamera, lampu (tahap render)
evidence: perilaku publik Sculpta (named faces, cek lubang) + konsep Blender
confidence: high untuk MVP, medium untuk tahap lanjut
```

## Yang tidak bisa / tidak di-clone

- Kode, aset, logo, teks dokumentasi Sculpta/Blender (clean-room).
- Add-on pihak ketiga Blender, library material/aset berlisensi.
- Kompatibilitas file .blend penuh (format biner kompleks) — target
  interoperabilitas lewat GLB/OBJ/USD, bukan .blend byte-identik.
- Render farm/Cycles GPU persis — renderer sendiri bertahap.

## Ukuran

XL secara total (Blender = puluhan tahun kerja). Dipecah roadmap
bertahap; tiap tahap harus jalan + teruji sebelum lanjut.
Tiga bagian tersulit: (1) boolean CSG robust, (2) renderer path-tracing
berkualitas, (3) sculpt + remesh + simulasi fisika.

Matriks fitur lengkap: `features.csv`. Arsitektur + roadmap:
`architecture.md`.
