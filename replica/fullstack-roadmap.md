# Roadmap Full-Stack Replika Sculpta + Blender (Full Rust)

Dokumen ini adalah peta jalan jangka panjang proyek replika Sculpta plus
fitur-fitur Blender yang dibangun ulang secara clean-room dalam Rust.
Dokumen ini jujur soal jarak yang masih harus ditempuh: menyamai Blender
secara kedalaman adalah pekerjaan bertahun-tahun, bukan pekerjaan
beberapa tahap lagi. Yang bisa dikejar dalam waktu dekat adalah produk
yang benar-benar gampang dipakai untuk pekerjaan 3D yang nyata, dengan
fondasi yang tidak perlu dibongkar ulang saat fitur bertambah.

## Keadaan saat ini (titik berangkat)

- Inti `sculpta-core`: Rust `std` murni, tanpa dependensi eksternal,
  192 tes lulus.
- Bahasa teks `.sculpt` (DSL) sebagai format proyek dan jalur perintah;
  ada CLI untuk menjalankan dan memeriksa file `.sculpt`.
- Crate `sculpta-viewport` (wgpu + winit): rendering viewport terbukti
  jalan secara headless di mesin tanpa layar/GPU.
- Crate `sculpta-gui` (egui) sedang dibangun: toolbar, panel objek,
  viewport, panel properti, timeline, dan konsol perintah. Semua aksi
  GUI diterjemahkan menjadi perintah DSL lalu di-replay ke inti, jadi
  GUI tidak punya jalur logika sendiri yang menyimpang dari teks.
- Matriks paritas fitur terhadap Blender: dari 65 fitur yang dipetakan,
  51 berstatus yes, 11 partial, 0 no, dan 3 skip (sengaja tidak
  dikerjakan). Angka ini mengukur keberadaan fitur, bukan kedalaman
  atau kualitasnya — fitur "yes" di sini masih jauh lebih dangkal dari
  padanannya di Blender.
- Hasil export sudah terverifikasi bisa dibuka di Blender.
- Repo GitHub belum di-upload; menunggu tinjauan dan izin Black.

Keputusan yang sudah diambil dan menjadi pegangan roadmap ini:

1. Target akhirnya full-stack menyamai Blender (desktop, server, web,
   plugin), bukan sekadar aplikasi desktop.
2. GUI memakai gaya sendiri yang lebih gampang dari Blender, bukan
   meniru tampilan atau alur kerja Blender.
3. Bahasa antarmuka pengguna adalah Bahasa Indonesia.

---

## 1. Visi & prinsip

### Visi

Satu aplikasi 3D berbahasa Indonesia yang gampang dipelajari pemula,
tetapi tumbuh sampai mampu mengerjakan pekerjaan yang hari ini
dikerjakan orang di Blender: modeling, sculpting, material dan node,
animasi, simulasi, dan rendering — di desktop, di browser, dan
berkolaborasi lewat server. Pengguna tidak perlu pindah aplikasi saat
kemampuannya naik tingkat; yang bertambah adalah kedalaman fiturnya,
bukan kerumitan tampilan awalnya.

### Prinsip

1. **Gampang dulu, dalam belakangan (progressive disclosure).**
   Layar awal hanya menampilkan alat yang paling sering dipakai, dengan
   nama Bahasa Indonesia yang jelas dan ikon yang bisa ditebak artinya.
   Fitur tingkat lanjut (node editor, simulasi, scripting) muncul saat
   pengguna membukanya, bukan memenuhi layar sejak detik pertama.
   Ukuran keberhasilannya konkret: pemula yang belum pernah membuka
   aplikasi 3D bisa membuat objek, menggerakkannya, memberi warna, dan
   mengekspor hasilnya tanpa membaca manual.

