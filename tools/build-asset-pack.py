#!/usr/bin/env python3
"""Build a deterministic Hytale asset pack from a shared-source HytaleAssets tree.

Usage:
    tools/build-asset-pack.py [--source PATH] [--out DIR] [--skip-extract] [--skip-zip]

`--source` / `HYTALE_JAVA_SOURCE` can point at a shared-source checkout root
(containing `HytaleAssets/`) or directly at `HytaleAssets/`. The default is the
archived `.hytale-source/hytale-shared-source` checkout.

The builder produces everything the Rust server consumes:

    <out>/extracted/                   directory pack matching Assets/extracted
      Common/ Cosmetics/ Server/
      CommonAssetsIndex.hashes         sha256 + Common-relative path, sorted
      manifest.json                    copied from the source tree
    <out>/Assets.zip                   deterministic stored zip of the same tree
    <out>/provenance.json              source commit/counts/hashes for staging

Zip entries are sorted, stored uncompressed, timestamped 1980-01-01 and use
0644 Unix permissions, so repeated builds from the same source are byte-identical.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_SOURCE = ".hytale-source/hytale-shared-source"
PACK_DIRS = ("Common", "Cosmetics", "Server")
FIXED_TIME = (1980, 1, 1, 0, 0, 0)
FIXED_EPOCH = 315532800
COPY_BUFFER = 1024 * 1024


def resolve_assets_root(raw: str | None) -> Path:
    value = raw or os.environ.get("HYTALE_JAVA_SOURCE") or DEFAULT_SOURCE
    path = Path(os.path.expanduser(value))
    if not path.is_absolute():
        repo_relative = ROOT / path
        path = repo_relative if repo_relative.exists() else path.resolve()
    path = path.resolve()
    if (path / "HytaleAssets").is_dir():
        return path / "HytaleAssets"
    if (path / "Common").is_dir() and (path / "Server").is_dir():
        return path
    raise FileNotFoundError(
        f"HytaleAssets root not found under {path} "
        "(expected HytaleAssets/Common or Common/ + Server/)"
    )


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as handle:
        while chunk := handle.read(COPY_BUFFER):
            digest.update(chunk)
    return digest.hexdigest()


def collect_pack_files(assets_root: Path) -> list[tuple[str, Path]]:
    entries: list[tuple[str, Path]] = []
    for top in PACK_DIRS:
        base = assets_root / top
        if not base.is_dir():
            continue
        for path in base.rglob("*"):
            if not path.is_file():
                continue
            relative = path.relative_to(assets_root)
            if any(part.startswith(".") for part in relative.parts):
                continue
            entries.append((relative.as_posix(), path))
    entries.sort(key=lambda item: item[0].encode("utf-8"))
    return entries


def build_hash_index(assets_root: Path, entries: list[tuple[str, Path]]) -> bytes:
    lines: list[str] = []
    common_files = [
        (archive_path.removeprefix("Common/"), path)
        for archive_path, path in entries
        if archive_path.startswith("Common/")
    ]
    common_files.sort(key=lambda item: item[0].encode("utf-8"))
    for relative, path in common_files:
        lines.append(f"{sha256_file(path)} {relative}\n")
    return "".join(lines).encode("utf-8")


def write_extracted_tree(
    out_dir: Path,
    entries: list[tuple[str, Path]],
    hashes: bytes,
    manifest: bytes,
) -> None:
    extracted = out_dir / "extracted"
    if extracted.exists():
        shutil.rmtree(extracted)
    extracted.mkdir(parents=True)
    for archive_path, source in entries:
        target = extracted / archive_path
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
        os.utime(target, (FIXED_EPOCH, FIXED_EPOCH))
    for name, data in (("CommonAssetsIndex.hashes", hashes), ("manifest.json", manifest)):
        target = extracted / name
        target.write_bytes(data)
        os.utime(target, (FIXED_EPOCH, FIXED_EPOCH))


def zip_info(name: str) -> zipfile.ZipInfo:
    info = zipfile.ZipInfo(filename=name, date_time=FIXED_TIME)
    info.compress_type = zipfile.ZIP_STORED
    info.create_system = 3
    info.external_attr = 0o100644 << 16
    return info


def write_zip(
    zip_path: Path,
    entries: list[tuple[str, Path]],
    hashes: bytes,
    manifest: bytes,
) -> None:
    zip_path.parent.mkdir(parents=True, exist_ok=True)
    temporary = zip_path.with_name(zip_path.name + ".tmp")
    all_entries: list[tuple[str, Path | bytes]] = [
        (archive_path, source) for archive_path, source in entries
    ]
    all_entries.append(("CommonAssetsIndex.hashes", hashes))
    all_entries.append(("manifest.json", manifest))
    all_entries.sort(key=lambda item: item[0].encode("utf-8"))

    with zipfile.ZipFile(temporary, "w", compression=zipfile.ZIP_STORED, allowZip64=True) as archive:
        for name, source in all_entries:
            info = zip_info(name)
            if isinstance(source, bytes):
                archive.writestr(info, source)
            else:
                with source.open("rb") as reader, archive.open(info, "w") as writer:
                    shutil.copyfileobj(reader, writer, length=COPY_BUFFER)
    os.replace(temporary, zip_path)


def source_commit(assets_root: Path) -> str | None:
    try:
        result = subprocess.run(
            ["git", "-C", str(assets_root), "rev-parse", "HEAD"],
            check=True,
            capture_output=True,
            text=True,
        )
    except (OSError, subprocess.CalledProcessError):
        return None
    return result.stdout.strip() or None


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--source",
        help="shared-source checkout root or HytaleAssets directory "
        "(default: HYTALE_JAVA_SOURCE or .hytale-source/hytale-shared-source)",
    )
    parser.add_argument(
        "--out",
        default=str(ROOT / "target/assets-stage"),
        help="staging directory (default: target/assets-stage)",
    )
    parser.add_argument("--skip-extract", action="store_true", help="do not build <out>/extracted")
    parser.add_argument("--skip-zip", action="store_true", help="do not build <out>/Assets.zip")
    args = parser.parse_args(argv)

    assets_root = resolve_assets_root(args.source)
    manifest_path = assets_root / "manifest.json"
    if not manifest_path.is_file():
        print(f"error: manifest.json not found: {manifest_path}", file=sys.stderr)
        return 2
    out_dir = Path(args.out).expanduser()
    if not out_dir.is_absolute():
        out_dir = (ROOT / out_dir).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)

    entries = collect_pack_files(assets_root)
    hashes = build_hash_index(assets_root, entries)
    manifest = manifest_path.read_bytes()

    provenance: dict[str, object] = {
        "source": str(assets_root),
        "commit": source_commit(assets_root),
        "packFiles": len(entries),
        "commonFiles": sum(1 for name, _ in entries if name.startswith("Common/")),
        "commonAssetsIndexSha256": hashlib.sha256(hashes).hexdigest(),
        "manifestSha256": hashlib.sha256(manifest).hexdigest(),
    }

    if not args.skip_extract:
        write_extracted_tree(out_dir, entries, hashes, manifest)
        provenance["extracted"] = "extracted"
    if not args.skip_zip:
        zip_path = out_dir / "Assets.zip"
        write_zip(zip_path, entries, hashes, manifest)
        provenance["zip"] = zip_path.name
        provenance["zipSha256"] = sha256_file(zip_path)
        provenance["zipBytes"] = zip_path.stat().st_size
    (out_dir / "provenance.json").write_text(
        json.dumps(provenance, indent=2, sort_keys=True) + "\n"
    )
    hash_count = len(hashes.splitlines())
    print(
        f"staged {len(entries)} files (+ CommonAssetsIndex.hashes = {hash_count} hashes, "
        f"manifest.json) from {assets_root} -> {out_dir}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())