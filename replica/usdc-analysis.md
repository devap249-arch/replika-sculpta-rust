# Analisis feasibility USDC biner (crate format) — putaran 4

Kesimpulan: **writer+reader USDC subset minimal tidak feasible
diselesaikan dan diverifikasi dalam satu sesi kerja ini** dengan
batasan proyek (full Rust, std saja, clean-room tanpa menyalin
implementasi USD). Sebagai gantinya USDA diperkuat komposisi nyata
(references + variant set, `stage6::to_usda_with_references` /
`to_usda_variant_set`), yang terverifikasi dibuka Blender 4.5.17
dan library `pxr` bawaannya. Dokumen ini mencatat buktinya supaya
keputusan ini bisa ditinjau ulang, bukan sekadar klaim.

## Bukti inspeksi file nyata

Kubus tunggal diekspor Blender 4.5.17 LTS ke `.usdc` dan `.usda`
(`bpy.ops.wm.usd_export`), lalu binernya diinspeksi:

- Ukuran: USDC 2072 byte vs USDA 1708 byte untuk kubus yang sama —
  untuk scene kecil format biner tidak lebih ringkas; keuntungan
  USDC baru terasa di mesh besar (array terkompresi).
- Header: magic `PXR-USDC`, versi crate **0.9.0** (byte
  `00 09 00 ...`), diikuti offset TOC (1872 pada file ini).
- TOC berisi 6 section, masing-masing nama 16 byte + start + size:
  `TOKENS` (952, 409 B), `STRINGS` (1361, 28 B), `FIELDS`
  (1389, 248 B), `FIELDSETS` (1637, 69 B), `PATHS` (1706, 90 B),
  `SPECS` (1796, 76 B). Area sebelum TOKENS (952 byte pertama)
  adalah data nilai array (points/normals/indices) yang dirujuk
  offset dari FIELDS.
- String yang terbaca sebagian terpotong/terkompresi di TOKENS
  (`faceVertexCou`, `qIndices`, `vars:st`, `Bdata`, `float3[]`):
  tabel token disimpan terkompresi (LZ4 block) dan/atau
  ter-deduplikasi, bukan teks polos.

## Yang dibutuhkan writer+reader subset mesh statis

Enam section di atas semuanya wajib dan saling mengunci:

1. **TOKENS** — semua nama (prim, atribut, tipe) sebagai token
   terindeks; buffer string terkompresi LZ4. Perlu encoder LZ4
   block sendiri (std tidak punya) yang persis format crate.
2. **STRINGS** — indeks token untuk nilai bertipe string.
3. **FIELDS** — pasangan (indeks token, ValueRep 64-bit).
   ValueRep mengemas: enum tipe nilai (~40 tipe: bool/int/float/
   double/token/string/asset + vektor/matriks/quat), flag array,
   flag inlined, flag terkompresi, dan payload/offset. Array
   integer besar memakai kompresi integer khusus USD (delta +
   bit-packing 2-bit code) di atas LZ4; array float dirujuk
   offset+ukuran. Urutan enum tipe dan bit layout harus persis.
4. **FIELDSETS** — daftar indeks field per spec, diakhiri
   terminator, terkompresi integer.
5. **PATHS** — pohon path prim/property terenkode sebagai
   (elementTokenIndex bertanda, jump index, flag anak/saudara)
   terkompresi integer; tanda indeks membedakan prim vs property,
   dan urutan traversal menentukan indeks path yang dirujuk SPECS.
6. **SPECS** — (pathIndex, fieldSetIndex, specType) terkompresi;
   specType enum (Prim, Attribute, Relationship, ...), termasuk
   spec metadata layer pseudo-root (`defaultPrim`, `upAxis`,
   `metersPerUnit`, `primChildren`, `specifier`, `typeName`).

Selain format file, semantiknya juga harus benar: prim mesh statis
saja sudah menuntut spec untuk pseudo-root, Xform, Mesh, atribut
points/faceVertexCounts/faceVertexIndices/extent/normals/
primvars:st/subdivisionScheme beserta metadata tiap atribut
(interpolation, typeName, variability) — terlihat dari daftar
token file kubus Blender di atas.

## Kenapa tidak feasible dalam sesi ini

- Spesifikasi crate format tidak tersedia lokal (tidak ada
  `usdcat`/dokumentasi USD di mesin; `pxr` hanya ada sebagai
  library Python bawaan Blender untuk *memakai*, bukan untuk
  disalin — dan proyek ini clean-room std-only, jadi writer harus
  ditulis dari spesifikasi, bukan porting kode USD).
- Tanpa spesifikasi, satu-satunya jalan adalah reverse-engineering
  dari file contoh + coba-impor berulang ke Blender. Enam section
  yang saling mengunci (indeks token → field → fieldset → spec →
  path) membuat kesalahan satu bit layout menggeser semuanya;
  subset "mesh statis" tetap menuntut keenamnya plus dua skema
  kompresi (LZ4 + integer compression USD).
- Risiko hasilnya file yang *kelihatan* USDC tapi ditolak/rusak di
  pembaca USD lain lebih besar daripada manfaatnya dibanding USDA,
  yang untuk scene proyek ini ukurannya sebanding (bukti di atas)
  dan sudah mendukung animasi, material, kamera, references, dan
  variant set.

## Yang dikerjakan sebagai gantinya (terverifikasi)

- `stage6::to_usda_with_references` + `parse_usda_references`:
  prim `def "Nama" (prepend references = @./file.usda@</Prim>)`
  dengan xformOp translate/rotateXYZ/scale. Catatan hasil uji:
  `def Xform` lokal menimpa typeName hasil reference sehingga mesh
  hilang di Blender — writer memakai `def` tanpa tipe.
- `stage6::to_usda_variant_set` + `parse_usda_variant_set` +
  `from_usda_variant`: variantSets/variants/variantSet standar.
- Contoh `out/perbaikan4-usd/{kursi,utama,variant}.usda`:
  diimpor Blender (KursiKiri/KursiKanan MESH di posisi benar,
  variant terpilih "besar" kubus 2 satuan) dan dibuka `pxr`
  (traversal prim + `GetVariantSelection() == "besar"`).
- Tes roundtrip parser sendiri:
  `tests/perbaikan4_misc.rs::usda_references_dan_variant_set_roundtrip`.

## Syarat meninjau ulang keputusan ini

USDC layak dikerjakan bila salah satu berubah: (a) spesifikasi
crate format resmi tersedia untuk dibaca (bukan kode sumber USD),
atau (b) ada kebutuhan nyata file mesh sangat besar yang membuat
USDA terlalu lambat/besar, dengan alokasi sesi khusus untuk
writer + reader + uji impor Blender/USD sebagai satu paket.