2. **Teks tetap warga kelas satu.** Setiap aksi di GUI adalah perintah
   DSL `.sculpt` yang tercatat. Konsekuensinya besar dan disengaja:
   - Proyek bisa dibaca, di-diff, dan di-review seperti kode.
   - Undo/redo, riwayat, dan replay bersifat alami, bukan tambalan.
   - Kolaborasi realtime bisa dibangun di atas log operasi yang sama.
   - Pengguna tingkat lanjut dan otomasi (termasuk AI) memakai jalur
     yang persis sama dengan GUI, bukan API kelas dua.
   GUI tidak boleh punya kemampuan yang tidak bisa dinyatakan dalam
   teks; kalau ada, itu bug arsitektur, bukan fitur.

3. **Inti `std` tanpa dependensi.** `sculpta-core` tetap Rust `std`
   murni. Semua yang butuh dependensi (jendela, GPU, jaringan,
   database) hidup di crate pinggiran. Manfaatnya: inti yang sama bisa
   dikompilasi ke desktop, server, dan WebAssembly tanpa membawa
   beban platform; tes inti cepat dan deterministik; dan proyek tidak
   tersandera satu library yang berhenti dirawat.

4. **Clean-room.** Fitur dibangun dari perilaku yang diamati dan
   dokumentasi publik, bukan dari menyalin kode, aset, ikon, atau teks
   Blender/Sculpta. Nama, tampilan, dan alur kerja adalah milik proyek
   ini sendiri. Ini juga alasan GUI tidak meniru Blender: selain soal
   hukum, meniru berarti mewarisi kerumitan yang justru ingin kita
   hilangkan.

5. **Jujur soal status.** Matriks paritas membedakan yes / partial /
   no / skip, dan dokumen serta rilis menyebut keterbatasan apa adanya
   (misalnya viewport yang baru terbukti headless belum boleh diklaim
   "GUI jadi"). Fitur partial tidak dipasarkan sebagai selesai.

6. **Satu inti, banyak permukaan.** Desktop, web, server, dan plugin
   memakai `sculpta-core` yang sama. Perbaikan di inti langsung
   terasa di semua permukaan; tidak ada implementasi kedua yang
   diam-diam menyimpang.

---

## 2. Arsitektur full-stack target

```
                        PENGGUNA
                           |
        +------------------+-------------------+
        |                  |                   |
   DESKTOP (GUI)        WEB (browser)     CLI / otomasi
   egui + wgpu          WASM + WebGPU     file .sculpt
        |                  |                   |
        +------------------+-------------------+
                           |
                    perintah DSL .sculpt
                    (log operasi tercatat)
                           |
        +------------------v-------------------+
        |           sculpta-core (std)         |
        |  scene, mesh, sculpt, material,      |
        |  animasi, simulasi, render CPU,      |
        |  DSL parser + replay, import/export  |
        +------+------------------+------------+
               |                  |
        plugin API           format file
        (WASM sandbox /      .sculpt (teks),
         Rust API)           glTF, OBJ, STL,
                             USD, FBX, EXR/PNG
                           |
        +------------------v-------------------+
        |           BACKEND SERVER (Rust)      |
        |  API (axum) - akun & auth            |
        |  penyimpanan proyek + versi          |
        |  antrian render farm                 |
        |  kolaborasi realtime (WebSocket)     |
        |  database + object storage           |
        +--------------------------------------+
```

### Lapisan inti — `sculpta-core`

- Rust `std` tanpa dependensi; deterministik dan bisa dites headless.
- Berisi model data scene, operasi mesh dan sculpt, material/node
  sebagai graf data, animasi (keyframe, kurva), simulasi, renderer
  CPU referensi, parser dan replay DSL, serta import/export format
  terbuka.
- Renderer CPU di inti berfungsi sebagai acuan kebenaran (reference):
  hasil render GPU dan render farm harus cocok dengannya dalam
  toleransi yang ditetapkan, supaya "render di server beda dengan di
  laptop" tidak terjadi diam-diam.
- Semua mutasi scene melewati perintah DSL. Tidak ada jalur pintas.

### Lapisan GUI desktop — `sculpta-gui` + `sculpta-viewport`

