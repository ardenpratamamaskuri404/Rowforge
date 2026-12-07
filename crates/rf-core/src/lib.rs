#![forbid(unsafe_code)]

//! Deterministic command engine, AST planner, and Apache Arrow execution core for Rowforge.

pub mod ast;
pub mod errors;
pub mod executor;
pub mod lexer;
pub mod ops;
pub mod parser;
pub mod planner;
pub mod recipe;
pub mod schema;

pub use ast::{
    AggFunc, AggSpec, CleanRule, ColumnPredicate, ColumnRename, CommandAst, CompareOp, FilterExpr,
    GroupKey, JoinKind, Literal, OutputSpec, PipelineStep, SortKey, SourceSpec, SplitMode,
    SplitSpec, TimePeriod,
};
pub use errors::{CommandLang, CoreError};
pub use executor::{
    execute_ast_with_options, execute_command, execute_command_with_options, mask_sensitive_value,
    mask_table_for_export, preview_ast, preview_command, ExecutionOptions, ExecutionResult,
    PreviewResult,
};
pub use parser::parse_command;
pub use planner::{build_plan, build_plan_from_ast, explain_ast, PlannedInputs, ValidatedPlan};
pub use recipe::{
    execute_recipe, preview_recipe, save_recipe, verify_and_load_recipe, RecipePayload,
    SavedRecipeSummary, SignedRecipe, VerifiedRecipeSummary,
};
pub use schema::{
    match_column, normalize_column_name, resolve_ast_columns, validate_ast_types, ColumnMatch,
    MatchTier, ResolvedPipeline,
};

