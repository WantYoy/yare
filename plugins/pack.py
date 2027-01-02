#!/usr/bin/env python3
"""Generic `.yare` plugin validator and packager.

Plugin source files live as plain, directly-editable directories containing `plugin.toml`
and any assets (`syntaxes/`, `themes/`, `snippets/`, `language-configuration.json`, `README.md`).
This script ONLY validates and zips plugin directories into deterministic `.yare` archives —
it contains zero embedded plugin source code.

Usage:
    # Pack all official packages under plugins/packages/* into plugins/dist/*.yare
    python3 plugins/pack.py

    # Pack a single plugin directory (e.g. your own plugin or plugins/examples/hello-lang)
    python3 plugins/pack.py plugins/examples/hello-lang
    python3 plugins/pack.py ./my-plugin -o ./my-plugin.yare

    # Validate manifests & asset paths without writing archives
    python3 plugins/pack.py --check
"""

from __future__ import annotations

import argparse
import pathlib
import sys
import tomllib
import zipfile

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
PACKAGES_DIR = REPO_ROOT / "plugins" / "packages"
DIST_DIR = REPO_ROOT / "plugins" / "dist"

# Fixed DOS timestamp for reproducible `.yare` ZIP archives
FIXED_ZIP_TIME = (2026, 1, 1, 0, 0, 0)
SKIP_NAMES = {".DS_Store", "Thumbs.db", "__pycache__"}


def validate_plugin_dir(plugin_dir: pathlib.Path) -> dict:
    """Validate `plugin.toml` and verify every declared relative asset path exists."""
    manifest_path = plugin_dir / "plugin.toml"
    if not manifest_path.is_file():
        raise FileNotFoundError(f"missing plugin.toml in {plugin_dir}")

    with manifest_path.open("rb") as f:
        manifest = tomllib.load(f)

    plugin_id = str(manifest.get("id", "")).strip()
    plugin_name = str(manifest.get("name", "")).strip()
    if not plugin_id:
        raise ValueError(f"{manifest_path}: `id` is required")
    if not all(c.isalnum() or c in "-_." for c in plugin_id):
        raise ValueError(f"{manifest_path}: invalid `id` `{plugin_id}`")
    if not plugin_name:
        raise ValueError(f"{manifest_path}: `name` is required")

    asset_refs: list[tuple[str, str]] = []
    for key in ("readme", "changelog", "icon"):
        if val := manifest.get(key):
            asset_refs.append((key, str(val)))
    for lang in manifest.get("languages", []):
        if cfg := lang.get("configuration"):
            asset_refs.append((f"languages[{lang.get('id', '?')}].configuration", str(cfg)))
    for section in ("grammars", "themes", "snippets"):
        for idx, item in enumerate(manifest.get(section, [])):
            if path := item.get("path"):
                asset_refs.append((f"{section}[{idx}].path", str(path)))

    for field_name, rel in asset_refs:
        cleaned = rel.strip().replace("\\", "/").lstrip("./")
        full = (plugin_dir / cleaned).resolve()
        if not full.is_file() or plugin_dir.resolve() not in full.parents:
            raise FileNotFoundError(
                f"{manifest_path}: `{field_name}` points to missing/invalid asset `{rel}`"
            )

    return manifest


def iter_package_files(plugin_dir: pathlib.Path) -> list[pathlib.Path]:
    files: list[pathlib.Path] = []
    for path in sorted(plugin_dir.rglob("*")):
        if not path.is_file():
            continue
        rel = path.relative_to(plugin_dir)
        if any(part in SKIP_NAMES or part.startswith(".") for part in rel.parts):
            continue
        if path.suffix == ".yare":
            continue
        files.append(path)
    return files


def pack_plugin_dir(plugin_dir: pathlib.Path, out_path: pathlib.Path) -> int:
    validate_plugin_dir(plugin_dir)
    files = iter_package_files(plugin_dir)
    out_path.parent.mkdir(parents=True, exist_ok=True)

    with zipfile.ZipFile(out_path, "w") as zf:
        for file_path in files:
            arcname = file_path.relative_to(plugin_dir).as_posix()
            info = zipfile.ZipInfo(filename=arcname, date_time=FIXED_ZIP_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            zf.writestr(info, file_path.read_bytes(), compress_type=zipfile.ZIP_DEFLATED)

    return out_path.stat().st_size


def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="Validate and package `.yare` plugin directories.")
    parser.add_argument(
        "dirs",
        nargs="*",
        type=pathlib.Path,
        help="Plugin directories to pack (defaults to all directories in plugins/packages/).",
    )
    parser.add_argument(
        "-o",
        "--out",
        type=pathlib.Path,
        help="Output `.yare` file path (valid when packing a single plugin directory).",
    )
    parser.add_argument(
        "--out-dir",
        type=pathlib.Path,
        default=DIST_DIR,
        help="Output directory for packed `.yare` archives (default: plugins/dist).",
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Only validate manifests and asset references without writing `.yare` files.",
    )
    args = parser.parse_args(argv)

    if args.dirs:
        targets = [d.resolve() for d in args.dirs]
    else:
        targets = sorted(
            p.resolve() for p in PACKAGES_DIR.iterdir() if p.is_dir() and (p / "plugin.toml").is_file()
        )

    if not targets:
        print("No plugin directories found to pack.", file=sys.stderr)
        return 1
    if args.out and len(targets) != 1:
        print("--out can only be used with a single plugin directory.", file=sys.stderr)
        return 1

    for plugin_dir in targets:
        manifest = validate_plugin_dir(plugin_dir)
        if args.check:
            print(f"OK   {plugin_dir.name} (id={manifest['id']}, v{manifest.get('version', '0.1.0')})")
            continue
        out_path = args.out if args.out else (args.out_dir / f"{plugin_dir.name}.yare")
        size = pack_plugin_dir(plugin_dir, out_path)
        try:
            display_out = out_path.resolve().relative_to(REPO_ROOT)
        except ValueError:
            display_out = out_path
        print(f"PACK {display_out} ({size} bytes, id={manifest['id']})")

    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