- egui untuk panel/toolbar/timeline/konsol; wgpu (di atas winit)
  untuk viewport 3D. Keduanya crate pinggiran; inti tidak tahu-menahu
  soal jendela atau GPU.
- Bahasa UI Bahasa Indonesia, istilah teknis yang sudah umum boleh
  tetap Inggris bila terjemahannya justru membingungkan (mis. "render",
  "mesh"), diputuskan per istilah dan konsisten.
- Setiap klik dan geseran diterjemahkan menjadi perintah DSL, dicatat
  ke log, lalu di-replay. Konsol perintah menampilkan log yang sama,
  jadi pengguna bisa belajar DSL hanya dengan melihat apa yang GUI
  lakukan.

### Lapisan backend server

- Server Rust (axum di atas tokio) menyediakan API untuk:
  - **Akun**: registrasi, login, sesi, profil, kuota.
  - **Penyimpanan proyek**: unggah/unduh proyek `.sculpt` beserta
    asetnya, riwayat versi, berbagi tautan (lihat saja / bisa edit).
  - **Render farm**: pengguna mengirim pekerjaan render; server
    mengantre, menjalankan render (CPU dulu, GPU kemudian), dan
    mengembalikan hasil. Ini juga jalur render berat bagi pengguna
    web dan laptop lemah.
  - **Kolaborasi realtime**: beberapa pengguna mengedit scene yang
    sama lewat WebSocket; yang dipertukarkan adalah perintah DSL dari
    log operasi, bukan snapshot scene utuh.
- Database relasional (PostgreSQL) untuk akun, metadata proyek, dan
  antrian pekerjaan; object storage kompatibel S3 untuk file proyek,
  aset, dan hasil render.
- Server menjalankan `sculpta-core` yang sama untuk validasi proyek,
  thumbnail, dan render — tidak ada logika scene versi server.

### Lapisan web

- Inti yang sama dikompilasi ke WebAssembly; viewport memakai WebGPU
  (wgpu menargetkan WebGPU di browser) dengan penurunan kualitas yang
  jelas bila browser hanya mendukung WebGL2.
- Urutan: web viewer dulu (buka tautan, putar-putar model, tanpa
  install), lalu editor web penuh dengan kemampuan yang sama seperti
  desktop sejauh batas browser mengizinkan.
- Pekerjaan berat (render final, simulasi besar) dilempar ke render
  farm server, bukan dipaksa jalan di tab browser.

### Lapisan plugin

- Dua jalur, dengan urutan keamanan yang jelas:
  1. **Plugin WASM** (jalur utama untuk plugin pihak ketiga):
     dijalankan dalam sandbox wasmtime dengan izin berbasis kapabilitas
     (capability-based) — plugin hanya bisa mengakses scene lewat API
     perintah DSL dan tidak punya akses file/jaringan kecuali diizinkan
     eksplisit oleh pengguna.
  2. **Rust API** (untuk plugin resmi/terpercaya yang dikompilasi
     bersama aplikasi): akses langsung ke tipe inti, tanpa sandbox,
     hanya untuk kode yang memang dipercaya.
- Plugin menambah perintah DSL baru, bukan memutasi scene diam-diam,
  supaya proyek yang memakai plugin tetap bisa dibaca dan di-replay
  (dengan peringatan jelas bila pluginnya tidak terpasang).

### Format file & interoperabilitas

- `.sculpt` (teks) adalah format asli dan sumber kebenaran proyek.
  Format biner pendamping hanya boleh jadi cache turunan yang bisa
  dibuang dan dibangun ulang dari teksnya, tidak pernah sebaliknya.
- Import/export format terbuka yang diprioritaskan: glTF (utama untuk
  tukar-menukar dengan web dan game engine), OBJ dan STL (sederhana,
  masih luas dipakai, termasuk cetak 3D), lalu USD dan FBX untuk
  jalur pipeline profesional, serta PNG/OpenEXR untuk hasil render.
