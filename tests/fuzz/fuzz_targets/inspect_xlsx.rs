#![no_main]
#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

use libfuzzer_sys::fuzz_target;
use rf_io::inspect_input_file;
use rf_security::{PathGuard, Policy};
use tempfile::tempdir;

fn fuzz_policy(in_dir: &Path, out_dir: &Path, rec_dir: &Path) -> Option<(Policy, PathGuard)> {
    let toml = format!(
        r#"
[workspace]
input_dirs = ["{}"]
output_dir = "{}"
recipe_dir = "{}"
[limits]
max_input_mb = 5
max_rows = 10000
max_output_rows = 10000
max_columns = 200
max_cell_chars = 4096
max_decompress_ratio = 50
max_total_uncompressed_mb = 50
max_zip_entries = 200
timeout_seconds = 10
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
max_export_rows = 10000
can_unmask = false
can_modify_policy = false
[roles.admin]
can_preview = true
can_export = true
max_export_rows = 10000
can_unmask = true
can_modify_policy = true
[export]
allow_full_export = false
require_confirmation_over_rows = 5000
mask_columns = ["nik"]
watermark = false
[encryption]
enabled = false
method = "age"
recipient_key_file = "./keys/recipient.pub"
[recipes]
require_signature = false
signing_algorithm = "hmac-sha256"
"#,
        in_dir.display().to_string().replace('\\', "/"),
        out_dir.display().to_string().replace('\\', "/"),
        rec_dir.display().to_string().replace('\\', "/"),
    );
    let policy = Policy::from_toml_str(&toml).ok()?;
    let guard = PathGuard::new(
        &policy.workspace.input_dirs,
        &policy.workspace.output_dir,
        policy.files.allow_symlinks,
        policy.files.block_unc_paths,
    )
    .ok()?;
    Some((policy, guard))
}

fuzz_target!(|data: &[u8]| {
    if let Ok(tmp) = tempdir() {
        let in_dir = tmp.path().join("in");
        let out_dir = tmp.path().join("out");
        let rec_dir = tmp.path().join("rec");
        if fs::create_dir_all(&in_dir).is_ok()
            && fs::create_dir_all(&out_dir).is_ok()
            && fs::create_dir_all(&rec_dir).is_ok()
        {
            if let Some((policy, guard)) = fuzz_policy(&in_dir, &out_dir, &rec_dir) {
                let target = in_dir.join("fuzz.xlsx");
                if fs::write(&target, data).is_ok() {
                    let _ = inspect_input_file(&target, &policy, &guard);
                }
            }
        }
    }
});
