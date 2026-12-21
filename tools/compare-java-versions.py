#!/usr/bin/env python3
"""Compare two Hytale shared-source checkouts and the Rust asset pack.

Usage:
    tools/compare-java-versions.py OLD_ROOT NEW_ROOT [RUST_ASSET_ROOT] [--all]

OLD_ROOT and NEW_ROOT are Hytale shared-source checkouts. RUST_ASSET_ROOT is
the unpacked Rust asset root (default: Assets/extracted).

The script answers the version-mismatch question directly:
- do the shared protocol settings/counts differ?
- which protocol files differ?
- do the Rust server assets match the old checkout or the new one?
- which Server JSON assets changed/added/removed between the two checkouts?
- what changed in schemas, asset-store registrations and asset layout?
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT / "asset-golden-dumper"))
from extract_stores import extract as extract_asset_stores  # noqa: E402


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def tree_hashes(root: Path, suffix: str | None = None) -> dict[str, str]:
    files = (p for p in root.rglob("*") if p.is_file())
    if suffix is not None:
        files = (p for p in files if p.suffix == suffix)
    return {str(p.relative_to(root)): sha256(p) for p in files}


def print_path_list(label: str, paths: list[str], limit: int | None, indent: str = "  ") -> None:
    if not paths:
        return
    shown = paths if limit is None else paths[:limit]
    for path in shown:
        print(f"{indent}{label} {path}")
    if limit is not None and len(paths) > limit:
        print(f"{indent}... {len(paths) - limit} more {label} (use --all to list)")


def compare_trees(
    label: str,
    left: Path,
    right: Path,
    *,
    limit: int | None = 20,
    suffix: str | None = None,
    list_changed: bool = True,
) -> tuple[dict[str, str], dict[str, str]]:
    lfiles = tree_hashes(left, suffix)
    rfiles = tree_hashes(right, suffix)
    common = set(lfiles) & set(rfiles)
    changed = sorted(path for path in common if lfiles[path] != rfiles[path])
    left_only = sorted(set(lfiles) - set(rfiles))
    right_only = sorted(set(rfiles) - set(lfiles))
    print(
        f"{label}: files {len(lfiles)} vs {len(rfiles)}; "
        f"changed {len(changed)}; left-only {len(left_only)}; right-only {len(right_only)}"
    )
    if list_changed:
        print_path_list("changed", changed, limit)
    print_path_list("left-only", left_only, min(10, limit) if limit is not None else None)
    print_path_list("right-only", right_only, min(10, limit) if limit is not None else None)
    return lfiles, rfiles


def git_head(root: Path) -> str:
    try:
        result = subprocess.run(
            ["git", "-C", str(root), "log", "-1", "--format=%H %cs"],
            check=True,
            capture_output=True,
            text=True,
        )
    except (OSError, subprocess.CalledProcessError):
        return "unknown"
    return result.stdout.strip() or "unknown"


def parse_protocol_settings(root: Path) -> dict[str, int]:
    path = root / "Protocol/Hytale.Protocol/Generated/ProtocolSettings.g.cs"
    if not path.is_file():
        java = (
            root
            / "HytaleServer/Protocol/target/generated-sources/java/com/hypixel/hytale/protocol/ProtocolSettings.java"
        )
        if not java.is_file():
            return {}
        text = java.read_text()
    else:
        text = path.read_text()
    fields = {
        "crc": r"(?:ProtocolCrc|PROTOCOL_CRC)\s*=\s*(-?\d+)",
        "version": r"(?:ProtocolVersion|PROTOCOL_VERSION)\s*=\s*(-?\d+)",
        "build": r"(?:ProtocolBuildNumber|PROTOCOL_BUILD_NUMBER)\s*=\s*(-?\d+)",
        "packets": r"(?:PacketCount|PACKET_COUNT)\s*=\s*(-?\d+)",
        "structs": r"(?:StructCount|STRUCT_COUNT)\s*=\s*(-?\d+)",
        "enums": r"(?:EnumCount|ENUM_COUNT)\s*=\s*(-?\d+)",
        "max_packet_size": r"(?:MaxPacketSize|MAX_PACKET_SIZE)\s*=\s*(-?\d+)",
    }
    values: dict[str, int] = {}
    for key, pattern in fields.items():
        match = re.search(pattern, text)
        if match:
            values[key] = int(match.group(1))
    return values


def server_layout_counts(root: Path) -> Counter[str]:
    counts: Counter[str] = Counter()
    server = root / "HytaleAssets/Server"
    for path in server.rglob("*"):
        if path.is_file():
            rel = path.relative_to(server).parts
            counts[rel[0] if len(rel) > 1 else "<root>"] += 1
    return counts


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("old_root")
    parser.add_argument("new_root")
    parser.add_argument("rust_assets", nargs="?", default="Assets/extracted")
    parser.add_argument("--all", action="store_true", help="list every changed/added/removed path")
    args = parser.parse_args(argv)
    limit = None if args.all else 30

    old_root = Path(args.old_root).expanduser().resolve()
    new_root = Path(args.new_root).expanduser().resolve()
    rust_assets = Path(args.rust_assets).expanduser().resolve()
    for label, root in (("old", old_root), ("new", new_root), ("Rust asset", rust_assets)):
        if not root.is_dir():
            print(f"error: {label} directory not found: {root}", file=sys.stderr)
            return 2

    old_data = json.loads((old_root / "Protocol/protocol-version.json").read_text())
    new_data = json.loads((new_root / "Protocol/protocol-version.json").read_text())
    old_settings = parse_protocol_settings(old_root)
    new_settings = parse_protocol_settings(new_root)

    print("== inputs ==")
    print(f"old root: {old_root} ({git_head(old_root)})")
    print(f"new root: {new_root} ({git_head(new_root)})")
    print(f"Rust asset root: {rust_assets}")
    print()
    print("== protocol ==")
    print(
        "protocol-version.json: "
        f"old crc={old_data.get('crc')} build={old_data.get('buildNumber')}; "
        f"new crc={new_data.get('crc')} build={new_data.get('buildNumber')}; "
        f"identical={old_data == new_data}"
    )
    if old_settings or new_settings:
        keys = ["crc", "version", "build", "packets", "structs", "enums", "max_packet_size"]
        print("ProtocolSettings:")
        for key in keys:
            old_value = old_settings.get(key, "?")
            new_value = new_settings.get(key, "?")
            marker = "" if old_value == new_value else "  *"
            print(f"  {key}: {old_value} -> {new_value}{marker}")
    compare_trees("Protocol", old_root / "Protocol", new_root / "Protocol", limit=20)
    print()

    print("== schemas and stores ==")
    old_schema = tree_hashes(old_root / "HytaleAssets/Schema", ".json")
    new_schema = tree_hashes(new_root / "HytaleAssets/Schema", ".json")
    schema_common = set(old_schema) & set(new_schema)
    schema_changed = sorted(p for p in schema_common if old_schema[p] != new_schema[p])
    schema_added = sorted(set(new_schema) - set(old_schema))
    schema_removed = sorted(set(old_schema) - set(new_schema))
    print(
        f"HytaleAssets/Schema JSON: files {len(old_schema)} vs {len(new_schema)}; "
        f"changed {len(schema_changed)}; added {len(schema_added)}; removed {len(schema_removed)}"
    )
    print_path_list("changed", schema_changed, None)
    print_path_list("added", schema_added, None)
    print_path_list("removed", schema_removed, None)

    try:
        old_stores, old_schema_count = extract_asset_stores(old_root)
        new_stores, new_schema_count = extract_asset_stores(new_root)
    except (OSError, ValueError) as error:
        print(f"store inventory: skipped ({error})")
    else:
        old_by_class = {store["class"]: store for store in old_stores}
        new_by_class = {store["class"]: store for store in new_stores}
        added = sorted(set(new_by_class) - set(old_by_class))
        removed = sorted(set(old_by_class) - set(new_by_class))
        changed = sorted(
            name
            for name in set(old_by_class) & set(new_by_class)
            if old_by_class[name] != new_by_class[name]
        )
        print(
            f"Asset stores: registrations {len(old_stores)} vs {len(new_stores)}; "
            f"changed {len(changed)}; added {len(added)}; removed {len(removed)} "
            f"(schemas {old_schema_count} vs {new_schema_count})"
        )
        print_path_list("added", added, None)
        print_path_list("removed", removed, None)
        for name in changed:
            fields = [
                key
                for key in sorted(set(old_by_class[name]) | set(new_by_class[name]))
                if old_by_class[name].get(key) != new_by_class[name].get(key)
            ]
            print(f"  changed {name}: {', '.join(fields)}")
    print()

    print("== asset layout ==")
    old_layout = server_layout_counts(old_root)
    new_layout = server_layout_counts(new_root)
    changed_dirs = sorted(
        name
        for name in set(old_layout) | set(new_layout)
        if old_layout.get(name, 0) != new_layout.get(name, 0)
    )
    print("Server top-level file counts (old -> new):")
    for name in changed_dirs:
        print(f"  {name}: {old_layout.get(name, 0)} -> {new_layout.get(name, 0)}")
    for area in ("Common", "Cosmetics", "Server", "Schema"):
        old_count = sum(1 for p in (old_root / "HytaleAssets" / area).rglob("*") if p.is_file())
        new_count = sum(1 for p in (new_root / "HytaleAssets" / area).rglob("*") if p.is_file())
        print(f"HytaleAssets/{area}: files {old_count} -> {new_count}")
    old_has_index = (old_root / "HytaleAssets/CommonAssetsIndex.hashes").is_file()
    new_has_index = (new_root / "HytaleAssets/CommonAssetsIndex.hashes").is_file()
    print(
        f"HytaleAssets/CommonAssetsIndex.hashes: old={old_has_index}, new={new_has_index} "
        "(run tools/build-asset-pack.py to generate it)"
    )
    print()

    print("== Rust asset comparison ==")
    old_assets = old_root / "HytaleAssets/Server"
    new_assets = new_root / "HytaleAssets/Server"
    rust_server = rust_assets / "Server"
    old_hashes = tree_hashes(old_assets, ".json")
    new_hashes = tree_hashes(new_assets, ".json")
    rust_hashes = tree_hashes(rust_server, ".json")

    for label, other in (("old", old_hashes), ("new", new_hashes)):
        common = set(rust_hashes) & set(other)
        same = sum(1 for path in common if rust_hashes[path] == other[path])
        print(
            f"Rust Server JSON vs {label}: common {len(common)}; "
            f"same {same}; different {len(common) - same}; "
            f"rust-only {len(set(rust_hashes) - set(other))}; "
            f"{label}-only {len(set(other) - set(rust_hashes))}"
        )

    common = set(old_hashes) & set(new_hashes)
    changed = sorted(path for path in common if old_hashes[path] != new_hashes[path])
    added = sorted(set(new_hashes) - set(old_hashes))
    removed = sorted(set(old_hashes) - set(new_hashes))
    print(
        f"Server JSON old -> new: changed {len(changed)}; added {len(added)}; removed {len(removed)}"
    )

    def area_counts(paths: list[str]) -> Counter[str]:
        return Counter(path.split("/")[0] for path in paths)

    changed_areas = area_counts(changed)
    added_areas = area_counts(added)
    removed_areas = area_counts(removed)
    areas = sorted(set(changed_areas) | set(added_areas) | set(removed_areas))
    if areas:
        print("Server JSON delta by area (changed/added/removed):")
        for area in sorted(
            areas,
            key=lambda name: (
                -(changed_areas[name] + added_areas[name] + removed_areas[name]),
                name,
            ),
        )[:20]:
            print(
                f"  {area}: {changed_areas[area]}/{added_areas[area]}/{removed_areas[area]}"
            )
    print_path_list("changed", changed, limit)
    print_path_list("added", added, limit)
    print_path_list("removed", removed, limit)

    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))