- Interoperabilitas diuji dua arah dengan Blender: file export kita
  dibuka di Blender, dan file export Blender dibuka di aplikasi kita
  (lihat metrik di bagian 6). Yang dikejar adalah kesetiaan isi
  (geometri, material, animasi), bukan kesamaan byte file.

---

## 3. Tahap-tahap berikutnya

Tahap disusun berurutan; tahap berikutnya tidak dimulai sebelum
kriteria selesai tahap sebelumnya terpenuhi, kecuali pekerjaan kecil
yang tidak mengikat keputusan. Perkiraan waktu sengaja tidak ditulis
sebagai janji tanggal — yang ditulis adalah kriteria selesai yang
terukur dan perkiraan kasar orde besarnya.

### Tahap A — GUI desktop matang

Melanjutkan `sculpta-gui` yang sedang dibangun sampai layak dipakai
pengguna nyata di layar sungguhan (bukan hanya headless).

Isi pekerjaan:

- Edit mode: pilih vertex/edge/face di viewport, transformasi
  (geser/putar/skala) dengan gizmo, extrude, bevel, loop cut, dan
  operasi mesh dasar lain lewat GUI — semuanya tercatat sebagai DSL.
- Sculpt brush dengan mouse (dan pen tablet bila terdeteksi): radius,
  kekuatan, falloff, beberapa brush dasar (draw, smooth, inflate,
  flatten), simetri.
- Node editor visual untuk material: graf node yang bisa digeser,
  disambung, dan dihapus; perubahan langsung terlihat di viewport dan
  tercatat sebagai DSL.
- Timeline GUI: keyframe bisa ditambah, digeser, dihapus; kurva
  animasi bisa diedit; putar/jeda/scrub.
- Undo/redo penuh dari log operasi, simpan/buka proyek, autosave dan
  pemulihan dari crash.
- Onboarding singkat berbahasa Indonesia di dalam aplikasi.

Kriteria selesai (terukur):

- Aplikasi berjalan interaktif di Windows, macOS, dan Linux pada
  perangkat keras nyata (bukan hanya headless), 60 fps pada scene uji
  100 ribu segitiga di GPU kelas menengah.
- Uji pengguna pemula: minimal 5 orang yang belum pernah memakai
  aplikasi 3D menyelesaikan tugas "buat objek, warnai, gerakkan,
  export" tanpa bantuan, median waktu di bawah 15 menit.
- Setiap aksi GUI muncul sebagai perintah DSL di konsol dan proyek
  hasil GUI bisa di-replay dari teksnya saja menghasilkan scene yang
  identik (diuji otomatis).
- Tidak ada crash pada rangkaian tes asap GUI yang dijalankan di CI.

### Tahap B — Kedalaman fitur per area (gelombang pertama)

Menutup 11 fitur partial menjadi yes yang sungguhan dan memperdalam
fitur yes yang masih dangkal, diprioritaskan dari yang paling sering
dipakai: modeling, sculpt, material, animasi dasar.

Kriteria selesai:

- Matriks paritas diperbarui dengan definisi yang lebih ketat: "yes"
  hanya bila fitur bisa menyelesaikan tugas nyata setara contoh
  tutorial Blender tingkat pemula–menengah, dibuktikan dengan scene
  uji yang tersimpan di repo.
- Jumlah tes inti naik mengikuti fitur (target: setiap fitur yes punya
  tes perilaku, bukan hanya tes keberadaan).

### Tahap C — Backend MVP

Server pertama yang benar-benar dipakai, sekecil mungkin tapi utuh.

Isi pekerjaan:

- API axum: akun (registrasi, login, sesi), unggah/unduh proyek,
  daftar proyek, berbagi tautan lihat-saja.
- PostgreSQL untuk metadata, object storage untuk file.
- Render farm versi CPU: kirim render, lihat status antrian, unduh
  hasil; batas kuota per akun.
- Web viewer: buka tautan proyek di browser, putar model (WASM +
  WebGPU), tanpa login untuk tautan publik.