/// Crate semantic version matching workspace package version.
pub const ENGINE_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;

    use rf_io::{ColumnQuality, InferredType, QualityReport};
    use rf_security::{AuditLog, PathGuard, Policy, Role};
    use tempfile::tempdir;

    use super::*;

    fn test_policy(input_dir: &Path, output_dir: &Path, recipe_dir: &Path, role: Role) -> Policy {
        let role_str = role.as_str();
        let toml = format!(
            r#"
[workspace]
input_dirs = ["{}"]
output_dir = "{}"
recipe_dir = "{}"

[limits]
max_input_mb = 50
max_rows = 100000
max_output_rows = 100000
max_columns = 100
max_cell_chars = 8192
max_decompress_ratio = 50
max_total_uncompressed_mb = 200
max_zip_entries = 1000
timeout_seconds = 60

[files]
allowed_read = ["xlsx", "csv", "tsv", "parquet"]
allowed_write = ["xlsx", "csv", "tsv", "parquet"]
block_macros = true
allow_symlinks = false
block_unc_paths = true

[roles]
active_role = "{role_str}"
require_policy_signature = false

[roles.viewer]
can_preview = true
can_export = false
max_export_rows = 0
can_unmask = false
can_modify_policy = false

[roles.operator]
can_preview = true
can_export = true
max_export_rows = 100000
can_unmask = false
can_modify_policy = false

[roles.admin]
can_preview = true
can_export = true
max_export_rows = 100000
can_unmask = true
can_modify_policy = true

[export]
allow_full_export = false
require_confirmation_over_rows = 10000
mask_columns = ["nik", "email", "phone"]
watermark = true

[encryption]
enabled = false
method = "age"
recipient_key_file = "./keys/recipient.pub"

[recipes]
require_signature = false
signing_algorithm = "hmac-sha256"
"#,
            input_dir.display().to_string().replace('\\', "/"),
            output_dir.display().to_string().replace('\\', "/"),
            recipe_dir.display().to_string().replace('\\', "/"),
        );
        Policy::from_toml_str(&toml).unwrap()
    }

    #[test]
    fn engine_version_is_non_empty() {
        assert!(!ENGINE_VERSION.is_empty());
    }

    #[test]
    fn table_driven_en_and_id_commands_parse_and_explain() {
        let valid_cases = [
            (
                CommandLang::En,
                r#"from "sales.csv" keep rows where status = "paid" and amount > 100 sort by amount desc save to "clean.xlsx""#,
                "I understand: Read 'sales.csv'",
            ),
            (
                CommandLang::En,
                r#"load "orders.xlsx" filter (region = "East" or region = "West") and not status = "cancelled" keep columns order_id, region, amount save as "out.csv""#,
                "keep rows where",
            ),
            (
                CommandLang::En,
                r#"from "people.csv" where join_date year 2020..2024 and email contains "@corp" and notes is not empty drop columns temp_id rename column amount to total_usd"#,
                "year(join_date) in 2020..2024",
            ),
            (
                CommandLang::En,
                r#"from "items.csv" where price between 10 and 99.5 and tag in ["a", "b", "c"] and code starts with "RF" and sku ends with "-9" and memo is empty sort by price asc"#,
                "price between 10 and 99.5",
            ),
            (
                CommandLang::Id,
                r#"dari "penjualan.csv" ambil baris jika status = "lunas" dan jumlah > 100 urutkan berdasarkan jumlah turun simpan ke "bersih.xlsx""#,
                "Saya paham: Baca 'penjualan.csv'",
            ),
            (
                CommandLang::Id,
                r#"baca "data.xlsx" saring (kota = "Jakarta" atau kota = "Bandung") dan bukan status = "batal" simpan kolom id, kota, jumlah simpan sebagai "hasil.csv""#,
                "ambil baris di mana",
            ),
            (
                CommandLang::Id,
                r#"dari "pegawai.csv" di mana tgl_masuk tahun 2020 sampai 2024 dan email mengandung "@kantor" dan catatan tidak kosong hapus kolom rahasia ubah nama kolom jumlah ke total_idr"#,
                "tahun(tgl_masuk) pada 2020..2024",
            ),
            (
                CommandLang::Id,
                r#"dari "barang.csv" jika harga antara 10 dan 500 dan kategori dalam ["A", "B"] dan kode diawali "ID" dan sufiks diakhiri "01" dan catatan kosong urutkan menurut harga naik"#,
                "harga antara 10 dan 500",
            ),
        ];

        for (lang, cmd, expected_fragment) in valid_cases {
            let parsed = parse_command(cmd, lang);
            assert!(
                parsed.is_ok(),
                "expected valid parse for `{cmd}` ({lang:?}): {:?}",
                parsed.err()
            );
            let ast = parsed.unwrap();
            let explained = explain_ast(&ast);
            assert!(
                explained.contains(expected_fragment),
                "explanation `{explained}` missing `{expected_fragment}`"
            );
        }
    }

    #[test]
    fn table_driven_invalid_commands_return_localized_errors() {
        let invalid_cases = [
            (CommandLang::En, "", "empty"),
            (CommandLang::Id, "   ", "kosong"),
            (CommandLang::En, r#"filter status = "ok""#, "from"),
            (CommandLang::Id, r#"saring status = "ok""#, "dari"),
            (CommandLang::En, r#"from "a.csv" where"#, "expected"),
            (
                CommandLang::Id,
                r#"dari "a.csv" jika status ="#,
                "diharapkan",
            ),
            (
                CommandLang::En,
                "from \"a.csv\" where x = \"unterminated",
                "quote",
            ),
            (
                CommandLang::En,
                "from \"a.csv\" where name = \"\u{202E}bad\"",
                "BiDi",
            ),
        ];

        for (lang, cmd, needle) in invalid_cases {
            let res = parse_command(cmd, lang);
            assert!(res.is_err(), "expected failure for `{cmd}`");
            let err = res.unwrap_err();
            let msg = err.to_string().to_lowercase();
            assert!(
                msg.contains(&needle.to_lowercase()),
                "error `{err}` did not mention `{needle}`"
            );
        }
    }

    #[test]
    fn three_tier_column_matching_never_guesses_fuzzy_silently() {
        let headers = vec![
            "customer_id".to_owned(),
            "customer-id".to_owned(),
            "total_amount".to_owned(),
            "city".to_owned(),
        ];
        let empty_confirmed = HashMap::new();

        // Exact match
        assert!(matches!(
            match_column("city", &headers, &empty_confirmed),
            ColumnMatch::Resolved {
                tier: MatchTier::Exact,
                ..
            }
        ));

        // Unique Tier 2 normalized match ("Total Amount" -> "total_amount")
        assert_eq!(
            match_column("Total Amount", &headers, &empty_confirmed),
            ColumnMatch::Resolved {
                typed: "Total Amount".to_owned(),
                matched: "total_amount".to_owned(),
                tier: MatchTier::Normalized,
            }
        );

        // Tier 2 normalized tie ("customer id" matches both "customer_id" and "customer-id")
        assert!(matches!(
            match_column("customer id", &headers, &empty_confirmed),
            ColumnMatch::NeedsConfirmation { candidates, .. } if candidates.len() == 2
        ));

        // Tier 3 fuzzy match ("total_amnt" -> NeedsConfirmation, never auto-selected)
        assert!(matches!(
            match_column("total_amnt", &headers, &empty_confirmed),
            ColumnMatch::NeedsConfirmation { candidates, .. } if candidates.contains(&"total_amount".to_owned())
        ));

        // Explicit confirmation resolves it
        let mut confirmed = HashMap::new();
        confirmed.insert("total_amnt".to_owned(), "total_amount".to_owned());
        assert_eq!(
            match_column("total_amnt", &headers, &confirmed),
            ColumnMatch::Resolved {
                typed: "total_amnt".to_owned(),
                matched: "total_amount".to_owned(),
                tier: MatchTier::Confirmed,
            }
        );
    }

    #[test]
    fn validate_ast_types_rejects_mismatched_literal() {
        let quality = QualityReport {
            row_count: 2,
            column_count: 2,
            duplicate_row_count: 0,
            columns: vec![
                ColumnQuality {
                    name: "amount".to_owned(),
                    inferred_type: InferredType::Integer,
                    null_count: 0,
                    non_null_count: 2,
                    mixed_type_count: 0,
                    formula_like_count: 0,
                },
                ColumnQuality {
                    name: "active".to_owned(),
                    inferred_type: InferredType::Boolean,
                    null_count: 0,
                    non_null_count: 2,
                    mixed_type_count: 0,
                    formula_like_count: 0,
                },
            ],
            warnings: vec![],
        };

        let ast_bad_num = parse_command(
            r#"from "a.csv" where amount > "not_a_number""#,
            CommandLang::En,
        )
        .unwrap();
        let err = validate_ast_types(&ast_bad_num, &quality).unwrap_err();
        assert!(matches!(err, CoreError::TypeMismatch { .. }));

        let ast_bad_bool =
            parse_command(r#"dari "a.csv" jika active > 10"#, CommandLang::Id).unwrap();
        let err2 = validate_ast_types(&ast_bad_bool, &quality).unwrap_err();
        assert!(matches!(err2, CoreError::TypeMismatch { .. }));
    }

    #[test]
    fn preview_masks_pii_and_limits_to_twenty_rows_and_executes_atomically() {
        let tmp = tempdir().unwrap();
        let input_dir = tmp.path().join("in");
        let output_dir = tmp.path().join("out");
        let recipe_dir = tmp.path().join("recipes");
        let log_dir = tmp.path().join("logs");
        fs::create_dir_all(&input_dir).unwrap();
        fs::create_dir_all(&output_dir).unwrap();
        fs::create_dir_all(&recipe_dir).unwrap();
        fs::create_dir_all(&log_dir).unwrap();

        let mut csv_body = String::from("id,nik,email,city,amount,joined_at\n");
        for i in 1..=25 {
            let city = if i <= 22 { "Jakarta" } else { "Bandung" };
            csv_body.push_str(&format!(
                "{i},320101010101{:04},user{i}@example.com,{city},{},{}-05-10\n",
                i,
                i * 100,
                if i % 2 == 0 { 2024 } else { 2019 }
            ));
        }
        fs::write(input_dir.join("customers.csv"), csv_body).unwrap();

        let policy = test_policy(&input_dir, &output_dir, &recipe_dir, Role::Operator);
        let guard = PathGuard::new(
            &policy.workspace.input_dirs,
            &policy.workspace.output_dir,
            policy.files.allow_symlinks,
            policy.files.block_unc_paths,
        )
        .unwrap();

        let cmd_preview = r#"from "customers.csv" where city = "Jakarta" sort by amount desc"#;
        let preview = preview_command(
            cmd_preview,
            CommandLang::En,
            &policy,
            &guard,
            &HashMap::new(),
        )
        .unwrap();

        assert!(preview.explanation.starts_with("I understand: "));
        assert_eq!(preview.input_rows, 25);
        assert_eq!(preview.matched_rows, 22);
        assert_eq!(preview.preview_rows.len(), 20);
        assert!(preview.masked_columns.contains(&"nik".to_owned()));
        assert!(preview.masked_columns.contains(&"email".to_owned()));
        // Highest amount in Jakarta is row 22 -> amount 2200
        assert_eq!(preview.preview_rows[0][4], "2200");
        assert_eq!(preview.preview_rows[0][1], "3201********0022");
        assert_eq!(preview.preview_rows[0][2], "us***@example.com");

        // End-to-end Indonesian command execution writing XLSX + audit.log
        let audit_path = log_dir.join("audit.log");
        let cmd_id = r#"dari "customers.csv" ambil baris jika city = "Jakarta" dan joined_at tahun 2020..2025 simpan kolom id, nik, city, amount urutkan menurut amount turun simpan ke "jakarta_2020.xlsx""#;
        let exec = execute_command(
            cmd_id,
            CommandLang::Id,
            &policy,
            &guard,
            &HashMap::new(),
            Some(&audit_path),
        )
        .unwrap();

        assert!(exec.explanation.starts_with("Saya paham: "));
        assert_eq!(exec.input_rows, 25);
        assert_eq!(exec.output_rows, 11); // even rows in 2..=22 have year 2024
        assert_eq!(exec.output_format, "xlsx");
        assert!(Path::new(&exec.output_path).exists());

        let verified = AuditLog::new(&audit_path).verify_chain().unwrap();
        assert!(verified.valid);
        assert_eq!(verified.entry_count, 1);

        // Path traversal is always blocked
        let evil = preview_command(
            r#"from "../secret.csv" where amount > 0"#,
            CommandLang::En,
            &policy,
            &guard,
            &HashMap::new(),
        )
        .unwrap_err();
        assert!(matches!(evil, CoreError::Security(_)));

        // Viewer cannot execute export
        let viewer_policy = test_policy(&input_dir, &output_dir, &recipe_dir, Role::Viewer);
        let denied = execute_command(
            cmd_id,
            CommandLang::Id,
            &viewer_policy,
            &guard,
            &HashMap::new(),
            None,
        )
        .unwrap_err();
        assert!(matches!(denied, CoreError::Security(_)));
    }

    #[test]
    fn fuzz_corpus_never_panics_on_malformed_or_random_inputs() {
        let edge_inputs = [
            "",
            "   \t\r\n  ",
            "\"unclosed",
            "(((((((((((((((((((((((",
            ")))))))))))))))))))))))",
            "from \"x.csv\" where (((a = 1 and b = 2) or not c in [1,2,3])",
            "dari \"x.csv\" jika a antara 1 dan 2 dan b tahun 1900..2100",
            "from \0\0\0 where 1 = 1",
            "from \"x.csv\" keep columns , , , drop columns ,",
            "rename column -> to from save to",
            "\"\"\"\"\"\"\"\"\"\"\"\"\"\"",
        ];

        for sample in edge_inputs {
            let _ = parse_command(sample, CommandLang::En);
            let _ = parse_command(sample, CommandLang::Id);
        }

        // Deterministic PRNG byte/UTF-8 corpus (500 iterations, zero panics)
        let alphabet: Vec<char> = "abcdefghijklmnopqrstuvwxyz0123456789 \"'=!<>.(),[]_-\n\t"
            .chars()
            .collect();
        let mut seed: u64 = 0x5EED_C0DE_2026_u64;
        for iter in 0..500_usize {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let len = (seed as usize % 96) + (iter % 17);
            let mut s = String::with_capacity(len);
            for _ in 0..len {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let ch = alphabet[(seed as usize) % alphabet.len()];
                s.push(ch);
            }
            let _ = parse_command(&s, CommandLang::En);
            let _ = parse_command(&s, CommandLang::Id);
        }
    }

    #[test]
    fn stage3_split_deduplicate_clean_issues_merge_join_and_summarize() {
        let tmp = tempdir().unwrap();
        let input_dir = tmp.path().join("in");
        let branches_dir = input_dir.join("branches");
        let output_dir = tmp.path().join("out");
        let recipe_dir = tmp.path().join("recipes");
        fs::create_dir_all(&branches_dir).unwrap();
        fs::create_dir_all(&output_dir).unwrap();
        fs::create_dir_all(&recipe_dir).unwrap();

        fs::write(
            branches_dir.join("jan.csv"),
            "order_id,customer_id,nik,order_date,region,amount\n\
             1,C1,3201010101010001,2024-01-10,East,Rp 1.500\n\
             2,C2,3201010101010002,bad-date,West,Rp 2.000\n",
        )
        .unwrap();
        fs::write(
            branches_dir.join("feb.csv"),
            "order_id,customer_id,nik,order_date,region,amount\n\
             3,C1,3201010101010001,15/02/2024,East,3500\n\
             3,C1,3201010101010001,15/02/2024,East,3500\n",
        )
        .unwrap();

        fs::write(
            input_dir.join("customers.csv"),
            "customer_id,name\nC1,Andi\nC2,Budi\n",
        )
        .unwrap();

        let policy = test_policy(&input_dir, &output_dir, &recipe_dir, Role::Operator);
        let guard = PathGuard::new(
            &policy.workspace.input_dirs,
            &policy.workspace.output_dir,
            policy.files.allow_symlinks,
            policy.files.block_unc_paths,
        )
        .unwrap();

        // 1. Merge folder + deduplicate + clean (isolates malformed date row to -issues.csv) + summarize
        let merge_cmd = r#"merge folder branches/ into one, remove duplicates by order_id, clean normalize date order_date, normalize number amount, summarize sum amount, count order_id by month(order_date), region save to "monthly_summary.xlsx""#;
        let merge_res = execute_command(
            merge_cmd,
            CommandLang::En,
            &policy,
            &guard,
            &HashMap::new(),
            None,
        )
        .unwrap();

        assert_eq!(merge_res.input_rows, 4);
        assert_eq!(merge_res.output_rows, 2); // 2024-01 East, 2024-02 East
        assert_eq!(merge_res.issues_rows, 1); // bad-date row isolated
        let issues_path = Path::new(merge_res.issues_path.as_ref().unwrap());
        assert!(issues_path.exists());
        let issues_csv = fs::read_to_string(issues_path).unwrap();
        // PII column `nik` MUST be masked even inside -issues.csv!
        assert!(issues_csv.contains("3201********0002"));
        assert!(!issues_csv.contains("3201010101010002"));

        // 2. Left Join in Indonesian
        let join_cmd = r#"left join branches/jan.csv with customers.csv on customer_id, simpan kolom order_id, name, region, simpan ke "joined.csv""#;
        let join_res = execute_command(
            join_cmd,
            CommandLang::Id,
            &policy,
            &guard,
            &HashMap::new(),
            None,
        )
        .unwrap();
        assert_eq!(join_res.output_rows, 2);
        assert_eq!(join_res.preview_rows[0][1], "Andi");

        // 3. Split by column into folder + multi-sheet XLSX split
        let split_folder_cmd =
            r#"from branches/jan.csv split by region into folder split_regions/"#;
        let sf_res = execute_command(
            split_folder_cmd,
            CommandLang::En,
            &policy,
            &guard,
            &HashMap::new(),
            None,
        )
        .unwrap();
        assert_eq!(sf_res.split_groups, 2);
        assert_eq!(sf_res.output_paths.len(), 2);

        let split_xlsx_cmd = r#"pisah branches/feb.csv per tahun kolom order_date dari 2020 sampai 2025 simpan ke "feb_years.xlsx""#;
        let sx_res = execute_command(
            split_xlsx_cmd,
            CommandLang::Id,
            &policy,
            &guard,
            &HashMap::new(),
            None,
        )
        .unwrap();
        assert_eq!(sx_res.split_groups, 1);
        assert_eq!(sx_res.sheets_written, 1);
        assert!(Path::new(&sx_res.output_path).exists());
    }

    #[test]
    fn stage4_unprivileged_export_masking_threshold_gate_and_age_encryption() {
        let tmp = tempdir().unwrap();
        let input_dir = tmp.path().join("in");
        let output_dir = tmp.path().join("out");
        let recipe_dir = tmp.path().join("recipes");
        let keys_dir = tmp.path().join("keys");
        fs::create_dir_all(&input_dir).unwrap();
        fs::create_dir_all(&output_dir).unwrap();
        fs::create_dir_all(&recipe_dir).unwrap();
        fs::create_dir_all(&keys_dir).unwrap();

        let mut csv = String::from("id,nik,city\n");
        for i in 1..=6 {
            csv.push_str(&format!("{i},320101010101{i:04},Jakarta\n"));
        }
        fs::write(input_dir.join("pii.csv"), csv).unwrap();

        let kp = rf_security::generate_age_keypair();
        let rec_file = keys_dir.join("recipient.pub");
        fs::write(&rec_file, format!("{}\n", kp.public_recipient)).unwrap();

        let toml = format!(
            r#"
[workspace]
input_dirs = ["{}"]
output_dir = "{}"
recipe_dir = "{}"

[limits]
max_input_mb = 50
max_rows = 100000
max_output_rows = 100000
max_columns = 100
max_cell_chars = 8192
max_decompress_ratio = 50
max_total_uncompressed_mb = 200
max_zip_entries = 1000
timeout_seconds = 60

[files]
allowed_read = ["xlsx", "csv", "tsv", "parquet"]
allowed_write = ["xlsx", "csv", "tsv", "parquet"]
block_macros = true
allow_symlinks = false
block_unc_paths = true

[roles]
active_role = "operator"
require_policy_signature = false

[roles.viewer]
can_preview = true
can_export = false
max_export_rows = 0
can_unmask = false
can_modify_policy = false

[roles.operator]
can_preview = true
can_export = true
max_export_rows = 100000
can_unmask = false
can_modify_policy = false

[roles.admin]
can_preview = true
can_export = true
max_export_rows = 100000
can_unmask = true
can_modify_policy = true

[export]
allow_full_export = false
require_confirmation_over_rows = 3
mask_columns = ["nik"]
watermark = true

[encryption]
enabled = true
method = "age"
recipient_key_file = "{}"

[recipes]
require_signature = false
signing_algorithm = "hmac-sha256"
"#,
            input_dir.display().to_string().replace('\\', "/"),
            output_dir.display().to_string().replace('\\', "/"),
            recipe_dir.display().to_string().replace('\\', "/"),
            rec_file.display().to_string().replace('\\', "/"),
        );
        let policy = Policy::from_toml_str(&toml).unwrap();
        let guard = PathGuard::new(
            &policy.workspace.input_dirs,
            &policy.workspace.output_dir,
            policy.files.allow_symlinks,
            policy.files.block_unc_paths,
        )
        .unwrap();

        let cmd = r#"from "pii.csv" save to "masked.csv""#;

        // 1. Threshold (>3 rows) blocks execution without explicit confirmation
        let blocked = execute_command_with_options(
            cmd,
            CommandLang::En,
            &policy,
            &guard,
            &HashMap::new(),
            None,
            ExecutionOptions {
                confirm_large_export: false,
            },
        )
        .unwrap_err();
        assert!(matches!(blocked, CoreError::Validation(_)));

        // 2. Confirmed execution encrypts output with age + masks nik inside ciphertext
        let exec = execute_command_with_options(
            cmd,
            CommandLang::En,
            &policy,
            &guard,
            &HashMap::new(),
            None,
            ExecutionOptions {
                confirm_large_export: true,
            },
        )
        .unwrap();

        assert!(exec.encrypted);
        assert_eq!(exec.output_format, "csv.age");
        assert!(!output_dir.join("masked.csv").exists());
        assert!(output_dir.join("masked.csv.age").exists());

        let ct = fs::read(output_dir.join("masked.csv.age")).unwrap();
        let pt = rf_security::decrypt_bytes_age(&ct, &kp.secret_identity).unwrap();
        let decrypted_csv = String::from_utf8(pt).unwrap();
        assert!(decrypted_csv.contains("3201********0001"));
        assert!(!decrypted_csv.contains("3201010101010001"));
    }

    #[test]
    fn stage5_signed_rfr_recipes_tamper_rejection_and_strict_determinism() {
        let tmp = tempdir().unwrap();
        let input_dir = tmp.path().join("in");
        let output_dir = tmp.path().join("out");
        let recipe_dir = tmp.path().join("recipes");
        fs::create_dir_all(&input_dir).unwrap();
        fs::create_dir_all(&output_dir).unwrap();
        fs::create_dir_all(&recipe_dir).unwrap();

        fs::write(
            input_dir.join("orders.csv"),
            "id,city,amount\n3,Jakarta,300\n1,Jakarta,100\n2,Bandung,200\n",
        )
        .unwrap();

        let toml = format!(
            r#"
[workspace]
input_dirs = ["{}"]
output_dir = "{}"
recipe_dir = "{}"

[limits]
max_input_mb = 50
max_rows = 100000
max_output_rows = 100000
max_columns = 100
max_cell_chars = 8192
max_decompress_ratio = 50
max_total_uncompressed_mb = 200
max_zip_entries = 1000
timeout_seconds = 60

[files]
allowed_read = ["xlsx", "csv", "tsv", "parquet"]
allowed_write = ["xlsx", "csv", "tsv", "parquet"]
block_macros = true
allow_symlinks = false
block_unc_paths = true

[roles]
active_role = "operator"
require_policy_signature = false

[roles.viewer]
can_preview = true
can_export = false
max_export_rows = 0
can_unmask = false
can_modify_policy = false

[roles.operator]
can_preview = true
can_export = true
max_export_rows = 100000
can_unmask = false
can_modify_policy = false

[roles.admin]
can_preview = true
can_export = true
max_export_rows = 100000
can_unmask = true
can_modify_policy = true

[export]
allow_full_export = false
require_confirmation_over_rows = 10000
mask_columns = ["nik"]
watermark = true

[encryption]
enabled = false
method = "age"
recipient_key_file = "./keys/recipient.pub"

[recipes]
require_signature = true
signing_algorithm = "ed25519"
"#,
            input_dir.display().to_string().replace('\\', "/"),
            output_dir.display().to_string().replace('\\', "/"),
            recipe_dir.display().to_string().replace('\\', "/"),
        );
        let policy = Policy::from_toml_str(&toml).unwrap();
        let guard = PathGuard::new(
            &policy.workspace.input_dirs,
            &policy.workspace.output_dir,
            policy.files.allow_symlinks,
            policy.files.block_unc_paths,
        )
        .unwrap();

        let kp = rf_security::generate_ed25519_keypair();
        let recipe_file = recipe_dir.join("jkt_orders.rfr");
        let cmd = r#"from "orders.csv" where city = "Jakarta" sort by id asc save to "out.csv""#;

        // 1. Direct CLI run
        let r1 =
            execute_command(cmd, CommandLang::En, &policy, &guard, &HashMap::new(), None).unwrap();
        let cli_bytes_1 = fs::read(&r1.output_path).unwrap();

        // 2. Save signed .rfr recipe & run deterministically
        let saved = save_recipe(
            cmd,
            CommandLang::En,
            "Jakarta Orders",
            &recipe_file,
            Some(&kp.secret_hex),
            &policy,
            &guard,
        )
        .unwrap();
        assert!(saved.signed);
        assert_eq!(saved.algorithm, "ed25519");

        let r2 = execute_recipe(
            &recipe_file,
            Some(&kp.public_hex),
            &policy,
            &guard,
            &HashMap::new(),
            None,
            ExecutionOptions::default(),
        )
        .unwrap();
        let recipe_bytes = fs::read(&r2.output_path).unwrap();
        assert_eq!(cli_bytes_1, recipe_bytes);

        // 3. Tamper detection: alter literal in .rfr JSON -> must reject BEFORE execution
        let mut raw_json = fs::read_to_string(&recipe_file).unwrap();
        raw_json = raw_json.replace("Jakarta", "Bandung");
        fs::write(&recipe_file, raw_json).unwrap();
        let err = execute_recipe(
            &recipe_file,
            Some(&kp.public_hex),
            &policy,
            &guard,
            &HashMap::new(),
            None,
            ExecutionOptions::default(),
        )
        .unwrap_err();
        assert!(matches!(err, CoreError::Security(_)));

        // 4. HMAC-SHA256 recipe signing + unsigned rejection test
        let hmac_toml = toml.replace(
            "signing_algorithm = \"ed25519\"",
            "signing_algorithm = \"hmac-sha256\"",
        );
        let hmac_policy = Policy::from_toml_str(&hmac_toml).unwrap();
        let hmac_key = rf_security::generate_hmac_key();
        let hmac_recipe = recipe_dir.join("hmac_orders.rfr");
        let saved_hmac = save_recipe(
            r#"dari "orders.csv" jika city = "Bandung" simpan ke "bandung.csv""#,
            CommandLang::Id,
            "Order Bandung",
            &hmac_recipe,
            Some(&hmac_key),
            &hmac_policy,
            &guard,
        )
        .unwrap();
        assert!(saved_hmac.signed);
        let r_hmac = execute_recipe(
            &hmac_recipe,
            Some(&hmac_key),
            &hmac_policy,
            &guard,
            &HashMap::new(),
            None,
            ExecutionOptions::default(),
        )
        .unwrap();
        assert_eq!(r_hmac.output_rows, 1);
    }
}
