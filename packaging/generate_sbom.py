"""Generate CycloneDX v1.5 and SPDX v2.3 SBOMs and SHA-256 manifests for Rowforge releases."""

from __future__ import annotations

import argparse
import hashlib
import importlib.metadata as importlib_metadata
import json
import platform
import tomllib
import uuid
from datetime import UTC, datetime
from pathlib import Path
from typing import Any


def _parse_cargo_lock_packages(cargo_lock_path: Path) -> list[dict[str, str]]:
    if not cargo_lock_path.exists():
        return []
    raw = tomllib.loads(cargo_lock_path.read_text(encoding="utf-8"))
    packages = raw.get("package", [])
    out: list[dict[str, str]] = []
    for pkg in packages:
        name = str(pkg.get("name", "")).strip()
        version = str(pkg.get("version", "")).strip()
        if not name or not version:
            continue
        out.append(
            {
                "name": name,
                "version": version,
                "purl": f"pkg:cargo/{name}@{version}",
                "ecosystem": "cargo",
            }
        )
    out.sort(key=lambda p: (p["name"], p["version"]))
    return out


def _collect_python_packages() -> list[dict[str, str]]:
    out: list[dict[str, str]] = []
    seen: set[tuple[str, str]] = set()
    for dist in importlib_metadata.distributions():
        name = str(dist.name or "").strip()
        version = str(dist.version or "").strip()
        if not name or not version:
            continue
        key = (name.lower(), version)
        if key in seen:
            continue
        seen.add(key)
        out.append(
            {
                "name": name,
                "version": version,
                "purl": f"pkg:pypi/{name.lower()}@{version}",
                "ecosystem": "pypi",
            }
        )
    out.sort(key=lambda p: (p["name"].lower(), p["version"]))
    return out


def build_cyclonedx_sbom(
    project_version: str,
    cargo_lock_path: Path,
    include_python: bool = True,
) -> dict[str, Any]:
    """Build a CycloneDX 1.5 JSON SBOM covering Rust crates and Python distributions."""
    timestamp = datetime.now(tz=UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
    cargo_pkgs = _parse_cargo_lock_packages(cargo_lock_path)
    py_pkgs = _collect_python_packages() if include_python else []

    components: list[dict[str, Any]] = []
    for pkg in [*cargo_pkgs, *py_pkgs]:
        components.append(
            {
                "type": "library",
                "name": pkg["name"],
                "version": pkg["version"],
                "purl": pkg["purl"],
            }
        )

    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": f"urn:uuid:{uuid.uuid4()}",
        "version": 1,
        "metadata": {
            "timestamp": timestamp,
            "component": {
                "type": "application",
                "name": "rowforge",
                "version": project_version,
                "licenses": [{"license": {"id": "Apache-2.0"}}],
            },
        },
        "components": components,
    }


def build_spdx_sbom(
    project_version: str,
    cargo_lock_path: Path,
    include_python: bool = True,
) -> dict[str, Any]:
    """Build an SPDX 2.3 JSON SBOM covering Rust crates and Python distributions."""
    timestamp = datetime.now(tz=UTC).strftime("%Y-%m-%dT%H:%M:%SZ")
    cargo_pkgs = _parse_cargo_lock_packages(cargo_lock_path)
    py_pkgs = _collect_python_packages() if include_python else []

    packages: list[dict[str, Any]] = [
        {
            "name": "rowforge",
            "SPDXID": "SPDXRef-RootPackage",
            "versionInfo": project_version,
            "downloadLocation": "https://github.com/ardenpratamamaskuri404/Rowforge",
            "filesAnalyzed": False,
            "licenseConcluded": "Apache-2.0",
        }
    ]
    relationships: list[dict[str, str]] = [
        {
            "spdxElementId": "SPDXRef-DOCUMENT",
            "relationshipType": "DESCRIBES",
            "relatedSpdxElement": "SPDXRef-RootPackage",
        }
    ]

    for idx, pkg in enumerate([*cargo_pkgs, *py_pkgs], start=1):
        spdx_id = f"SPDXRef-Package-{idx}"
        packages.append(
            {
                "name": pkg["name"],
                "SPDXID": spdx_id,
                "versionInfo": pkg["version"],
                "downloadLocation": "NOASSERTION",
                "filesAnalyzed": False,
                "externalRefs": [
                    {
                        "referenceCategory": "PACKAGE-MANAGER",
                        "referenceType": "purl",
                        "referenceLocator": pkg["purl"],
                    }
                ],
            }
        )
        relationships.append(
            {
                "spdxElementId": "SPDXRef-RootPackage",
                "relationshipType": "DEPENDS_ON",
                "relatedSpdxElement": spdx_id,
            }
        )

    return {
        "spdxVersion": "SPDX-2.3",
        "dataLicense": "CC0-1.0",
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": f"rowforge-{project_version}",
        "documentNamespace": (
            f"https://github.com/ardenpratamamaskuri404/Rowforge/spdx/{project_version}/{uuid.uuid4()}"
        ),
        "creationInfo": {
            "created": timestamp,
            "creators": ["Tool: rowforge-release-sbom-generator"],
        },
        "packages": packages,
        "relationships": relationships,
    }


def write_sha256_manifest(artifact_dir: Path, output_file: Path) -> Path:
    """Compute SHA-256 digests for all artifacts inside `artifact_dir`."""
    lines: list[str] = []
    for path in sorted(artifact_dir.rglob("*")):
        if not path.is_file() or path.resolve() == output_file.resolve():
            continue
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        rel = path.relative_to(artifact_dir).as_posix()
        lines.append(f"{digest}  {rel}")
    output_file.write_text("\n".join(lines) + ("\n" if lines else ""), encoding="utf-8")
    return output_file


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate CycloneDX/SPDX SBOMs & SHA256SUMS.")
    parser.add_argument("--version", default="1.0.0", help="Rowforge release version.")
    parser.add_argument("--cargo-lock", type=Path, default=Path("Cargo.lock"))
    parser.add_argument("--out-dir", type=Path, default=Path("dist"))
    default_target = f"{platform.system().lower()}-{platform.machine().lower()}"
    parser.add_argument("--target", default=default_target)
    parser.add_argument("--checksums-only", action="store_true")
    args = parser.parse_args()

    args.out_dir.mkdir(parents=True, exist_ok=True)
    if not args.checksums_only:
        cdx = build_cyclonedx_sbom(args.version, args.cargo_lock)
        spdx = build_spdx_sbom(args.version, args.cargo_lock)
        (args.out_dir / f"rowforge-v{args.version}-{args.target}.cdx.json").write_text(
            json.dumps(cdx, indent=2) + "\n",
            encoding="utf-8",
        )
        (args.out_dir / f"rowforge-v{args.version}-{args.target}.spdx.json").write_text(
            json.dumps(spdx, indent=2) + "\n",
            encoding="utf-8",
        )

    write_sha256_manifest(args.out_dir, args.out_dir / "SHA256SUMS.txt")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
