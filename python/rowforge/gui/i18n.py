"""Bilingual localization (EN/ID), error translation, and command hints for the GUI."""

from __future__ import annotations

from typing import Any

_STRINGS: dict[str, dict[str, str]] = {
    "en": {
        "app_title": "Rowforge — Local-First Data Processor",
        "nav_workspace": "Workspace",
        "nav_recipes": "Recipes",
        "nav_history": "History",
        "nav_settings": "Settings",
        "offline_badge": "🔒 Offline",
        "offline_banner": "🔒 Everything runs locally on your computer, offline",
        "drop_title": "Drop a spreadsheet or dataset here",
        "drop_subtitle": "Supported: .xlsx, .csv, .tsv, .parquet (macro files blocked)",
        "choose_file": "Choose File",
        "try_sample": "Try Sample Messy Dataset (500 rows)",
        "data_source": "DATA SOURCE",
        "open_another": "Change File",
        "quality_heading": "QUALITY",
        "columns_heading": "COLUMNS (click to insert)",
        "enter_command": "Enter command",
        "add_step": "+ Add step",
        "examples_label": "Try examples:",
        "understand_heading": "I UNDERSTAND",
        "understand_idle": "Type a command or pick an example chip to preview changes.",
        "which_column": "Which column did you mean?",
        "preview_heading": "PREVIEW",
        "preview_rows_cap": "Showing first 20 rows (masked where configured)",
        "cancel": "Cancel",
        "save_recipe": "Save Recipe",
        "run": "▶ Run",
        "running_stage": "Running pipeline safely in Rust worker...",
        "results_heading": "RESULT SUMMARY",
        "open_file": "Open File",
        "open_folder": "Open Folder",
        "process_another": "Process Another",
        "recipes_heading": "Signed Workflows (.rfr)",
        "recipes_refresh": "Refresh",
        "recipes_keygen": "Generate Keypair",
        "recipes_verify_key": "Verification key (hex or file path):",
        "recipe_run": "Run Recipe",
        "recipe_verify": "Verify",
        "recipe_delete": "Delete",
        "history_heading": "Tamper-Evident Audit History",
        "verify_integrity": "Verify Log Integrity",
        "integrity_ok": "✅ Hash chain intact",
        "integrity_bad": "⛔ Tampering detected in audit log!",
        "settings_heading": "Security, Workspace & Appearance",
        "save_settings": "Save Policy Settings",
        "admin_only_note": "Admin role required to modify security policy settings.",
        "help_title": "Rowforge Command Dictionary & Shortcuts (F1)",
        "copy_outside_prompt": (
            "This file is outside your authorized workspace.\n\n"
            "Copy a clean working copy into workspace/input?"
        ),
        "large_export_prompt": (
            "This command will write a large or sensitive export. Confirm to proceed?"
        ),
        "undo_ok": "Undid last run and removed unconsumed output file.",
        "undo_none": "Nothing safe to undo.",
    },
    "id": {
        "app_title": "Rowforge — Pemroses Data Lokal",
        "nav_workspace": "Ruang Kerja",
        "nav_recipes": "Resep",
        "nav_history": "Riwayat",
        "nav_settings": "Pengaturan",
        "offline_badge": "🔒 Offline",
        "offline_banner": "🔒 Semua berjalan secara lokal di komputer Anda, tanpa internet",
        "drop_title": "Taruh file spreadsheet atau dataset di sini",
        "drop_subtitle": "Didukung: .xlsx, .csv, .tsv, .parquet (file makro diblokir)",
        "choose_file": "Pilih File",
        "try_sample": "Coba Dataset Contoh (500 baris)",
        "data_source": "SUMBER DATA",
        "open_another": "Ganti File",
        "quality_heading": "KUALITAS DATA",
        "columns_heading": "KOLOM (klik untuk sisipkan)",
        "enter_command": "Tulis perintah",
        "add_step": "+ Tambah langkah",
        "examples_label": "Contoh cepat:",
        "understand_heading": "SAYA PAHAM",
        "understand_idle": "Ketik perintah atau pilih contoh untuk melihat pratinjau.",
        "which_column": "Kolom mana yang Anda maksud?",
        "preview_heading": "PRATINJAU",
        "preview_rows_cap": "Menampilkan maks 20 baris pertama (kolom sensitif disamarkan)",
        "cancel": "Batal",
        "save_recipe": "Simpan Resep",
        "run": "▶ Jalankan",
        "running_stage": "Menjalankan pipeline secara aman di worker Rust...",
        "results_heading": "RINGKASAN HASIL",
        "open_file": "Buka File",
        "open_folder": "Buka Folder",
        "process_another": "Proses File Lain",
        "recipes_heading": "Alur Kerja Bertanda Tangan (.rfr)",
        "recipes_refresh": "Muat Ulang",
        "recipes_keygen": "Buat Kunci",
        "recipes_verify_key": "Kunci verifikasi (hex atau path file):",
        "recipe_run": "Jalankan Resep",
        "recipe_verify": "Verifikasi",
        "recipe_delete": "Hapus",
        "history_heading": "Riwayat Audit Anti-Ubah",
        "verify_integrity": "Verifikasi Integritas Log",
        "integrity_ok": "✅ Rantai hash audit utuh",
        "integrity_bad": "⛔ Manipulasi terdeteksi pada log audit!",
        "settings_heading": "Keamanan, Ruang Kerja & Tampilan",
        "save_settings": "Simpan Pengaturan Kebijakan",
        "admin_only_note": "Peran Admin diperlukan untuk mengubah kebijakan keamanan.",
        "help_title": "Kamus Perintah & Pintasan Rowforge (F1)",
        "copy_outside_prompt": (
            "File ini berada di luar folder workspace yang diizinkan.\n\n"
            "Salin file kerja ke dalam workspace/input?"
        ),
        "large_export_prompt": "Perintah ini mengekspor data besar atau sensitif. Lanjutkan?",
        "undo_ok": "Eksekusi terakhir dibatalkan dan file output dihapus.",
        "undo_none": "Tidak ada file output yang aman untuk dibatalkan.",
    },
}