Kriteria selesai:

- Pengguna bisa daftar, menyimpan proyek dari desktop, membukanya di
  browser lewat tautan, dan meminta render di server sampai hasil
  terunduh — semua tanpa campur tangan manual operator.
- Render server cocok dengan render CPU referensi inti dalam
  toleransi piksel yang ditetapkan pada scene uji.
- Beban uji: 100 render antrian selesai tanpa pekerjaan hilang atau
  tertukar antar akun; isolasi antar akun teruji (pengguna tidak bisa
  mengakses proyek pengguna lain tanpa izin).

### Tahap D — Editor web penuh

- Editor web mencapai paritas kemampuan dengan desktop untuk modeling
  dan material dasar; proyek yang sama bisa diedit bergantian di web
  dan desktop tanpa konversi.
- Penyimpanan otomatis ke server, bekerja offline sebatas yang browser
  izinkan (cache lokal, sinkron saat online lagi).

Kriteria selesai:

- Scene uji yang sama dibuka dan diedit di desktop dan web menghasilkan
  file `.sculpt` yang setara (diff hanya pada urutan log yang memang
  berbeda).
- Waktu muat editor web di koneksi rumahan umum di bawah 10 detik
  sampai viewport interaktif.

### Tahap E — Kolaborasi realtime

- Dua pengguna atau lebih mengedit scene yang sama; perubahan terlihat
  langsung; kehadiran (kursor/pilihan pengguna lain) ditampilkan.
- Model sinkronisasi berbasis log operasi DSL dengan penyelesaian
  konflik yang eksplisit: operasi yang bertabrakan pada objek yang
  sama diselesaikan dengan aturan yang terdokumentasi (mis. urutan
  server sebagai penentu, operasi yang kalah ditandai dan bisa
  dipulihkan dari riwayat), bukan hilang diam-diam.
- Riwayat versi proyek bisa dilihat dan dikembalikan.

Kriteria selesai:

- Uji kolaborasi otomatis: klien-klien simulasi mengirim operasi acak
  bersamaan dan semua klien berakhir pada scene yang identik
  (konvergensi terbukti di tes, bukan diasumsikan).
- Latensi perubahan antar pengguna di jaringan yang sama terasa
  seketika (target di bawah 300 ms dari aksi sampai terlihat).

### Tahap F — Plugin API

- Plugin WASM dengan sandbox kapabilitas dan API perintah DSL yang
  berversi; contoh plugin resmi (mis. generator objek prosedural)
  sebagai bukti dan bahan belajar.
- Direktori plugin sederhana di server: unggah, versi, izin yang
  diminta ditampilkan sebelum pemasangan.

Kriteria selesai:

- Plugin jahat uji (mencoba membaca file, membuka jaringan, loop tak
  berujung) gagal melakukan ketiganya dan dihentikan tanpa menjatuhkan
  aplikasi.
- Proyek yang memakai plugin tetap bisa dibuka tanpa plugin, dengan
  peringatan jelas dan scene utuh.

### Tahap G — Kedalaman setara Blender per area (jangka panjang)

Ini bagian yang harus dibaca dengan jujur: Blender adalah hasil
puluhan tahun kerja ratusan kontributor. Menyamai kedalamannya per
area adalah pekerjaan bertahun-tahun, dan urutan prioritasnya harus
mengikuti kebutuhan pengguna nyata proyek ini, bukan daftar fitur
Blender dari atas ke bawah.

- **Modeling**: modifier stack yang lengkap dan non-destruktif,
  geometri prosedural (geometry nodes) yang dalam, retopologi,
  UV unwrapping berkualitas. Orde: tahunan untuk benar-benar setara.
- **Sculpt**: multiresolution, dyntopo/remesh berkualitas produksi,
  brush dan mask yang kaya, performa jutaan poligon. Orde: tahunan.
