#!/usr/bin/env python3
"""Package the external `yare-theme.yare` color theme plugin (Yare Dark + Yare Light).

Strictly external to the yare kernel: loaded dynamically through yare's standard
`[[themes]]` plugin manifest interface (`plugin.toml` + VS Code-compatible theme JSON).

Usage:
    python3 plugins/pack-yare-themes.py
"""

from __future__ import annotations

import json
import pathlib
import zipfile

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent
DIST_DIR = REPO_ROOT / "plugins" / "dist"
FIXED_ZIP_TIME = (2026, 1, 1, 0, 0, 0)

PLUGIN_TOML = """\
id = "yare.theme"
name = "Yare Themes"
version = "1.0.0"
description = "Official Yare Dark (pure black) and Yare Light color themes for workbench UI, SweetLine, TextMate, and LSP semantic tokens."
author = "yare"
license = "MIT"
repository = "https://github.com/WantYoy/yare"
categories = ["Themes"]
readme = "./README.md"

[[themes]]
label = "Yare Dark"
ui_theme = "vs-dark"
path = "./themes/yare-dark.json"

[[themes]]
label = "Yare Light"
ui_theme = "vs"
path = "./themes/yare-light.json"
"""

README_MD = """\
# Yare Themes

Official external color theme package for **yare**, containing both a true pure-black dark theme and a crisp daylight theme.

## Included Themes

- **Yare Dark** — True zero-luminance `#000000` pure black workbench, editor, sidebar, and terminal with crisp hairline borders and WCAG AA+ syntax & UI text contrast.
- **Yare Light** — Pure `#FFFFFF` editor canvas with cool `#F6F8FA` chrome and deep high-contrast ink syntax colors.

## Switching Themes

- Click the theme indicator (`◑ Yare Dark` / `☀ Yare Light`) in the bottom-right **Status Bar** for instant 1-click switching.
- Or switch from **Editor Settings** or the **Features & Contributions** tab of this extension page.

Because this package is loaded strictly as an external `.yare` plugin, you can disable it, uninstall it, or override it with any VS Code `.vsix` theme from OpenVSX at any time.
"""

