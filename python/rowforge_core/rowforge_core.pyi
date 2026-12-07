"""Type stubs for the compiled Rust PyO3 submodule `rowforge_core.rowforge_core`."""

from __future__ import annotations

def core_version() -> str: ...
def validate_policy_file(path: str) -> str: ...
def verify_audit_log(path: str) -> tuple[bool, int, str | None]: ...
def inspect_data_file(policy_path: str, input_path: str) -> str: ...
def convert_data_file(
    policy_path: str,
    input_path: str,
    output_path: str,
    audit_log_path: str | None = None,
) -> str: ...
def preview_command_file(
    policy_path: str,
    command: str,
    lang: str = "en",
    confirmed_json: str | None = None,
) -> str: ...
def execute_command_file(
    policy_path: str,
    command: str,
    lang: str = "en",
    confirmed_json: str | None = None,
    audit_log_path: str | None = None,
    confirm_large_export: bool = False,
) -> str: ...
def generate_age_identity() -> str: ...
def security_audit_summary(
    policy_path: str,
    audit_log_path: str | None = None,
) -> str: ...
def generate_recipe_keypair(algorithm: str = "ed25519") -> str: ...
def save_recipe_file(
    policy_path: str,
    command: str,
    recipe_name: str,
    recipe_path: str,
    lang: str = "en",
    signing_key: str | None = None,
) -> str: ...
def verify_recipe_file(
    policy_path: str,
    recipe_path: str,
    verify_key: str | None = None,
) -> str: ...
def preview_recipe_file(
    policy_path: str,
    recipe_path: str,
    verify_key: str | None = None,
    confirmed_json: str | None = None,
) -> str: ...
def execute_recipe_file(
    policy_path: str,
    recipe_path: str,
    verify_key: str | None = None,
    confirmed_json: str | None = None,
    audit_log_path: str | None = None,
    confirm_large_export: bool = False,
) -> str: ...