- **Render setara Cycles**: path tracing GPU yang cepat dan benar
  secara fisika (sampling adaptif, denoising, volumetrik, caustics,
  light path yang lengkap). Ini salah satu bagian tersulit; renderer
  CPU referensi yang benar bisa dicapai lebih dulu, kecepatan dan
  kelengkapan Cycles adalah pekerjaan bertahun-tahun.
- **Simulasi**: cloth, fluid (gas dan cair), rigid/soft body, partikel
  dan hair, dengan cache dan bake yang andal. Tiap jenis simulasi
  adalah proyek tersendiri; fluid berkualitas produksi sendirian
  bisa memakan waktu bertahun-tahun.
- **Animasi & rigging**: armature dan skinning yang matang, constraint,
  driver, shape key, NLA, grease pencil. Orde: tahunan.
- **Area lain Blender** (compositor, video sequencer, motion tracking,
  tekstur painting): dikejar hanya bila pengguna proyek ini benar-benar
  membutuhkannya; tidak semua area harus setara agar produk berguna.

Kriteria selesai tahap ini bukan "selesai" sekali jadi, melainkan
kenaikan terukur per gelombang: matriks paritas dengan definisi ketat
(lihat Tahap B) bergerak naik, dan benchmark di bagian 6 menunjukkan
jarak ke Blender menyempit pada scene yang sama.

---

## 4. Keputusan teknologi, alternatif, dan risiko

### GUI desktop: egui (dipilih) vs Tauri vs native

- **egui + wgpu (dipilih)**: satu bahasa Rust dari inti sampai UI,
  immediate-mode yang cocok dengan model "GUI menerjemahkan aksi jadi
  perintah DSL", dan wgpu yang sama menargetkan desktop maupun
  WebGPU. Risiko: egui bukan toolkit native — aksesibilitas (screen
  reader), input teks kompleks (IME), dan rasa "aplikasi asli" di tiap
  OS lebih lemah dari toolkit native; widget kompleks seperti node
  editor dan timeline harus dibangun sendiri. Mitigasi: bangun widget
  kompleks sebagai komponen sendiri yang dites, dan terima bahwa
  sebagian polesan native datang belakangan.
- **Tauri (alternatif)**: UI HTML/CSS/JS di webview, inti Rust di
  belakang. Kelebihan: UI kaya dan cepat dibangun, talenta web banyak.
  Kekurangan: dua bahasa dan dua model keadaan (JS dan Rust) yang
  harus selalu sinkron; viewport WebGPU di webview tidak merata antar
  platform; dan godaan menaruh logika di JS melanggar prinsip teks
  sebagai warga kelas satu. Ditolak untuk sekarang; bisa ditinjau lagi
  hanya untuk permukaan non-editor (mis. halaman akun).
- **Native per platform (alternatif)**: rasa terbaik, biaya tertinggi
  (tiga implementasi UI), tidak sebanding untuk tim kecil. Ditolak.

### Server: axum (dipilih) dan alternatif

- **axum + tokio (dipilih)**: Rust yang sama dengan inti, ekosistem
  matang, performa cukup untuk API dan WebSocket kolaborasi.
- Alternatif yang dipertimbangkan: Actix Web (matang, tapi model
  aktornya tidak dibutuhkan), Rocket (ergonomis, ritme rilis lebih
  lambat), atau server non-Rust (menambah bahasa dan memutus janji
  "inti yang sama di server"). Risiko utama bukan pilihan framework,
  melainkan operasional: backup, migrasi database, dan pemantauan
  harus diurus sejak MVP, bukan setelah ada pengguna.

### Database dan penyimpanan

- **PostgreSQL** untuk akun, metadata proyek, versi, dan antrian
  pekerjaan; **object storage kompatibel S3** untuk file proyek, aset,
  dan hasil render. File `.sculpt` tidak disimpan sebagai blob di
  database agar mudah diarsipkan dan dipindahkan antar penyedia.
