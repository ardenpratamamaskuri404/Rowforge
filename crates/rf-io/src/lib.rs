#![forbid(unsafe_code)]

//! Hardened file I/O crate for Rowforge:
//! - `inspect`: pre-flight size, extension, macro, and ZIP/XML bomb checks
//! - `quality`: data quality profiling, regional date parsing, BiDi checks, formula sanitization
//! - `read`: hardened CSV, TSV, XLSX, and Parquet readers backed by Apache Arrow `RecordBatch`es
//! - `write`: atomic, formula-safe CSV, TSV, XLSX (styled + `"Process Notes"`), and Parquet writers

pub mod errors;
pub mod inspect;
pub mod quality;
pub mod read;
pub mod write;

pub use errors::IoError;
pub use inspect::{inspect_input_file, FileFormat, InputMetadata};
pub use quality::{
    ensure_no_bidi, parse_flexible_date, sanitize_formula_cell, ColumnQuality, InferredType,
    QualityReport,
};
pub use read::{read_table, LoadedTable};
pub use write::{
    write_multi_sheet_xlsx, write_split_folder, write_table, ProcessNotes, WriteSummary,
};

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::io::Write;
    use std::path::Path;

    use calamine::{open_workbook, Data, Reader, Xlsx};
    use rf_security::{PathGuard, Policy};
    use tempfile::TempDir;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use super::*;

    const EXAMPLE_POLICY: &str = include_str!("../../../policy.example.toml");

    fn setup_workspace() -> (TempDir, Policy, PathGuard) {
        let root = TempDir::new().unwrap();
        let in_dir = root.path().join("data");
        let out_dir = root.path().join("output");
        std::fs::create_dir_all(&in_dir).unwrap();
        std::fs::create_dir_all(&out_dir).unwrap();

        let toml_str = EXAMPLE_POLICY
            .replace("./data", &in_dir.to_string_lossy().replace('\\', "/"))
            .replace("./output", &out_dir.to_string_lossy().replace('\\', "/"))
            .replace(
                "./recipes",
                &root
                    .path()
                    .join("recipes")
                    .to_string_lossy()
                    .replace('\\', "/"),
            );

        let policy = Policy::from_toml_str(&toml_str).unwrap();
        let guard = PathGuard::new(
            &policy.workspace.input_dirs,
            &policy.workspace.output_dir,
            policy.files.allow_symlinks,
            policy.files.block_unc_paths,
        )
        .unwrap();

        (root, policy, guard)
    }

    #[test]
    fn formula_prefixes_are_sanitized() {
        assert_eq!(
            sanitize_formula_cell("=HYPERLINK(\"http://x\")"),
            "'=HYPERLINK(\"http://x\")"
        );
        assert_eq!(
            sanitize_formula_cell("+cmd|'/C calc'!A0"),
            "'+cmd|'/C calc'!A0"
        );
        assert_eq!(sanitize_formula_cell("-2+3"), "'-2+3");
        assert_eq!(sanitize_formula_cell("@SUM(1,2)"), "'@SUM(1,2)");
        assert_eq!(sanitize_formula_cell("\t=1"), "'\t=1");
        assert_eq!(sanitize_formula_cell("\r=1"), "'\r=1");
        assert_eq!(sanitize_formula_cell("normal text"), "normal text");
    }

    #[test]
    fn regional_and_indonesian_dates_parse() {
        assert_eq!(parse_flexible_date("2020-12-31"), Some((2020, 12, 31)));
        assert_eq!(parse_flexible_date("31/12/2020"), Some((2020, 12, 31)));
        assert_eq!(parse_flexible_date("31 Dec 2020"), Some((2020, 12, 31)));
        assert_eq!(parse_flexible_date("31 Des 2020"), Some((2020, 12, 31)));
        assert_eq!(parse_flexible_date("17 Agu 1945"), Some((1945, 8, 17)));
    }

    #[test]
    fn zip_bomb_exceeding_decompress_ratio_is_rejected() {
        let (root, policy, guard) = setup_workspace();
        let bomb_path = root.path().join("data").join("bomb.xlsx");

        // 512 KB of repeated zeros compresses under 1 KB -> ratio > 500x (> policy limit 50x)
        let file = std::fs::File::create(&bomb_path).unwrap();
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("xl/worksheets/sheet1.xml", opts).unwrap();
        zip.write_all(&vec![b'0'; 512 * 1024]).unwrap();
        zip.finish().unwrap();

        let err = inspect_input_file(&bomb_path, &policy, &guard).unwrap_err();
        assert!(matches!(err, IoError::ZipBombDetected(_)));
    }

    #[test]
    fn xlsm_and_disguised_vba_macros_are_blocked() {
        let (root, policy, guard) = setup_workspace();

        let xlsm_path = root.path().join("data").join("macros.xlsm");
        std::fs::write(&xlsm_path, b"dummy").unwrap();
        let err = inspect_input_file(&xlsm_path, &policy, &guard).unwrap_err();
        assert!(matches!(err, IoError::MacroBlocked(_)));

        let disguised_xlsx = root.path().join("data").join("sneaky.xlsx");
        let file = std::fs::File::create(&disguised_xlsx).unwrap();
        let mut zip = ZipWriter::new(file);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file("xl/vbaProject.bin", opts).unwrap();
        zip.write_all(b"vba payload").unwrap();
        zip.finish().unwrap();

        let err2 = inspect_input_file(&disguised_xlsx, &policy, &guard).unwrap_err();
        assert!(matches!(err2, IoError::MacroBlocked(_)));
    }

    #[test]
    fn path_traversal_and_unc_and_bidi_are_rejected() {
        let (root, policy, guard) = setup_workspace();

        let outside = root.path().join("secret.csv");
        std::fs::write(&outside, "a,b\n1,2\n").unwrap();
        let traversal = root.path().join("data").join("..").join("secret.csv");
        assert!(matches!(
            read_table(&traversal, &policy, &guard, None),
            Err(IoError::Security(_))
        ));

        assert!(matches!(
            read_table(Path::new(r"\\evil\share\data.csv"), &policy, &guard, None),
            Err(IoError::Security(_))
        ));

        let bidi_csv = root.path().join("data").join("bidi.csv");
        std::fs::write(&bidi_csv, "name\nAlice\u{202E}txt\n").unwrap();
        assert!(matches!(
            read_table(&bidi_csv, &policy, &guard, None),
            Err(IoError::BidiControlDetected(_))
        ));
    }

    #[test]
    fn csv_to_xlsx_sanitizes_formulas_and_writes_process_notes() {
        let (root, policy, guard) = setup_workspace();
        let in_csv = root.path().join("data").join("employees.csv");
        std::fs::write(
            &in_csv,
            "name,status,joined,note,salary\n\
             Alice,active,2020-01-15,\"=HYPERLINK(\"\"http://evil.local\"\")\",5000\n\
             Bob,inactive,31 Des 2021,\"+cmd|'/C calc'!A0\",6500.5\n\
             Alice,active,2020-01-15,\"=HYPERLINK(\"\"http://evil.local\"\")\",5000\n",
        )
        .unwrap();

        let loaded = read_table(&in_csv, &policy, &guard, None).unwrap();
        assert_eq!(loaded.quality.row_count, 3);
        assert_eq!(loaded.quality.column_count, 5);
        assert_eq!(loaded.quality.duplicate_row_count, 1);
        assert_eq!(loaded.quality.columns[3].formula_like_count, 3);

        let out_xlsx = root.path().join("output").join("clean.xlsx");
        let notes = ProcessNotes::new(
            "convert employees.csv to clean.xlsx",
            vec!["employees.csv".to_owned()],
            loaded.total_rows(),
            loaded.total_rows(),
        );
        let summary = write_table(&loaded, &out_xlsx, &policy, &guard, &notes).unwrap();
        assert_eq!(summary.rows_written, 3);
        assert_eq!(summary.sheets_written, 1);
        assert_eq!(summary.sanitized_cells, 3);

        // Ensure no leftover .tmp files remain in output_dir
        let leftovers: Vec<_> = std::fs::read_dir(root.path().join("output"))
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
            .collect();
        assert!(leftovers.is_empty());

        // Read back with calamine and verify formula cells are neutralized strings + Process Notes sheet exists
        let mut wb: Xlsx<_> = open_workbook(&out_xlsx).unwrap();
        let sheets = wb.sheet_names();
        assert!(sheets.contains(&"Data".to_owned()));
        assert!(sheets.contains(&"Process Notes".to_owned()));

        let data_range = wb.worksheet_range("Data").unwrap();
        let rows: Vec<Vec<Data>> = data_range.rows().map(<[Data]>::to_vec).collect();
        assert_eq!(rows.len(), 4); // 1 header + 3 data rows
        assert_eq!(
            rows[1][3],
            Data::String("'=HYPERLINK(\"http://evil.local\")".to_owned())
        );
        assert_eq!(rows[2][3], Data::String("'+cmd|'/C calc'!A0".to_owned()));

        // Also test round-trip reading of the generated XLSX & Parquet & CSV
        let out_parquet = root.path().join("output").join("clean.parquet");
        let pq_summary = write_table(&loaded, &out_parquet, &policy, &guard, &notes).unwrap();
        assert_eq!(pq_summary.rows_written, 3);

        let in_parquet = root.path().join("data").join("clean_copy.parquet");
        std::fs::copy(&out_parquet, &in_parquet).unwrap();
        let reloaded_pq = read_table(&in_parquet, &policy, &guard, None).unwrap();
        assert_eq!(reloaded_pq.total_rows(), 3);
    }

    #[test]
    fn mixed_type_column_is_flagged_and_preserved_as_text() {
        let (root, policy, guard) = setup_workspace();
        let in_tsv = root.path().join("data").join("mixed.tsv");
        std::fs::write(&in_tsv, "id\tcode\n1\t100\n2\tABC\n3\t300\n").unwrap();

        let loaded = read_table(&in_tsv, &policy, &guard, None).unwrap();
        assert_eq!(loaded.quality.columns[1].inferred_type, InferredType::Mixed);
        assert_eq!(loaded.quality.columns[1].mixed_type_count, 1);
        assert!(!loaded.quality.warnings.is_empty());
        let preview = loaded.preview_rows(10).unwrap();
        assert_eq!(preview[1][1], "ABC");
    }

    #[test]
    fn xlsx_writes_hidden_watermark_when_enabled() {
        let (root, policy, guard) = setup_workspace();
        let in_csv = root.path().join("data").join("sales.csv");
        std::fs::write(&in_csv, "id,amount\n1,500\n").unwrap();

        let loaded = read_table(&in_csv, &policy, &guard, None).unwrap();
        let out_xlsx = root.path().join("output").join("watermarked.xlsx");
        let notes = ProcessNotes::new(
            "from sales.csv save to watermarked.xlsx",
            vec!["sales.csv".to_owned()],
            1,
            1,
        )
        .with_security_context(policy.roles.active_role.as_str(), true);

        write_table(&loaded, &out_xlsx, &policy, &guard, &notes).unwrap();
        let mut wb: Xlsx<_> = open_workbook(&out_xlsx).unwrap();
        assert!(wb.sheet_names().contains(&"_rf_watermark".to_owned()));

        let wm = wb.worksheet_range("_rf_watermark").unwrap();
        let rows: Vec<Vec<Data>> = wm.rows().map(<[Data]>::to_vec).collect();
        assert_eq!(rows[0][0], Data::String("job_id".to_owned()));
        assert_eq!(rows[1][1], Data::String("operator".to_owned()));

        // Verify workbook.xml marks `_rf_watermark` as hidden
        let archive_file = std::fs::File::open(&out_xlsx).unwrap();
        let mut archive = zip::ZipArchive::new(archive_file).unwrap();
        let mut workbook_xml = String::new();
        std::io::Read::read_to_string(
            &mut archive.by_name("xl/workbook.xml").unwrap(),
            &mut workbook_xml,
        )
        .unwrap();
        assert!(workbook_xml.contains("name=\"_rf_watermark\""));
        assert!(workbook_xml.contains("state=\"hidden\""));
    }

    #[test]
    fn reader_fuzz_corpus_never_panics_on_corrupted_csv_or_xlsx_bytes() {
        let (root, policy, guard) = setup_workspace();
        let malformed_csvs: [&[u8]; 6] = [
            b"",
            b"\xFF\xFE\x00\x00bad-utf8",
            b"a,b,c\n\"unterminated,2,3\n4,5,6,7,8\n",
            b"col1,col2\n=1+1,\r\n\0\0\0",
            b"h1\nh2,h3\n\n\n",
            b"a,b\n1,\"nested \"\"quotes\"\"\"\"\n",
        ];

        for (idx, payload) in malformed_csvs.iter().enumerate() {
            let p = root.path().join("data").join(format!("fuzz_{idx}.csv"));
            std::fs::write(&p, payload).unwrap();
            let _ = read_table(&p, &policy, &guard, None);
        }

        let malformed_zips: [&[u8]; 4] = [
            b"not a zip at all",
            b"PK\x03\x04\x00\x00\x00truncated",
            b"\x00\x00\x00\x00",
            b"PK\x05\x06\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00",
        ];
        for (idx, payload) in malformed_zips.iter().enumerate() {
            let p = root.path().join("data").join(format!("fuzz_{idx}.xlsx"));
            std::fs::write(&p, payload).unwrap();
            let _ = inspect_input_file(&p, &policy, &guard);
            let _ = read_table(&p, &policy, &guard, None);
        }
    }
}
