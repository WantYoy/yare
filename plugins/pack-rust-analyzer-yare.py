#!/usr/bin/env python3
"""Package the external native `yare-rust-analyzer.yare` Rust LSP + Snippets plugin.

Strictly external to the yare kernel: loaded dynamically through yare's standard
`.yare` plugin manifest (`plugin.toml`, `[lsp]`, `[[snippets]]`, `language-configuration.json`,
and `README.md`).

Designed to pair cleanly with `yare-sweetline-rust.yare` with zero grammar conflicts:
`yare-sweetline-rust.yare` provides instant incremental SweetLine syntax highlighting, while
`yare-rust-analyzer.yare` provides full Rust IDE intelligence (completion, hover, go-to-definition,
live cargo diagnostics, formatting, semantic tokens, folding, and Rust code snippets).

Usage:
    python3 plugins/pack-rust-analyzer-yare.py
"""

from __future__ import annotations

import json
import pathlib
import zipfile

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
DIST_DIR = REPO_ROOT / "plugins" / "dist"
FIXED_ZIP_TIME = (2026, 1, 1, 0, 0, 0)

PLUGIN_TOML = """\
id = "yare.rust-analyzer"
name = "rust-analyzer (yare)"
version = "1.0.0"
description = "Native yare Rust IDE support via rust-analyzer LSP: completion, diagnostics, hover, go-to-definition, formatting, semantic tokens, code folding, and Rust snippets. Runs directly on remote cloud hosts with zero local cache."
author = "yare"
license = "MIT"
repository = "https://github.com/WantYoy/yare"
homepage = "https://rust-analyzer.github.io/"
categories = ["Programming Languages", "Formatters", "Linters", "Snippets"]
keywords = ["rust", "lsp", "rust-analyzer", "cargo", "remote"]
readme = "./README.md"

[[languages]]
id = "rust"
aliases = ["Rust", "rs"]
extensions = ["rs"]
configuration = "./language-configuration.json"

[[snippets]]
language = "rust"
path = "./snippets/rust.json"

[lsp]
command = "rust-analyzer"
args = []
languages = ["rust"]
fallback_commands = ["rustup run stable rust-analyzer"]
trigger_characters = [".", ":"]
root_markers = ["Cargo.lock", "Cargo.toml", ".git"]
install_command = "rustup component add rust-analyzer"
install_hint = "Run on your remote cloud host (or locally) to install rust-analyzer via rustup."

[lsp.initialization_options]
checkOnSave = true

[lsp.initialization_options.cargo]
buildScripts = { enable = true }

[lsp.initialization_options.procMacro]
enable = true

[lsp.initialization_options.check]
command = "check"
"""

README_MD = """\
# rust-analyzer (yare)

Native **yare** Rust language intelligence plugin powered by `rust-analyzer` over stdio LSP — engineered specifically for **zero-local-cache remote development** as well as local Rust projects.

## Features

- **Code Completion** (`Ctrl+Space`, auto-triggered on `.` and `::`) merged with built-in Rust snippets
- **Go to Definition** (`F12` / `Ctrl+Click`) across workspace crates and standard library
- **Hover Documentation & Types** (`Ctrl+K`)
- **Live Cargo Diagnostics** (`checkOnSave`, `procMacro`, and `buildScripts` enabled) shown inline and in the Problems panel
- **Document Formatting** (`Shift+Alt+F`) via `rustfmt`
- **Semantic Syntax Highlighting** layered dynamically over your active `.yare` / `.vsix` theme
- **Semantic Code Folding** powered by `rust-analyzer` folding ranges

## Zero-Local-Cache Remote Cloud Setup

Unlike VS Code, **yare does NOT install a Node.js extension host on your cloud server**:

1. Import `yare-rust-analyzer.yare` into your local `yare` client (drag & drop or `Ctrl+Shift+X` -> `Import`).
2. Ensure `rust-analyzer` is installed on your **remote cloud Linux host** (or click **Install Server on Remote** above / in the `LSP & Remote` tab):

```bash
rustup component add rust-analyzer
which rust-analyzer || rustup which rust-analyzer
```

3. Connect to your remote host via SSH or Relay Tunnel and open any `.rs` file inside a Cargo workspace (`Cargo.toml`). `yare` spawns `rust-analyzer` directly on the cloud host so all Cargo indexes and build artifacts stay on the server.

## Pairing with Syntax Highlighting

This plugin intentionally omits syntax grammars so it pairs cleanly with `yare-sweetline-rust.yare` (or any TextMate Rust grammar) with **zero highlighter conflicts**:

- `yare-sweetline-rust.yare` -> instant incremental syntax highlighting on file open
- `yare-rust-analyzer.yare` -> full LSP intelligence + semantic token overlay + Rust snippets

## Included Rust Snippets

`fn`, `pfn`, `afn`, `struct`, `enum`, `impl`, `trait`, `match`, `iflet`, `test`, `tmod`, `derive`, `println`, `eprintln`, `dbg`, `allow`
"""

LANGUAGE_CONFIG = {
    "comments": {
        "lineComment": "//",
        "blockComment": ["/*", "*/"],
    },
    "brackets": [["{", "}"], ["[", "]"], ["(", ")"]],
    "autoClosingPairs": [
        ["{", "}"],
        ["[", "]"],
        ["(", ")"],
        ["\"", "\""],
    ],
}