- Risiko: biaya penyimpanan dan egress tumbuh mengikuti pengguna;
  mitigasi: kuota per akun sejak awal, kompresi aset, dan kebijakan
  retensi hasil render yang jelas.

### Auth

- Email + kata sandi dengan hash modern (argon2) dan sesi aman sebagai
  dasar; login sosial (OIDC, mis. Google) dan passkey sebagai tambahan
  setelah MVP. Kata sandi tidak pernah disimpan polos, token sesi
  bisa dicabut, dan pemulihan akun lewat email terverifikasi.
- Risiko: auth adalah permukaan serangan utama backend. Mitigasi:
  rate limiting, verifikasi email, dan tidak membangun skema kripto
  sendiri — pakai library yang terawat.

### Biaya render farm

- Render adalah biaya terbesar full-stack ini: GPU server mahal dan
  render pengguna tidak bisa diprediksi. Strategi bertahap: mulai dari
  render CPU dengan kuota ketat, ukur biaya per render pada scene uji,
  baru tambah GPU untuk paket berbayar atau antrian prioritas.
- Risiko: pengguna gratis membakar kuota. Mitigasi: kuota per akun,
  batas waktu per pekerjaan, antrian adil (fair queue), dan harga yang
  dihitung dari biaya nyata, bukan tebakan. Render farm tidak boleh
  diluncurkan sebelum biaya per menit render diketahui dari pengukuran.

### Keamanan plugin WASM

- Sandbox wasmtime dengan izin kapabilitas: default plugin tidak bisa
  apa-apa selain memanggil API perintah; akses file/jaringan adalah
  izin eksplisit per plugin yang ditampilkan ke pengguna sebelum
  pemasangan. Batas CPU/memori per plugin ditegakkan runtime.
- Risiko: celah sandbox dan plugin yang menyalahgunakan izin yang
  diberikan pengguna. Mitigasi: wasmtime yang selalu diperbarui,
  peninjauan untuk plugin yang masuk direktori resmi, dan kemampuan
  mencabut plugin beserta izinnya kapan pun.
- Plugin Rust API native tidak disandbox; karena itu hanya untuk kode
  terpercaya yang dikompilasi bersama aplikasi, tidak pernah untuk
  unduhan pihak ketiga.

### Risiko lintas lapisan

- **Performa viewport dan sculpt** pada mesh besar adalah risiko teknis
  terbesar di desktop/web; mitigasi: benchmark sejak Tahap A (bagian 6)
  agar regresi ketahuan dini.
- **WebGPU di browser** belum merata; mitigasi: viewer dengan penurunan
  kualitas yang jujur dan pesan jelas, bukan layar kosong.
- **Cakupan**: mengejar semua area Blender sekaligus akan membuat semua
  area setengah jadi. Mitigasi: urutan tahap di bagian 3 dan keberanian
  menunda area yang belum dibutuhkan pengguna.

---

## 5. Yang sengaja tidak dikejar

1. **File `.blend` yang byte-identik.** Format `.blend` adalah format
   internal Blender yang berubah antar versi; mengejar kesamaan byte
   berarti meniru struktur internal mereka, bukan melayani pengguna.
   Yang dikejar adalah interoperabilitas isi lewat format terbuka
   (glTF, USD, FBX, OBJ, STL) yang teruji dua arah dengan Blender.
2. **Menjalankan add-on Blender.** Add-on Blender adalah kode Python
   yang bergantung pada API internal Blender (`bpy`). Menjalankannya
   berarti mengkloning API dan perilaku internal Blender — bertentangan
   dengan clean-room dan mengikat proyek pada keputusan desain mereka.
   Sebagai gantinya: plugin API sendiri (WASM/Rust) yang bersih.
3. **Aset, ikon, teks, dan tampilan asli Blender/Sculpta.** Tidak ada
   aset bawaan, ikon, splash screen, atau teks antarmuka yang disalin.
   GUI bergaya sendiri dan berbahasa Indonesia bukan hanya pilihan
   produk, tapi juga batas clean-room yang dijaga.