# Yare Dark: true pure-black (#000000) surface hierarchy separated by crisp hairline borders,
# paired with luminous, balanced syntax tokens engineered specifically for zero-luminance black.
YARE_DARK_THEME = {
    "name": "Yare Dark",
    "type": "dark",
    "colors": {
        "editor.background": "#000000",
        "editorGutter.background": "#000000",
        "sideBar.background": "#000000",
        "activityBar.background": "#000000",
        "titleBar.activeBackground": "#000000",
        "tab.inactiveBackground": "#000000",
        "editorGroupHeader.tabsBackground": "#000000",
        "terminal.background": "#000000",
        "panel.background": "#000000",
        "editorWidget.background": "#07090D",
        "menu.background": "#07090D",
        "dropdown.background": "#07090D",
        "input.background": "#0B0E14",
        "list.hoverBackground": "#11151C",
        "editor.lineHighlightBackground": "#0A0D12",
        "list.activeSelectionBackground": "#132944",
        "list.inactiveSelectionBackground": "#0E1F34",
        "sideBar.border": "#222730",
        "panel.border": "#222730",
        "editorGroup.border": "#222730",
        "tab.border": "#222730",
        "input.border": "#343C4A",
        "editorWidget.border": "#343C4A",
        "editor.foreground": "#EEF2F7",
        "foreground": "#E2E8F0",
        "sideBar.foreground": "#E2E8F0",
        "descriptionForeground": "#B4BFCE",
        "editorLineNumber.foreground": "#768296",
        "editorLineNumber.activeForeground": "#D8E0EC",
        "button.background": "#2F81F7",
        "focusBorder": "#3B8EEA",
        "statusBarItem.remoteBackground": "#137A55",
        "editorCursor.foreground": "#58A6FF",
        "editor.selectionBackground": "#1D4273B8",
        "scrollbarSlider.background": "#6E768148",
        "scrollbarSlider.hoverBackground": "#8B949E80",
        "scrollbarSlider.activeBackground": "#B1BAC499",
        "editorError.foreground": "#FF6B6B",
        "editorWarning.foreground": "#F2B84B",
        "gitDecoration.addedResourceForeground": "#63D471",
        "terminal.ansiCyan": "#56D4DD",
    },
    "tokenColors": [
        {
            "name": "Comments",
            "scope": [
                "comment",
                "comment.line",
                "comment.block",
                "comment.block.documentation",
                "punctuation.definition.comment",
            ],
            "settings": {"foreground": "#8492A6", "fontStyle": "italic"},
        },
        {
            "name": "Keywords & Control Flow",
            "scope": [
                "keyword",
                "keyword.control",
                "storage",
                "storage.type",
            ],
            "settings": {"foreground": "#79B8FF"},
        },
        {
            "name": "Modifiers, Lifetimes, Decorators, Preprocessor",
            "scope": [
                "storage.modifier",
                "storage.modifier.lifetime",
                "entity.name.label",
                "meta.decorator",
                "entity.other.attribute-name",
                "meta.preprocessor",
            ],
            "settings": {"foreground": "#C792EA"},
        },
        {
            "name": "Operators",
            "scope": ["keyword.operator", "operator"],
            "settings": {"foreground": "#A4B1C4"},
        },
        {
            "name": "Punctuation & Delimiters",
            "scope": ["punctuation"],
            "settings": {"foreground": "#94A1B5"},
        },
        {
            "name": "Strings",
            "scope": ["string", "string.quoted", "string.template"],
            "settings": {"foreground": "#7EE787"},
        },
        {
            "name": "String Escapes & RegExp",
            "scope": ["constant.character.escape", "string.regexp"],
            "settings": {"foreground": "#56D4DD"},
        },
        {
            "name": "Numbers & Language Constants",
            "scope": [
                "constant.numeric",
                "constant.language",
                "support.constant",
                "constant.other",
            ],
            "settings": {"foreground": "#FFB454"},
        },
        {
            "name": "Functions, Methods & Macros",
            "scope": [
                "entity.name.function",
                "entity.name.function.method",
                "entity.name.function.macro",
                "support.function",
            ],
            "settings": {"foreground": "#F2CC60"},
        },
        {
            "name": "Types, Classes, Structs, Namespaces",
            "scope": [
                "entity.name.type",
                "entity.name.class",
                "entity.name.namespace",
                "support.type",
                "support.class",
            ],
            "settings": {"foreground": "#56D4DD"},
        },
        {
            "name": "Variables",
            "scope": ["variable", "variable.other"],
            "settings": {"foreground": "#E6EAF0"},
        },
        {
            "name": "Parameters",
            "scope": ["variable.parameter"],
            "settings": {"foreground": "#FFA657"},
        },
        {
            "name": "Properties & Fields",
            "scope": [
                "variable.other.property",
                "support.type.property-name",
                "variable.other.enummember",
            ],
            "settings": {"foreground": "#9ECBFF"},
        },
        {
            "name": "Tags",
            "scope": ["entity.name.tag"],
            "settings": {"foreground": "#7EE787"},
        },
        {
            "name": "Markdown Headings",
            "scope": ["markup.heading"],
            "settings": {"foreground": "#79B8FF", "fontStyle": "bold"},
        },
        {
            "name": "Markdown Bold",
            "scope": ["markup.bold"],
            "settings": {"foreground": "#FFFFFF", "fontStyle": "bold"},
        },
        {
            "name": "Markdown Italic",
            "scope": ["markup.italic"],
            "settings": {"foreground": "#D2A8FF", "fontStyle": "italic"},
        },
        {
            "name": "Markdown Inline & Fenced Code",
            "scope": ["markup.inline.raw", "markup.fenced_code"],
            "settings": {"foreground": "#FFB454"},
        },
        {
            "name": "Markdown Links",
            "scope": ["markup.underline.link"],
            "settings": {"foreground": "#56D4DD"},
        },
        {
            "name": "Markdown Quotes & Lists",
            "scope": ["markup.quote"],
            "settings": {"foreground": "#A4B1C4", "fontStyle": "italic"},
        },
        {
            "name": "Markdown List Markers",
            "scope": ["markup.list"],
            "settings": {"foreground": "#79B8FF"},
        },
        {
            "name": "Invalid / Error",
            "scope": ["invalid", "invalid.illegal"],
            "settings": {"foreground": "#FF6B6B"},
        },
    ],
}

