# Prompt per Tahap (Bahasa Indonesia)

Cara pakai: mulai sesi atau *feature branch* baru untuk setiap tahap. Lampirkan/rujuk dokumen di `docs/product/`, `docs/architecture/`, `docs/security/`, `docs/design/`, `docs/engineering/`, serta `docs/commands/commands-en.md` / `commands-id.md`, lalu gunakan prompt tahap terkait. Jangan melompat tahap.

---

## Prompt Pembuka (Selalu dipakai di awal sesi)

```text
Kita membangun "Rowforge": mesin olah data lokal, offline, dan deterministik (bukan AI)
dengan core Rust (Polars, calamine, rust_xlsxwriter) dan antarmuka tipis Python
(PyO3 + maturin + Typer + PySide6). Pengguna mengetik perintah terstruktur (bahasa
Inggris atau Indonesia), sistem mengubahnya menjadi AST lewat parser tata bahasa pasti,
memvalidasi lewat whitelist operasi, lalu mengolah ratusan ribu baris menjadi satu file
rapi.

Aturan keamanan wajib:
- Nol crate jaringan dan nol koneksi jaringan
- Tanpa eval/exec/subprocess/shell di mana pun
- Path terkunci di folder workspace (input_dirs / output_dir) via canonicalize
- Anti-jiplak data (peran RBAC, batas ekspor, masking, watermark, enkripsi age opsional)
- Audit log hash berantai SHA-256 tahan pengubahan
- #![forbid(unsafe_code)] di seluruh crate Rust internal

Ikuti dokumen terlampir. Kerjakan hanya tahap yang diminta, tulis kode lengkap yang bisa
dijalankan beserta tes unit/integrasi/keamanan, dan jelaskan keputusan keamanannya secara
singkat.
```

---

## Tahap 0: Fondasi

```text
Buat workspace Cargo (crates: rf-core, rf-io, rf-security, rf-py) dan paket Python
`rowforge` dengan maturin (modul `rowforge_core`). Siapkan CI GitHub Actions (cargo fmt,
clippy -D warnings, test, cargo-deny, cargo-audit, pip-audit, ruff, mypy),
`policy.example.toml` beserta parser dan validasinya (workspace, limits, files, roles,
export, encryption, recipes), serta audit log hash berantai SHA-256 dengan tes yang
membuktikan pengubahan satu baris terdeteksi.
```

## Tahap 1: Baca / Tulis Aman

```text
Implementasikan pembaca CSV/TSV/XLSX/Parquet (calamine + polars) dengan batas ukuran,
batas rasio dekompresi ZIP, penolakan .xlsm/.xlsb/.xls secara default, dan laporan
kualitas data (kosong, duplikat, tipe campur). Implementasikan penulis atomik XLSX/CSV/Parquet
dengan sanitasi formula injection (awalan ' untuk =, +, -, @, tab, CR), header tebal beku,
lebar kolom otomatis, AutoFilter, dan sheet "Process Notes" / "Catatan Proses". Sertakan
tes keamanan: zip bomb, path traversal, penolakan makro, dan formula injection.
```

## Tahap 2: Engine Perintah v1

```text
Buat lexer dan parser deterministik (chumsky atau pest) yang mendukung kamus bahasa
Inggris (`docs/commands/commands-en.md`) dan bahasa Indonesia (`docs/commands/commands-id.md`) untuk intent v1:
source/dari, filter, columns (ambil/buang/ganti nama), sort/urutkan, dan save/simpan ke.
Tambahkan normalisasi sinonim, pencocokan kolom 3 tingkat (persis, normalisasi, fuzzy
via strsim dengan konfirmasi saat ambigu), validator whitelist, keluaran "Saya paham: ..." /
"I understand: ...", dan pratinjau 20 baris termasking + jumlah baris cocok. Sertakan pesan
kesalahan ramah, tes tabel perintah, dan fuzzing parser dasar.
```

## Tahap 3: Operasi Lanjutan

```text
Tambahkan operasi pipeline lanjutan: pisah/split (rentang tahun, per nilai kolom, per N baris),
hapus duplikat, rapikan/clean (trim, huruf, tanggal, angka, kosong), gabung/merge (gabung
satu folder dan inner/left join dua tabel), serta ringkas/summarize per kolom/periode.
Pastikan eksekusi lazy/streaming di data besar dan pisahkan baris bermasalah ke
`<output>-issues.csv`. Tambahkan tes properti `proptest` (jumlah baris hasil pisah = total)
serta benchmark `criterion` 500 ribu dan 1 juta baris.
```

## Tahap 4: Keamanan Lanjutan

```text
Implementasikan masking kolom sensitif, watermark tersembunyi di file .xlsx, penegakan
peran RBAC (viewer/operator/admin), batas dan konfirmasi ekspor, enkripsi hasil opsional
(`age`), serta sandbox OS tanpa jaringan bila didukung. Perluas target `cargo-fuzz` untuk
parser perintah dan pembaca file, dan pastikan CI gagal jika ada crate jaringan di
`Cargo.lock` atau kode sumber. Perbarui `SECURITY.md`.
```

## Tahap 5: Resep Bertanda Tangan & CLI Final

```text
Implementasikan resep Rowforge bertanda tangan (`.rfr`): serialisasi AST kanonis yang
ditandatangani kunci lokal Ed25519/HMAC-SHA256, verifikasi tanda tangan sebelum jalan,
dan penolakan resep yang diubah. Finalisasi CLI Typer (`run`, `dry-run`, `validate`,
`recipe save/run`, `audit verify`) dengan `--lang en|id`. Pastikan perintah dan resep yang
sama menghasilkan keluaran identik (deterministik).
```

## Tahap 6: GUI Desktop (PySide6)

```text
Bangun GUI PySide6 sesuai `docs/design/ui-ux-design.md`: layout Workspace (panel kiri data/kualitas,
CommandBox dengan autocomplete & pewarnaan sintaks, UnderstandCard, PreviewTable virtual
dengan masking, bilah aksi), beranda kosong, panel progres yang bisa dibatalkan, ringkasan
hasil, halaman resep, riwayat audit, dan pengaturan keamanan admin. Buat tema terang/gelap QSS
dari `tokens.json`. GUI hanya berkomunikasi lewat `rowforge_core`, proses berat di worker
thread, seluruh fungsi bisa lewat keyboard. Sertakan tes `pytest-qt`.
```

## Tahap 7: Rilis

```text
Siapkan pipeline rilis: build lintas platform (Windows/macOS/Linux), PyInstaller atau
installer, hash SHA-256, SBOM (CycloneDX/SPDX), changelog, README dengan contoh
sebelum/sesudah, panduan cepat 1 halaman untuk pengguna awam, dan audit keamanan akhir.
```

---

## Prompt Bantu

**Review Keamanan:**
```text
Tinjau kode berikut sebagai penguji penetrasi. Cari path traversal, injeksi perintah atau
formula, celah eksfiltrasi data, penggunaan unsafe Rust, eksekusi kode dinamis, dan
dependensi berisiko. Susun temuan berdasarkan tingkat keparahan beserta perbaikannya.
```

**Tambah Kosakata Perintah Baru:**
```text
Tambahkan intent baru "<nama>" dengan kata kunci Inggris "<en_keywords>" dan kata kunci
Indonesia "<id_keywords>" ke tata bahasa, validator, generator penjelasan "Saya paham" /
"I understand", serta minimal 10 contoh tes perintah valid dan tidak valid per bahasa.
```
