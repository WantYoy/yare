#!/usr/bin/env python3
"""Package external SweetLine syntax highlight plugins into `.yare` archives.

All syntax definitions stay strictly external to the yare kernel (loaded dynamically
from user-imported `.yare` archives). Source syntax rules come from the MIT-licensed
`vendor/SweetLine/syntaxes/` submodule.

Usage:
    python3 plugins/pack-sweetline-yare.py
"""

from __future__ import annotations

import json
import pathlib
import zipfile
from dataclasses import dataclass, field


REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
SWEETLINE_ROOT = REPO_ROOT / "vendor" / "SweetLine"
SYNTAX_DIR = SWEETLINE_ROOT / "syntaxes"
LICENSE_FILE = SWEETLINE_ROOT / "LICENSE"
DIST_DIR = REPO_ROOT / "plugins" / "dist"

# Fixed DOS timestamp for reproducible `.yare` ZIP archives
FIXED_ZIP_TIME = (2026, 1, 1, 0, 0, 0)


@dataclass
class LanguageEntry:
    id: str
    aliases: list[str] = field(default_factory=list)
    extensions: list[str] = field(default_factory=list)
    filenames: list[str] = field(default_factory=list)
    has_config: bool = True


@dataclass
class GrammarEntry:
    language: str
    name: str
    source_json: str


@dataclass
class YarePluginSpec:
    filename: str
    id: str
    name: str
    version: str
    description: str
    languages: list[LanguageEntry]
    grammars: list[GrammarEntry]
    language_config: dict


PLUGINS: list[YarePluginSpec] = [
    YarePluginSpec(
        filename="yare-sweetline-rust.yare",
        id="yare.sweetline-rust",
        name="Rust (SweetLine)",
        version="1.0.0",
        description="SweetLine incremental syntax highlighting and editor configuration for Rust (.rs).",
        languages=[
            LanguageEntry(id="rust", aliases=["Rust", "rs"], extensions=["rs"]),
        ],
        grammars=[
            GrammarEntry(language="rust", name="rust", source_json="rust.json"),
        ],
        language_config={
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
        },
    ),
    YarePluginSpec(
        filename="yare-sweetline-python.yare",
        id="yare.sweetline-python",
        name="Python (SweetLine)",
        version="1.0.0",
        description="SweetLine incremental syntax highlighting and editor configuration for Python (.py, .pyi, .pyw).",
        languages=[
            LanguageEntry(
                id="python",
                aliases=["Python", "py"],
                extensions=["py", "pyi", "pyw"],
            ),
        ],
        grammars=[
            GrammarEntry(language="python", name="python", source_json="python.json"),
        ],
        language_config={
            "comments": {
                "lineComment": "#",
            },
            "brackets": [["{", "}"], ["[", "]"], ["(", ")"]],
            "autoClosingPairs": [
                ["{", "}"],
                ["[", "]"],
                ["(", ")"],
                ["\"", "\""],
                ["'", "'"],
            ],
        },
    ),
    YarePluginSpec(
        filename="yare-sweetline-golang.yare",
        id="yare.sweetline-golang",
        name="Go (SweetLine)",
        version="1.0.0",
        description="SweetLine incremental syntax highlighting and editor configuration for Go (.go, go.mod, go.work, go.sum).",
        languages=[
            LanguageEntry(id="go", aliases=["Go", "Golang"], extensions=["go"]),
            LanguageEntry(
                id="go-mod",
                aliases=["Go Module"],
                filenames=["go.mod", "go.work"],
            ),
            LanguageEntry(
                id="go-sum",
                aliases=["Go Checksum"],
                filenames=["go.sum"],
                has_config=False,
            ),
        ],
        grammars=[
            GrammarEntry(language="go", name="go", source_json="go.json"),
            GrammarEntry(language="go-mod", name="go-mod", source_json="go-mod.json"),
            GrammarEntry(language="go-sum", name="go-sum", source_json="go-sum.json"),
        ],
        language_config={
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
                ["'", "'"],
                ["`", "`"],
            ],
        },
    ),
    YarePluginSpec(
        filename="yare-sweetline-markdown.yare",
        id="yare.sweetline-markdown",
        name="Markdown (SweetLine)",
        version="1.0.0",
        description=(
            "SweetLine incremental syntax highlighting for Markdown (.md, .markdown, .mdown, .mkd, .mdx) "
            "with automatic embedded code-block highlighting for installed SweetLine languages."
        ),
        languages=[
            LanguageEntry(
                id="markdown",
                aliases=["Markdown", "md"],
                extensions=["md", "markdown", "mdown", "mkd", "mdx"],
            ),
        ],
        grammars=[
            GrammarEntry(
                language="markdown", name="markdown", source_json="markdown.json"
            ),
        ],
        language_config={
            "comments": {
                "blockComment": ["<!--", "-->"],
            },
            "brackets": [["[", "]"], ["(", ")"]],
            "autoClosingPairs": [
                ["[", "]"],
                ["(", ")"],
                ["\"", "\""],
                ["`", "`"],
            ],
        },
    ),
    YarePluginSpec(
        filename="yare-sweetline-cpp.yare",
        id="yare.sweetline-cpp",
        name="C/C++ (SweetLine)",
        version="1.0.0",
        description=(
            "SweetLine incremental syntax highlighting and editor configuration for "
            "C (.c, .h) and C++ (.cpp, .cc, .cxx, .hpp, .hh, .hxx, .h++, .ipp)."
        ),
        languages=[
            LanguageEntry(id="c", aliases=["C"], extensions=["c", "h"]),
            LanguageEntry(
                id="cpp",
                aliases=["C++", "Cpp"],
                extensions=["cpp", "cxx", "cc", "hpp", "hxx", "hh", "h++", "ipp"],
            ),
        ],
        grammars=[
            GrammarEntry(language="c", name="c", source_json="c.json"),
            GrammarEntry(language="cpp", name="cpp", source_json="cpp.json"),
        ],
        language_config={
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
                ["'", "'"],
            ],
        },
    ),
]