# Yare Light: crisp pure-white editor canvas with cool archival mist chrome and high-contrast ink tokens.
YARE_LIGHT_THEME = {
    "name": "Yare Light",
    "type": "light",
    "colors": {
        "editor.background": "#FFFFFF",
        "editorGutter.background": "#FFFFFF",
        "sideBar.background": "#F6F8FA",
        "activityBar.background": "#F0F3F7",
        "titleBar.activeBackground": "#F0F3F7",
        "tab.inactiveBackground": "#EEF2F6",
        "editorGroupHeader.tabsBackground": "#F0F3F7",
        "terminal.background": "#FFFFFF",
        "panel.background": "#F6F8FA",
        "editorWidget.background": "#FFFFFF",
        "menu.background": "#FFFFFF",
        "dropdown.background": "#FFFFFF",
        "input.background": "#FFFFFF",
        "list.hoverBackground": "#E9EEF4",
        "editor.lineHighlightBackground": "#F3F7FC",
        "list.activeSelectionBackground": "#DCEBFA",
        "list.inactiveSelectionBackground": "#E6EFF8",
        "sideBar.border": "#DFE5EC",
        "panel.border": "#DFE5EC",
        "editorGroup.border": "#DFE5EC",
        "tab.border": "#DFE5EC",
        "input.border": "#C8D1DC",
        "editorWidget.border": "#C8D1DC",
        "editor.foreground": "#11151C",
        "foreground": "#1B2129",
        "sideBar.foreground": "#1B2129",
        "descriptionForeground": "#3E4752",
        "editorLineNumber.foreground": "#66707D",
        "editorLineNumber.activeForeground": "#1B2129",
        "button.background": "#0969DA",
        "focusBorder": "#0969DA",
        "statusBarItem.remoteBackground": "#117A54",
        "editorCursor.foreground": "#0969DA",
        "editor.selectionBackground": "#9CD0FF80",
        "scrollbarSlider.background": "#6E778144",
        "scrollbarSlider.hoverBackground": "#57606A78",
        "scrollbarSlider.activeBackground": "#424A5399",
        "editorError.foreground": "#CF222E",
        "editorWarning.foreground": "#9A6700",
        "gitDecoration.addedResourceForeground": "#1A7F37",
        "terminal.ansiCyan": "#0B7285",
    },
    "tokenColors": [
        {
            "name": "Comments",
            "scope": [
                "comment",
                "comment.line",
                "comment.block",
                "comment.block.documentation",
                "punctuation.definition.comment",
            ],
            "settings": {"foreground": "#576270", "fontStyle": "italic"},
        },
        {
            "name": "Keywords & Control Flow",
            "scope": [
                "keyword",
                "keyword.control",
                "storage",
                "storage.type",
            ],
            "settings": {"foreground": "#0550AE"},
        },
        {
            "name": "Modifiers, Lifetimes, Decorators, Preprocessor",
            "scope": [
                "storage.modifier",
                "storage.modifier.lifetime",
                "entity.name.label",
                "meta.decorator",
                "entity.other.attribute-name",
                "meta.preprocessor",
            ],
            "settings": {"foreground": "#8250DF"},
        },
        {
            "name": "Operators",
            "scope": ["keyword.operator", "operator"],
            "settings": {"foreground": "#424A53"},
        },
        {
            "name": "Punctuation & Delimiters",
            "scope": ["punctuation"],
            "settings": {"foreground": "#57606A"},
        },
        {
            "name": "Strings",
            "scope": ["string", "string.quoted", "string.template"],
            "settings": {"foreground": "#116329"},
        },
        {
            "name": "String Escapes & RegExp",
            "scope": ["constant.character.escape", "string.regexp"],
            "settings": {"foreground": "#0B7285"},
        },
        {
            "name": "Numbers & Language Constants",
            "scope": [
                "constant.numeric",
                "constant.language",
                "support.constant",
                "constant.other",
            ],
            "settings": {"foreground": "#B54708"},
        },
        {
            "name": "Functions, Methods & Macros",
            "scope": [
                "entity.name.function",
                "entity.name.function.method",
                "entity.name.function.macro",
                "support.function",
            ],
            "settings": {"foreground": "#953800"},
        },
        {
            "name": "Types, Classes, Structs, Namespaces",
            "scope": [
                "entity.name.type",
                "entity.name.class",
                "entity.name.namespace",
                "support.type",
                "support.class",
            ],
            "settings": {"foreground": "#0B7285"},
        },
        {
            "name": "Variables",
            "scope": ["variable", "variable.other"],
            "settings": {"foreground": "#14181F"},
        },
        {
            "name": "Parameters",
            "scope": ["variable.parameter"],
            "settings": {"foreground": "#9A3412"},
        },
        {
            "name": "Properties & Fields",
            "scope": [
                "variable.other.property",
                "support.type.property-name",
                "variable.other.enummember",
            ],
            "settings": {"foreground": "#1D4ED8"},
        },
        {
            "name": "Tags",
            "scope": ["entity.name.tag"],
            "settings": {"foreground": "#116329"},
        },
        {
            "name": "Markdown Headings",
            "scope": ["markup.heading"],
            "settings": {"foreground": "#0550AE", "fontStyle": "bold"},
        },
        {
            "name": "Markdown Bold",
            "scope": ["markup.bold"],
            "settings": {"foreground": "#0B0F17", "fontStyle": "bold"},
        },
        {
            "name": "Markdown Italic",
            "scope": ["markup.italic"],
            "settings": {"foreground": "#6639BA", "fontStyle": "italic"},
        },
        {
            "name": "Markdown Inline & Fenced Code",
            "scope": ["markup.inline.raw", "markup.fenced_code"],
            "settings": {"foreground": "#953800"},
        },
        {
            "name": "Markdown Links",
            "scope": ["markup.underline.link"],
            "settings": {"foreground": "#0969DA"},
        },
        {
            "name": "Markdown Quotes",
            "scope": ["markup.quote"],
            "settings": {"foreground": "#57606A", "fontStyle": "italic"},
        },
        {
            "name": "Markdown List Markers",
            "scope": ["markup.list"],
            "settings": {"foreground": "#0550AE"},
        },
        {
            "name": "Invalid / Error",
            "scope": ["invalid", "invalid.illegal"],
            "settings": {"foreground": "#CF222E"},
        },
    ],
}


