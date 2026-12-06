# Spesifikasi Perintah — Bahasa Indonesia (`--lang id`)

Dokumen ini mendefinisikan kata kunci, sinonim, operator, dan contoh tata bahasa perintah **Bahasa Indonesia** untuk Rowforge. Untuk perintah bahasa Inggris, lihat [commands-en.md](commands-en.md).

## 1. Intent Inti & Kata Kunci

| Intent | Kata Kunci Utama | Sinonim yang Diterima | Contoh |
|--------|------------------|-----------------------|--------|
| **Sumber** | `dari`, `buka` | `baca`, `muat` | `dari pegawai.xlsx` |
| **Filter** | `filter`, `ambil yang`, `saring` | `yg` -> `yang`, `pilih yang` | `filter status = "tidak aktif"` |
| **Tanggal / Tahun** | `tahun`, `dari ... sampai ...`, `antara ... dan ...` | `sejak`, `hingga` | `tahun masuk 2015 sampai 2018` |
| **Pisah** | `pisah`, `per` | `bagi`, `kelompokkan per` | `pisah per kota`, `pisah per 50000 baris` |
| **Hapus Duplikat** | `hapus duplikat`, `unik` | `buang duplikat` | `hapus duplikat berdasarkan nik` |
| **Urutkan** | `urutkan`, `naik`, `turun` | `urut`, `terkecil`, `terbesar` | `urutkan nama naik, gaji turun` |
| **Kolom** | `ambil kolom`, `buang kolom`, `ganti nama` | `pilih kolom`, `hapus kolom` | `ambil kolom nama, nik` |
| **Rapikan** | `rapikan`, `trim`, `samakan format` | `bersihkan` | `rapikan tanggal tgl_masuk` |
| **Gabung (Folder)** | `gabung folder` | `satukan folder` | `gabung folder cabang/ jadi satu` |
| **Join (2 Tabel)** | `gabungkan ... dengan ... berdasarkan ...` | `left join`, `inner join` | `left join pesanan.csv dengan pelanggan.csv berdasarkan id_pelanggan` |
| **Ringkas** | `total`, `rata-rata`, `jumlah`, `min`, `maks`, `per` | `ringkas`, `hitung` | `ringkas total penjualan per bulan` |
| **Simpan** | `simpan ke`, `jadi file` | `ekspor ke`, `tulis ke` | `simpan ke hasil.xlsx` |

## 2. Operator Kondisi

- Perbandingan: `=`, `!=`, `>`, `<`, `>=`, `<=`
- Pencocokan teks: `mengandung`, `diawali`, `diakhiri`
- Cek kosong: `kosong`, `tidak kosong`
- Daftar & rentang: `dalam [a, b, c]`, `antara x dan y`
- Kombinasi logika: `dan`, `atau`, `bukan`, serta tanda kurung `(...)`

## 3. Contoh Lengkap

```text
# Filter + rentang tahun
filter status = "tidak aktif" dan tahun tgl_masuk 2015 sampai 2018 dari pegawai.xlsx simpan ke nonaktif_2015_2018.xlsx

# Hapus duplikat + urutkan + pilih kolom
hapus duplikat berdasarkan nik, urutkan nama naik, ambil kolom nama, nik, kota dari pelanggan.csv simpan ke pelanggan_bersih.xlsx

# Pisah ke satu workbook banyak sheet
pisah penjualan.csv per tahun kolom tanggal dari 2021 sampai 2024 simpan ke penjualan_per_tahun.xlsx

# Pisah ke banyak file dalam subfolder di output_dir
pisah penjualan.csv per kota jadi folder hasil_kota/

# Gabung satu folder + ringkasan bulanan
gabung folder cabang/ jadi satu, lalu ringkas total penjualan, jumlah transaksi per bulan(tanggal) simpan ke ringkasan_bulanan.xlsx

# Join dua tabel
left join pesanan.csv dengan pelanggan.csv berdasarkan id_pelanggan, ambil kolom id_pesanan, nama_pelanggan, total simpan ke pesanan_lengkap.xlsx
```

## 4. Keluaran Penjelasan (`"Saya paham: ..."`)

Untuk perintah:
`filter status = "tidak aktif" dari pegawai.xlsx simpan ke hasil.xlsx`

Rowforge menampilkan:
> **Saya paham:** Baca `pegawai.xlsx`, ambil baris dengan `status` sama dengan `"tidak aktif"`, lalu simpan 1 file rapi ke `output/hasil.xlsx`.