def toml_str(value: str) -> str:
    return json.dumps(value, ensure_ascii=False)


def toml_list(values: list[str]) -> str:
    return "[" + ", ".join(toml_str(v) for v in values) + "]"


def render_plugin_toml(spec: YarePluginSpec) -> str:
    lines = [
        f"id = {toml_str(spec.id)}",
        f"name = {toml_str(spec.name)}",
        f"version = {toml_str(spec.version)}",
        f"description = {toml_str(spec.description)}",
        'author = "yare / SweetLine"',
        'license = "MIT"',
        'repository = "https://github.com/WantYoy/yare"',
        'categories = ["Programming Languages", "Syntax Highlighting"]',
        'readme = "./README.md"',
        "",
    ]

    for lang in spec.languages:
        lines.append("[[languages]]")
        lines.append(f"id = {toml_str(lang.id)}")
        if lang.aliases:
            lines.append(f"aliases = {toml_list(lang.aliases)}")
        if lang.extensions:
            lines.append(f"extensions = {toml_list(lang.extensions)}")
        if lang.filenames:
            lines.append(f"filenames = {toml_list(lang.filenames)}")
        if lang.has_config:
            lines.append('configuration = "./language-configuration.json"')
        lines.append("")

    for grammar in spec.grammars:
        lines.append("[[grammars]]")
        lines.append('engine = "sweetline"')
        lines.append(f"language = {toml_str(grammar.language)}")
        lines.append(f"name = {toml_str(grammar.name)}")
        lines.append(f"path = {toml_str('./syntaxes/' + grammar.source_json)}")
        lines.append("inline_style = false")
        lines.append("")

    return "\n".join(lines).rstrip() + "\n"


def add_zip_bytes(zf: zipfile.ZipFile, arcname: str, data: bytes) -> None:
    info = zipfile.ZipInfo(filename=arcname, date_time=FIXED_ZIP_TIME)
    info.compress_type = zipfile.ZIP_DEFLATED
    info.external_attr = 0o644 << 16
    zf.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED)