def add_zip_bytes(zf: zipfile.ZipFile, arcname: str, data: bytes) -> None:
    info = zipfile.ZipInfo(filename=arcname, date_time=FIXED_ZIP_TIME)
    info.compress_type = zipfile.ZIP_DEFLATED
    info.external_attr = 0o644 << 16
    zf.writestr(info, data, compress_type=zipfile.ZIP_DEFLATED)


def main() -> None:
    DIST_DIR.mkdir(parents=True, exist_ok=True)
    out_path = DIST_DIR / "yare-theme.yare"

    dark_bytes = (json.dumps(YARE_DARK_THEME, indent=2) + "\n").encode("utf-8")
    light_bytes = (json.dumps(YARE_LIGHT_THEME, indent=2) + "\n").encode("utf-8")

    with zipfile.ZipFile(out_path, "w") as zf:
        add_zip_bytes(zf, "plugin.toml", PLUGIN_TOML.encode("utf-8"))
        add_zip_bytes(zf, "README.md", README_MD.encode("utf-8"))
        add_zip_bytes(zf, "themes/yare-dark.json", dark_bytes)
        add_zip_bytes(zf, "themes/yare-light.json", light_bytes)

    print(f"Packed {out_path.relative_to(REPO_ROOT)} ({out_path.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