def tr(lang: str, key: str) -> str:
    """Translate a GUI string key cleanly into `en` or `id`."""
    bucket = _STRINGS["id"] if lang == "id" else _STRINGS["en"]
    return bucket.get(key, _STRINGS["en"].get(key, key))


def translate_friendly_error(raw: str, lang: str) -> str:
    """Turn low-level Rust error text into user-friendly plain guidance."""
    lower = raw.lower()
    if "macro-enabled" in lower or ".xlsm" in lower or ".xlsb" in lower:
        return (
            "File ber-makro (.xlsm/.xlsb) diblokir demi keamanan. Simpan ulang sebagai .xlsx."
            if lang == "id"
            else "Macro-enabled files are blocked for security. Re-save as .xlsx."
        )
    if "outside configured input_dirs" in lower:
        return (
            "File berada di luar folder input yang diizinkan. "
            "Salin ke folder workspace/input terlebih dahulu."
            if lang == "id"
            else (
                "This file is outside your workspace input folders. "
                "Copy it into workspace/input first."
            )
        )
    if "admin" in lower or "permission" in lower or "export disabled" in lower:
        return (
            f"Akses dibatasi oleh peran kebijakan saat ini: {raw}"
            if lang == "id"
            else f"Action blocked by active role permissions: {raw}"
        )
    return raw