def render_readme(spec: YarePluginSpec) -> str:
    lang_rows = []
    for lang in spec.languages:
        patterns = [f"`.{e}`" for e in lang.extensions] + [f"`{f}`" for f in lang.filenames]
        lang_rows.append(f"- **{lang.id}**: {', '.join(patterns)}")
    grammars_list = "\n".join(
        f"- `syntaxes/{g.source_json}` (`sweetline` / `{g.name}`)" for g in spec.grammars
    )
    return (
        f"# {spec.name}\n\n"
        f"{spec.description}\n\n"
        "## Features\n\n"
        "- Incremental UTF-16 syntax highlighting powered by **SweetLine** (C++17)\n"
        "- Automatic color bridging with any active `.yare` or VS Code `.vsix` theme\n"
        "- Language configuration (comment toggling, bracket matching, auto-closing pairs)\n"
        "- Zero local disk cache — works identically on local files and remote SSH / Relay hosts\n\n"
        "## Supported Files\n\n"
        + "\n".join(lang_rows)
        + "\n\n## Bundled Grammars\n\n"
        + grammars_list
        + "\n\n## Connecting a Language Server (LSP)\n\n"
        "This package focuses on fast syntax highlighting and editor rules without forcing an LSP binary. "
        "To enable code completion, go-to-definition, hover, and diagnostics (running directly on your "
        "remote cloud host when connected), open the **LSP & Remote** tab on this page and bind your "
        "preferred language server command (for example `rust-analyzer`, `clangd`, `gopls`, "
        "`basedpyright-langserver --stdio`, or `marksman server`).\n"
    )


def enhance_markdown_syntax(data: dict) -> dict:
    """Add `codeBlockMarkdown` so ```markdown / ```md fenced blocks highlight Markdown syntax.

    Upstream SweetLine `markdown.json` covers 24 external languages via `importSyntax` but omits
    self-highlighting `markdown|md` because a syntax cannot `importSyntax` itself during compile.
    """
    states = data.get("states")
    if not isinstance(states, dict) or "default" not in states or "codeBlockMarkdown" in states:
        return data

    default_rules = states["default"]
    if not isinstance(default_rules, list):
        return data

    # Build `codeBlockMarkdown` from Markdown's own inline/block rules without sub-block or table
    # state transitions that could escape the fenced block before closing ```.
    nested_rules: list[dict] = [{"include": "fencedCodeBlockCloseRule"}]
    for rule in default_rules:
        if not isinstance(rule, dict):
            continue
        target_state = rule.get("state")
        if isinstance(target_state, str) and target_state.startswith("codeBlock"):
            continue
        if target_state == "table":
            cloned = {k: v for k, v in rule.items() if k != "state"}
            nested_rules.append(cloned)
            continue
        nested_rules.append(rule)

    md_fence_rule = {
        "pattern": "^(```)${whiteSpace}*(markdown|md)${whiteSpace}*$",
        "styles": [1, "punctuation", 2, "annotation"],
        "state": "codeBlockMarkdown",
    }
    insert_at = next(
        (i for i, r in enumerate(default_rules) if isinstance(r, dict) and r.get("state") == "codeBlockPlain"),
        len(default_rules),
    )
    default_rules.insert(insert_at, md_fence_rule)
    states["codeBlockMarkdown"] = nested_rules
    return data


def build_plugin(spec: YarePluginSpec) -> pathlib.Path:
    DIST_DIR.mkdir(parents=True, exist_ok=True)
    out_path = DIST_DIR / spec.filename
    license_bytes = LICENSE_FILE.read_bytes()
    manifest_bytes = render_plugin_toml(spec).encode("utf-8")
    readme_bytes = render_readme(spec).encode("utf-8")
    lang_cfg_bytes = (
        json.dumps(spec.language_config, indent=2, ensure_ascii=False) + "\n"
    ).encode("utf-8")

    with zipfile.ZipFile(out_path, "w") as zf:
        add_zip_bytes(zf, "plugin.toml", manifest_bytes)
        add_zip_bytes(zf, "README.md", readme_bytes)
        add_zip_bytes(zf, "language-configuration.json", lang_cfg_bytes)
        add_zip_bytes(zf, "LICENSE", license_bytes)
        for grammar in spec.grammars:
            src = SYNTAX_DIR / grammar.source_json
            if not src.is_file():
                raise FileNotFoundError(f"Missing SweetLine syntax file: {src}")
            parsed = json.loads(src.read_text(encoding="utf-8"))
            if grammar.source_json == "markdown.json":
                parsed = enhance_markdown_syntax(parsed)
                payload = (json.dumps(parsed, indent=2, ensure_ascii=False) + "\n").encode("utf-8")
            else:
                payload = src.read_bytes()
            add_zip_bytes(zf, f"syntaxes/{grammar.source_json}", payload)

    return out_path


def main() -> None:
    for spec in PLUGINS:
        out_path = build_plugin(spec)
        size = out_path.stat().st_size
        print(f"Packed {out_path.relative_to(REPO_ROOT)} ({size} bytes)")


if __name__ == "__main__":
    main()
