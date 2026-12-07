"""Stage 7 release readiness tests: v1.0.0 consistency, docs, SBOM/checksums, and CI pins."""

from __future__ import annotations

import json
import re
import sys
import tomllib
from pathlib import Path

import rowforge
import rowforge_core

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "packaging"))

import generate_sbom  # noqa: E402


def test_version_consistency_v1() -> None:
    cargo_toml = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    py_toml = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))

    expected = py_toml["project"]["version"]
    assert re.fullmatch(r"1\.\d+\.\d+", expected)
    assert cargo_toml["workspace"]["package"]["version"] == expected
    assert rowforge.__version__ == expected
    assert rowforge_core.core_version() == expected


def test_release_documentation_and_before_after_present() -> None:
    changelog = (ROOT / "CHANGELOG.md").read_text(encoding="utf-8")
    quickstart = (ROOT / "docs" / "quickstart.md").read_text(encoding="utf-8")
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    sec_arch = (ROOT / "docs" / "security" / "security-architecture.md").read_text(encoding="utf-8")

    assert "## [1.0.1]" in changelog
    assert "## [1.0.0]" in changelog
    assert "Quickstart" in quickstart
    assert "## Before & After Example" in readme
    assert "Release Security Checklist (v1.0.1 Sign-Off)" in sec_arch
    assert "- [ ]" not in sec_arch


def test_generate_cyclonedx_spdx_sboms_and_sha256_manifest(tmp_path: Path) -> None:
    cargo_lock = ROOT / "Cargo.lock"
    cdx = generate_sbom.build_cyclonedx_sbom("1.0.1", cargo_lock, include_python=True)
    spdx = generate_sbom.build_spdx_sbom("1.0.1", cargo_lock, include_python=True)

    assert cdx["bomFormat"] == "CycloneDX"
    assert cdx["metadata"]["component"]["version"] == "1.0.1"
    assert any(c["name"] == "rf-core" for c in cdx["components"])
    assert any(c["name"].lower() == "typer" for c in cdx["components"])

    assert spdx["spdxVersion"] == "SPDX-2.3"
    assert any(p["name"] == "rf-security" for p in spdx["packages"])

    sample_file = tmp_path / "rowforge-v1.0.0.cdx.json"
    sample_file.write_text(json.dumps(cdx), encoding="utf-8")
    manifest = generate_sbom.write_sha256_manifest(tmp_path, tmp_path / "SHA256SUMS.txt")
    content = manifest.read_text(encoding="utf-8")
    assert "rowforge-v1.0.0.cdx.json" in content
    assert re.match(r"^[0-9a-f]{64}  rowforge-v1\.0\.0\.cdx\.json", content)


def test_release_workflow_actions_are_sha_pinned() -> None:
    workflow = (ROOT / ".github" / "workflows" / "release.yml").read_text(encoding="utf-8")
    uses_lines = re.findall(r"uses:\s*([^\s]+)", workflow)
    assert len(uses_lines) >= 5
    for ref in uses_lines:
        assert "@" in ref
        sha = ref.split("@", 1)[1]
        assert re.fullmatch(r"[0-9a-f]{40}", sha), f"Action not SHA-pinned: {ref}"