4. **Meniru alur kerja Blender demi kemiripan.** Shortcut dan susunan
   panel Blender yang terkenal sulit dipelajari tidak ditiru; yang
   ditiru hanya kemampuan (fitur bisa mengerjakan tugas yang sama),
   bukan cara Blender menyajikannya.
5. **Klaim "pengganti Blender" sebelum terbukti.** Selama matriks
   paritas dan benchmark belum menunjukkan kesetaraan pada tugas
   nyata, proyek ini menyebut dirinya apa adanya: aplikasi 3D yang
   sedang tumbuh ke arah sana.

Alasan bersama kelimanya: clean-room melindungi proyek secara hukum,
dan — sama pentingnya — memaksa setiap keputusan desain diambil karena
baik untuk pengguna proyek ini, bukan karena "Blender begitu".

---

## 6. Ukuran keberhasilan dan metrik paritas

Paritas dengan Blender tidak diukur dari perasaan, tapi dari tes dan
angka yang bisa diulang siapa pun.

### Matriks paritas yang ketat

- Matriks 65 fitur yang sekarang (51 yes / 11 partial / 0 no / 3 skip)
  dipertahankan, tetapi definisi "yes" diperketat bertahap: yes berarti
  tugas nyata setara tutorial Blender tingkat menengah bisa diselesaikan
  dengan fitur itu, dibuktikan scene uji di repo. Angka boleh turun saat
  definisi diperketat; itu kejujuran, bukan kemunduran.
- Setiap perubahan status fitur disertai scene uji dan tes otomatis,
  bukan sekadar perubahan label.

### Benchmark scene

Kumpulan scene uji tetap yang dirender dan diukur di aplikasi kita dan
di Blender pada perangkat yang sama:

- Scene modeling/sculpt: jumlah segitiga yang bisa diedit dan
  di-sculpt interaktif pada 60 fps viewport.
- Scene render: waktu render sampai noise di bawah ambang yang
  ditetapkan, pada resolusi dan jumlah sample yang sama; selisih
  terhadap Cycles dilaporkan apa adanya, termasuk bila kita lebih
  lambat berkali-kali lipat.
- Scene simulasi dan animasi: waktu bake/simulasi per frame dan
  kesesuaian hasil dengan perilaku yang diharapkan.

### Tes interoperabilitas dengan Blender

- Rangkaian file export kita (glTF/USD/FBX/OBJ/STL) dibuka di Blender
  versi terkini secara otomatis; geometri, material, dan animasi
  diperiksa programatis, bukan hanya "berhasil terbuka".
- Arah sebaliknya: file export Blender dibuka di aplikasi kita dengan
  pemeriksaan yang sama.
- Kegagalan tes ini memblokir rilis, sama seperti tes inti yang gagal.

### Metrik produk

- **Kemudahan**: waktu pemula menyelesaikan tugas pertama (target
  Tahap A: median di bawah 15 menit tanpa bantuan) dan tingkat
  keberhasilan tanpa membuka manual.
- **Keandalan**: crash per sesi, keberhasilan pemulihan autosave,
  tes inti (sekarang 192) yang terus bertambah dan selalu hijau di CI.
- **Full-stack**: waktu muat editor web, latensi kolaborasi, biaya
  terukur per menit render farm, dan persentase pekerjaan render yang
  selesai tanpa campur tangan manual.
- **Kejujuran rilis**: setiap rilis menyebut fitur partial dan batas
  yang diketahui; tidak ada klaim paritas yang tidak didukung matriks
  dan benchmark di atas.

Ukuran keberhasilan akhirnya sederhana: pengguna Indonesia yang mulai
dari nol bisa belajar di aplikasi ini, tetap di aplikasi ini saat
pekerjaannya menjadi serius, dan berpindah ke atau dari Blender lewat
format terbuka tanpa kehilangan karyanya — dengan angka-angka di atas
yang membuktikan, bukan menjanjikan, seberapa dekat jaraknya.