RUST_SNIPPETS = {
    "Function": {
        "prefix": "fn",
        "body": [
            "fn ${1:name}(${2:args}) -> ${3:()} {",
            "    ${0:todo!()}",
            "}",
        ],
        "description": "Define a Rust function",
    },
    "Public Function": {
        "prefix": "pfn",
        "body": [
            "pub fn ${1:name}(${2:args}) -> ${3:()} {",
            "    ${0:todo!()}",
            "}",
        ],
        "description": "Define a public Rust function",
    },
    "Async Function": {
        "prefix": "afn",
        "body": [
            "async fn ${1:name}(${2:args}) -> ${3:anyhow::Result<()>} {",
            "    ${0:Ok(())}",
            "}",
        ],
        "description": "Define an async Rust function",
    },
    "Struct": {
        "prefix": "struct",
        "body": [
            "#[derive(Debug, Clone)]",
            "pub struct ${1:Name} {",
            "    pub ${2:field}: ${3:String},",
            "}",
        ],
        "description": "Define a Rust struct with Debug and Clone",
    },
    "Enum": {
        "prefix": "enum",
        "body": [
            "#[derive(Debug, Clone, PartialEq, Eq)]",
            "pub enum ${1:Name} {",
            "    ${2:Variant},",
            "}",
        ],
        "description": "Define a Rust enum",
    },
    "Impl Block": {
        "prefix": "impl",
        "body": [
            "impl ${1:Type} {",
            "    ${0}",
            "}",
        ],
        "description": "Implement methods for a type",
    },
    "Trait": {
        "prefix": "trait",
        "body": [
            "pub trait ${1:Name} {",
            "    fn ${2:method}(&self);",
            "}",
        ],
        "description": "Define a Rust trait",
    },
    "Match Expression": {
        "prefix": "match",
        "body": [
            "match ${1:expr} {",
            "    ${2:pattern} => ${3:todo!()},",
            "    _ => ${0:todo!()},",
            "}",
        ],
        "description": "Create a match expression",
    },
    "If Let": {
        "prefix": "iflet",
        "body": [
            "if let Some(${1:val}) = ${2:expr} {",
            "    ${0}",
            "}",
        ],
        "description": "Create an if let Some(...) block",
    },
    "Unit Test Function": {
        "prefix": "test",
        "body": [
            "#[test]",
            "fn ${1:test_name}() {",
            "    ${0:assert!(true);}",
            "}",
        ],
        "description": "Create a #[test] function",
    },
    "Tests Module": {
        "prefix": "tmod",
        "body": [
            "#[cfg(test)]",
            "mod tests {",
            "    use super::*;",
            "",
            "    #[test]",
            "    fn ${1:it_works}() {",
            "        ${0}",
            "    }",
            "}",
        ],
        "description": "Create a #[cfg(test)] mod tests block",
    },
    "Derive Attribute": {
        "prefix": "derive",
        "body": ["#[derive(${1:Debug, Clone})]"],
        "description": "Insert #[derive(...)] attribute",
    },
    "Println": {
        "prefix": "println",
        "body": ["println!(\"${1:{:?}}\", ${2:value});"],
        "description": "Print formatted output to stdout",
    },
    "Eprintln": {
        "prefix": "eprintln",
        "body": ["eprintln!(\"${1:{:?}}\", ${2:value});"],
        "description": "Print formatted output to stderr",
    },
    "Debug Macro": {
        "prefix": "dbg",
        "body": ["dbg!(&${1:value});"],
        "description": "Inspect a value with dbg!()",
    },
    "Allow Lint": {
        "prefix": "allow",
        "body": ["#[allow(${1:dead_code})]"],
        "description": "Insert #[allow(...)] attribute",
    },
}

LICENSE_TEXT = """\
MIT License

Copyright (c) 2026 yare contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"""


def add_zip_bytes(zf: zipfile.ZipFile, arcname: str, data: bytes) -> None:
    info = zipfile.ZipInfo(filename=arcname, date_time=FIXED_ZIP_TIME)
    info.compress_type = zipfile.ZIP_DEFLATED
    info.external_attr = 0o644 << 16
    zf.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED)


def main() -> None:
    DIST_DIR.mkdir(parents=True, exist_ok=True)
    out_path = DIST_DIR / "yare-rust-analyzer.yare"

    lang_cfg_bytes = (json.dumps(LANGUAGE_CONFIG, indent=2) + "\n").encode("utf-8")
    snippets_bytes = (json.dumps(RUST_SNIPPETS, indent=2) + "\n").encode("utf-8")

    with zipfile.ZipFile(out_path, "w") as zf:
        add_zip_bytes(zf, "plugin.toml", PLUGIN_TOML.encode("utf-8"))
        add_zip_bytes(zf, "README.md", README_MD.encode("utf-8"))
        add_zip_bytes(zf, "language-configuration.json", lang_cfg_bytes)
        add_zip_bytes(zf, "snippets/rust.json", snippets_bytes)
        add_zip_bytes(zf, "LICENSE", LICENSE_TEXT.encode("utf-8"))

    print(f"Packed {out_path.relative_to(REPO_ROOT)} ({out_path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
