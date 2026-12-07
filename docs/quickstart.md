# Rowforge Quickstart Guide (1-Page)

**Clean, filter, split, and merge spreadsheets safely on your own computer—zero cloud uploads, zero AI guessing.**

---

## 1. Launch Rowforge Desktop

- **Windows / macOS / Linux**: Double-click the **Rowforge** desktop app (or run `rowforge gui` in a terminal).
- On first launch, Rowforge creates a safe workspace folder automatically at `~/RowforgeWorkspace/`:
  - `input/` — put spreadsheets you want to read here
  - `output/` — clean processed files appear here
  - `recipes/` — saved reusable `.rfr` workflows live here

Look for the **`🔒 Offline`** badge at the top-right: nothing ever leaves your computer.

---

## 2. Clean a File in 4 Easy Steps

1. **Load data**: Drag and drop a `.csv`, `.xlsx`, `.tsv`, or `.parquet` file—or click **Try Sample Messy Dataset** to practice immediately.
2. **Type or click a command** *(English or Indonesian)*:
   - Example (EN): `filter status = "inactive" from "staff.csv" save to "inactive.xlsx"`
   - Example (ID): `filter status = "tidak aktif" dari "pegawai.csv" simpan ke "nonaktif.xlsx"`
   - Tip: Click **`+ Add step`** or any **`Try examples`** button if you don't want to type from scratch.
3. **Check `"I understand"` & the 20-row preview**:
   - Sensitive columns like `nik`, `phone`, and `email` appear masked (`3201****`) in previews.
   - If two column names look similar, Rowforge asks you to click the exact column instead of guessing.
4. **Click `▶ Run`** *(or press `Ctrl+Enter`)*:
   - Your finished spreadsheet opens in one clean file inside `output/`, along with `<output>-issues.csv` if any malformed rows were quarantined.

---

## 3. Useful Everyday Commands

| Goal | English Command | Indonesian Command |
|------|-----------------|--------------------|
| Filter rows | `from "sales.csv" where city = "Jakarta" save to "jkt.xlsx"` | `dari "sales.csv" saring city = "Jakarta" simpan ke "jkt.xlsx"` |
| Remove duplicates | `remove duplicates by nik from "staff.csv" save to "unique.xlsx"` | `hapus duplikat berdasarkan nik dari "staff.csv" simpan ke "unik.xlsx"` |
| Split by year | `split "sales.csv" by year column order_date save to "years.xlsx"` | `pisah "sales.csv" per tahun kolom order_date simpan ke "tahun.xlsx"` |
| Standardize dates | `clean normalize date join_date from "staff.csv" save to "norm.csv"` | `rapikan tanggal join_date dari "staff.csv" simpan ke "rapi.csv"` |

---

## 4. Helpful Keyboard Shortcuts & Safety Rules

- **`Ctrl+O`** Open file · **`Ctrl+Enter`** Run · **`Ctrl+S`** Save as signed `.rfr` recipe · **`Ctrl+Z`** Undo last run · **`Ctrl+H`** Audit History · **`F1`** Full Command Dictionary.
- Macro-enabled Excel files (`.xlsm`, `.xlsb`, `.xls`) are automatically blocked for your safety; re-save them as `.xlsx` in Excel first.
- Before running downloaded releases (`v1.0.1`), verify integrity with `sha256sum -c SHA256SUMS.txt` and `gh attestation verify`—or run offline via `docker run --rm --network=none ghcr.io/ardenpratamamaskuri404/rowforge:1.0.1`.