def suggest_example_commands(
    source_name: str,
    columns: list[dict[str, Any]],
    lang: str,
) -> list[tuple[str, str]]:
    """Build dynamic Try Examples chips from active dataset column metadata."""
    col_names = [str(c.get("name", "")) for c in columns if c.get("name")]
    if not source_name or not col_names:
        return []

    first_col = col_names[0]
    date_col = next(
        (str(c["name"]) for c in columns if "date" in str(c.get("inferred_type", "")).lower()),
        next((n for n in col_names if "date" in n.lower() or "tgl" in n.lower()), None),
    )
    text_col = next(
        (
            str(c["name"])
            for c in columns
            if str(c.get("inferred_type", "")).lower() == "text"
            and str(c["name"]).lower() not in {"nik", "national_id", "email", "phone", "no_hp"}
        ),
        first_col,
    )

    if lang == "id":
        chips: list[tuple[str, str]] = [
            (
                f"Hapus duplikat ({first_col})",
                f"hapus duplikat berdasarkan {first_col} "
                f'dari "{source_name}" simpan ke "bersih.xlsx"',
            ),
            (
                f"Rapikan teks ({text_col})",
                f'rapikan trim {text_col} dari "{source_name}" simpan ke "rapi.csv"',
            ),
            (
                f"Urutkan ({first_col})",
                f'urutkan {first_col} naik dari "{source_name}" simpan ke "terurut.csv"',
            ),
        ]
        if date_col:
            chips.append(
                (
                    f"Pisah per tahun ({date_col})",
                    f'pisah "{source_name}" per tahun kolom {date_col} simpan ke "per_tahun.xlsx"',
                )
            )
        return chips

    chips = [
        (
            f"Deduplicate ({first_col})",
            f'remove duplicates by {first_col} from "{source_name}" save to "deduped.xlsx"',
        ),
        (
            f"Clean & trim ({text_col})",
            f'clean trim {text_col} from "{source_name}" save to "clean.csv"',
        ),
        (
            f"Sort ({first_col})",
            f'from "{source_name}" sort by {first_col} asc save to "sorted.csv"',
        ),
    ]
    if date_col:
        chips.append(
            (
                f"Split by year ({date_col})",
                f'split "{source_name}" by year column {date_col} save to "by_year.xlsx"',
            )
        )
    return chips


HELP_DICTIONARY_HTML = {
    "en": """
    <h3>Command Examples</h3>
    <ul>
      <li><code>from "staff.csv" filter status = "inactive" save to "out.xlsx"</code></li>
      <li><code>remove duplicates by nik, sort by name asc
          from "staff.csv" save to "clean.xlsx"</code></li>
      <li><code>split "staff.csv" by year column join_date
          from 2018 to 2024 save to "years.xlsx"</code></li>
      <li><code>clean normalize date join_date from "staff.csv" save to "norm.csv"</code></li>
      <li><code>merge folder "branches/" into one, summarize count id by city
          save to "summary.xlsx"</code></li>
    </ul>
    <h3>Keyboard Shortcuts</h3>
    <ul>
      <li><b>Ctrl+O</b>: Choose input file</li>
      <li><b>Ctrl+Enter</b>: Run command</li>
      <li><b>Ctrl+L</b>: Focus command box</li>
      <li><b>Ctrl+S</b>: Save command as signed recipe (.rfr)</li>
      <li><b>Ctrl+Z</b>: Undo last run (delete unconsumed output)</li>
      <li><b>Ctrl+H</b>: Open History tab</li>
      <li><b>F1</b>: Open this Help &amp; Command Dictionary</li>
      <li><b>Esc</b>: Cancel running task / close dialog</li>
    </ul>
    """,
    "id": """
    <h3>Contoh Perintah</h3>
    <ul>
      <li><code>dari "staff.csv" filter status = "inactive" simpan ke "hasil.xlsx"</code></li>
      <li><code>hapus duplikat berdasarkan nik, urutkan nama naik
          dari "staff.csv" simpan ke "bersih.xlsx"</code></li>
      <li><code>pisah "staff.csv" per tahun kolom join_date
          dari 2018 sampai 2024 simpan ke "tahun.xlsx"</code></li>
      <li><code>rapikan tanggal join_date dari "staff.csv" simpan ke "rapi.csv"</code></li>
      <li><code>gabung folder "cabang/" jadi satu, ringkas hitung id per kota
          simpan ke "ringkas.xlsx"</code></li>
    </ul>
    <h3>Pintasan Keyboard</h3>
    <ul>
      <li><b>Ctrl+O</b>: Pilih file input</li>
      <li><b>Ctrl+Enter</b>: Jalankan perintah</li>
      <li><b>Ctrl+L</b>: Fokus ke kotak perintah</li>
      <li><b>Ctrl+S</b>: Simpan perintah menjadi resep (.rfr)</li>
      <li><b>Ctrl+Z</b>: Batalkan eksekusi terakhir</li>
      <li><b>Ctrl+H</b>: Buka tab Riwayat</li>
      <li><b>F1</b>: Buka Kamus Perintah &amp; Pintasan ini</li>
      <li><b>Esc</b>: Batalkan proses / tutup dialog</li>
    </ul>
    """,
}
