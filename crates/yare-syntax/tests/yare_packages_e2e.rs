use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use yare_plugin::{
    FoldRule, GrammarEngine, HostOs, InstallScope, LanguageConfiguration, PluginRegistry,
    PluginSource, install_extension_file, parse_remote_probe_output,
};
use yare_syntax::{
    ExternalGrammarSpec, FoldingRuleSpec, GrammarBackend, LanguageFoldingContext, SyntaxEngine,
    TokenColorRuleInput, TokenPalette, analyze_structure_with_rules,
};

fn dist_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("plugins")
        .join("dist")
}

fn to_syntax_specs(reg: &PluginRegistry) -> Vec<ExternalGrammarSpec> {
    reg.all_grammars()
        .into_iter()
        .map(|g| ExternalGrammarSpec {
            id: g.id,
            backend: match g.engine {
                GrammarEngine::SweetLine => GrammarBackend::SweetLine,
                GrammarEngine::TextMate => GrammarBackend::TextMate,
            },
            language_id: g.language_id,
            syntax_key: g.syntax_key,
            path: g.path,
            inline_style: g.inline_style,
            macros: g.macros,
            extensions: g.extensions,
            filenames: g.filenames,
        })
        .collect()
}

fn fresh_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "yare-e2e-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn all_five_sweetline_yare_packages_install_and_highlight_standalone() {
    let palette = TokenPalette::neutral_fallback();
    let kw_style = palette.style_id_for_sweetline_style("keyword").unwrap();
    let str_style = palette.style_id_for_sweetline_style("string").unwrap();
    let cmt_style = palette.style_id_for_sweetline_style("comment").unwrap();
    let code_style = palette.style_id_for_sweetline_style("code").unwrap();

    struct Case<'a> {
        archive: &'a str,
        files: &'a [(&'a str, &'a str, &'a str)],
        sample_file: &'a str,
        sample_code: &'a str,
        expected_styles: &'a [u32],
    }

    let cases = [
        Case {
            archive: "yare-sweetline-rust.yare",
            files: &[("src/main.rs", "yare.sweetline-rust::sweetline::rust", "rust")],
            sample_file: "src/main.rs",
            sample_code: "// hello rust\npub fn main() {\n    let msg = \"hi\";\n}\n",
            expected_styles: &[cmt_style, kw_style, str_style],
        },
        Case {
            archive: "yare-sweetline-python.yare",
            files: &[
                ("app.py", "yare.sweetline-python::sweetline::python", "python"),
                ("types.pyi", "yare.sweetline-python::sweetline::python", "python"),
            ],
            sample_file: "app.py",
            sample_code: "# python demo\ndef greet(name):\n    return \"hello\"\n",
            expected_styles: &[cmt_style, kw_style, str_style],
        },
        Case {
            archive: "yare-sweetline-golang.yare",
            files: &[
                ("main.go", "yare.sweetline-golang::sweetline::go", "go"),
                ("go.mod", "yare.sweetline-golang::sweetline::go-mod", "go-mod"),
                ("go.work", "yare.sweetline-golang::sweetline::go-mod", "go-mod"),
                ("go.sum", "yare.sweetline-golang::sweetline::go-sum", "go-sum"),
            ],
            sample_file: "main.go",
            sample_code: "// go demo\npackage main\nfunc main() {\n\tprintln(\"hi\")\n}\n",
            expected_styles: &[cmt_style, kw_style, str_style],
        },
        Case {
            archive: "yare-sweetline-markdown.yare",
            files: &[
                ("README.md", "yare.sweetline-markdown::sweetline::markdown", "markdown"),
                ("guide.mdx", "yare.sweetline-markdown::sweetline::markdown", "markdown"),
            ],
            sample_file: "README.md",
            sample_code: "# Title\n\nUse `yare` editor.\n\n```rust\nfn main() {}\n```\n",
            expected_styles: &[kw_style, str_style, code_style],
        },
        Case {
            archive: "yare-sweetline-cpp.yare",
            files: &[
                ("main.c", "yare.sweetline-cpp::sweetline::c", "c"),
                ("header.h", "yare.sweetline-cpp::sweetline::c", "c"),
                ("main.cpp", "yare.sweetline-cpp::sweetline::cpp", "cpp"),
                ("vec.hpp", "yare.sweetline-cpp::sweetline::cpp", "cpp"),
            ],
            sample_file: "main.cpp",
            sample_code: "// cpp demo\nclass Foo {\npublic:\n    const char* s = \"ok\";\n};\n",
            expected_styles: &[cmt_style, kw_style, str_style],
        },
    ];

    for case in cases {
        let plugins_dir = fresh_temp_dir(case.archive);
        let yare_path = dist_dir().join(case.archive);
        assert!(
            yare_path.is_file(),
            "missing packaged plugin {}",
            yare_path.display()
        );

        install_extension_file(&plugins_dir, &yare_path)
            .unwrap_or_else(|e| panic!("failed to install {}: {e:#}", case.archive));

        let reg = PluginRegistry::discover(Some(&plugins_dir), &[], &HashSet::new());
        assert!(
            reg.load_errors().is_empty(),
            "{} load errors: {:?}",
            case.archive,
            reg.load_errors()
        );
        assert_eq!(reg.plugins().len(), 1, "{}", case.archive);

        let mut engine = SyntaxEngine::new();
        let warnings = engine.rebuild(&to_syntax_specs(&reg), &palette);
        assert!(
            warnings.is_empty(),
            "{} rebuild warnings: {:?}",
            case.archive,
            warnings
        );

        for (file, expected_gid, expected_lang) in case.files {
            let matches = reg.matching_grammars_for_path(file);
            assert_eq!(
                matches.len(),
                1,
                "{}: expected exact 1 match for {file}, got {:?}",
                case.archive,
                matches.iter().map(|m| &m.id).collect::<Vec<_>>()
            );
            assert_eq!(matches[0].id, *expected_gid);
            let resolved = reg.resolve_language_for_path(file).unwrap();
            assert_eq!(resolved.id, *expected_lang);
        }

        let gid = reg.matching_grammars_for_path(case.sample_file)[0]
            .id
            .clone();
        let spans = engine.highlight_with_grammar(&gid, case.sample_code, &palette);
        let seen_styles: HashSet<u32> = spans
            .iter()
            .flat_map(|(_, row)| row.iter().map(|s| s.style_id))
            .collect();
        assert!(
            !seen_styles.contains(&palette.deprecated_style_id()),
            "{}: unmapped SweetLine style collided with deprecated/strikethrough style ID {}: {:?}",
            case.archive,
            palette.deprecated_style_id(),
            spans
        );
        for &style in case.expected_styles {
            assert!(
                seen_styles.contains(&style),
                "{}: expected style {style} in {:?}",
                case.archive,
                spans
            );
        }

        // Incremental SweetLine session must also work out of the box without deprecated-ID collisions
        let mut session = engine
            .create_sweetline_session(&gid, case.sample_file, case.sample_code, 4)
            .expect("SweetLine session");
        let vp = session.query_viewport_highlight(0, 10, true, 0).unwrap();
        assert!(
            vp.lines.iter().any(|(_, toks)| !toks.is_empty()),
            "{}: incremental viewport returned no tokens",
            case.archive
        );
        assert!(
            !vp.lines.iter().any(|(_, toks)| toks
                .iter()
                .any(|t| t.style_id == palette.deprecated_style_id())),
            "{}: incremental viewport emitted deprecated/strikethrough style ID {}: {:?}",
            case.archive,
            palette.deprecated_style_id(),
            vp.lines
        );

        let _ = fs::remove_dir_all(&plugins_dir);
    }
}

#[test]
fn combined_install_enables_embedded_code_block_highlighting_in_markdown() {
    let plugins_dir = fresh_temp_dir("combined");
    let archives = [
        "yare-sweetline-rust.yare",
        "yare-sweetline-python.yare",
        "yare-sweetline-golang.yare",
        "yare-sweetline-markdown.yare",
        "yare-sweetline-cpp.yare",
    ];
    for archive in archives {
        install_extension_file(&plugins_dir, &dist_dir().join(archive))
            .unwrap_or_else(|e| panic!("failed to install {archive}: {e:#}"));
    }

    let reg = PluginRegistry::discover(Some(&plugins_dir), &[], &HashSet::new());
    assert!(reg.load_errors().is_empty(), "{:?}", reg.load_errors());
    assert_eq!(reg.plugins().len(), 5);

    let palette = TokenPalette::neutral_fallback();
    let mut engine = SyntaxEngine::new();
    let warnings = engine.rebuild(&to_syntax_specs(&reg), &palette);
    assert!(warnings.is_empty(), "combined warnings: {warnings:?}");
    // rust + python + go + go-mod + go-sum + markdown + c + cpp = 8 SweetLine grammars
    assert_eq!(engine.loaded_grammar_count(), 8);

    let md = "\
# Combined Demo
```rust
fn main() {}
```
```python
def run():
    return True
```
```go
func serve() {}
```
```c
int count = 0;
```
```cpp
class Engine {};
```
```markdown
> 我是markdown
```
```java
class Uninstalled {}
```
";

    let md_gid = reg.matching_grammars_for_path("README.md")[0].id.clone();
    let spans = engine.highlight_with_grammar(&md_gid, md, &palette);
    let kw_style = palette.style_id_for_sweetline_style("keyword").unwrap();
    let cmt_style = palette.style_id_for_sweetline_style("comment").unwrap();
    let code_style = palette.style_id_for_sweetline_style("code").unwrap();

    let has_style_at = |line: u32, col: u32, len: u32, style: u32| -> bool {
        spans.iter().any(|(ln, row)| {
            *ln == line
                && row
                    .iter()
                    .any(|sp| sp.column == col && sp.length == len && sp.style_id == style)
        })
    };

    // Line 2: `fn main() {}` -> `fn` highlighted as Rust keyword!
    assert!(has_style_at(2, 0, 2, kw_style), "Rust embed failed: {spans:?}");
    // Line 5: `def run():` -> `def` highlighted as Python keyword!
    assert!(has_style_at(5, 0, 3, kw_style), "Python embed failed: {spans:?}");
    // Line 9: `func serve() {}` -> `func` highlighted as Go keyword!
    assert!(has_style_at(9, 0, 4, kw_style), "Go embed failed: {spans:?}");
    // Line 12: `int count = 0;` -> `int` highlighted as C keyword!
    assert!(has_style_at(12, 0, 3, kw_style), "C embed failed: {spans:?}");
    // Line 15: `class Engine {};` -> `class` highlighted as C++ keyword!
    assert!(has_style_at(15, 0, 5, kw_style), "C++ embed failed: {spans:?}");
    // Line 18: `> 我是markdown` inside ```markdown -> `>` keyword + `我是markdown` comment!
    assert!(
        has_style_at(18, 0, 1, kw_style)
            && spans
                .iter()
                .any(|(ln, row)| *ln == 18 && row.iter().any(|sp| sp.style_id == cmt_style)),
        "Nested ```markdown embed failed: {spans:?}"
    );
    // Line 21: `class Uninstalled {}` -> uninstalled `java` gracefully falls back to `code` style!
    assert!(
        spans.iter().any(|(ln, row)| *ln == 21 && row.iter().any(|sp| sp.style_id == code_style)),
        "Uninstalled language fallback failed: {spans:?}"
    );

    // Also test go.mod / go.sum / c / cpp highlighting in combined mode
    let gomod_gid = reg.matching_grammars_for_path("go.mod")[0].id.clone();
    let gomod_spans = engine.highlight_with_grammar(
        &gomod_gid,
        "module example.com/yare\n\ngo 1.23\n",
        &palette,
    );
    assert!(
        gomod_spans
            .iter()
            .any(|(ln, row)| *ln == 0 && row.iter().any(|sp| sp.style_id == kw_style)),
        "go.mod failed: {gomod_spans:?}"
    );

    let _ = fs::remove_dir_all(&plugins_dir);
}

#[test]
fn external_yare_theme_package_provides_pure_black_dark_and_light_for_sweetline() {
    let app_plugins = fresh_temp_dir("yare-theme-app");
    let user_plugins = fresh_temp_dir("yare-theme-user");

    install_extension_file(&app_plugins, &dist_dir().join("yare-theme.yare"))
        .expect("install yare-theme.yare");
    install_extension_file(&user_plugins, &dist_dir().join("yare-sweetline-rust.yare"))
        .expect("install rust.yare");

    let reg = PluginRegistry::discover_all(
        Some(&user_plugins),
        &[],
        Some(&app_plugins),
        &HashSet::new(),
    );
    assert!(reg.load_errors().is_empty(), "{:?}", reg.load_errors());
    assert_eq!(reg.plugins().len(), 2);

    let theme_plugin = reg.get_plugin("yare.theme").expect("yare.theme loaded");
    assert_eq!(theme_plugin.source, PluginSource::AppDir);

    let themes = reg.all_themes();
    assert_eq!(themes.len(), 2);
    let dark = reg
        .load_theme("yare.theme::Yare Dark")
        .expect("load Yare Dark");
    let light = reg
        .load_theme("yare.theme::Yare Light")
        .expect("load Yare Light");

    assert_eq!(dark.ui_theme, "vs-dark");
    assert_eq!(
        dark.colors.get("editor.background").map(String::as_str),
        Some("#000000")
    );
    assert_eq!(
        dark.colors.get("sideBar.background").map(String::as_str),
        Some("#000000")
    );
    assert_eq!(
        dark.colors.get("terminal.background").map(String::as_str),
        Some("#000000")
    );

    assert_eq!(light.ui_theme, "vs");
    assert_eq!(
        light.colors.get("editor.background").map(String::as_str),
        Some("#FFFFFF")
    );

    // Compile SweetLine Rust against BOTH Yare Dark & Yare Light palettes and verify every
    // token class maps cleanly with zero deprecated-strikethrough collisions.
    let rust_sample = "pub fn main() {\n    let s = \"hi\";\n    // ok\n}\n";
    let rust_gid = reg.matching_grammars_for_path("src/main.rs")[0].id.clone();

    for theme in [&dark, &light] {
        let rules: Vec<TokenColorRuleInput> = theme
            .token_colors
            .iter()
            .map(|r| TokenColorRuleInput {
                scopes: r.scopes.clone(),
                foreground: r.foreground.clone(),
                background: r.background.clone(),
                font_style: r.font_style.clone(),
            })
            .collect();
        let palette = TokenPalette::from_vscode_rules(&rules);
        let mut engine = SyntaxEngine::new();
        let warnings = engine.rebuild(&to_syntax_specs(&reg), &palette);
        assert!(warnings.is_empty(), "{}: {warnings:?}", theme.label);

        let spans = engine.highlight_with_grammar(&rust_gid, rust_sample, &palette);
        let seen: HashSet<u32> = spans
            .iter()
            .flat_map(|(_, row)| row.iter().map(|s| s.style_id))
            .collect();
        assert!(
            !seen.contains(&palette.deprecated_style_id()),
            "{}: emitted deprecated/strikethrough ID",
            theme.label
        );
        for style_name in ["keyword", "method", "string", "comment", "punctuation"] {
            let sid = palette
                .style_id_for_sweetline_style(style_name)
                .unwrap_or_else(|| panic!("{}: missing `{style_name}` rule", theme.label));
            assert!(
                seen.contains(&sid),
                "{}: missing `{style_name}` token in {spans:?}",
                theme.label
            );
        }
    }

    // Disabling `yare.theme` cleanly removes both themes
    let mut disabled = HashSet::new();
    disabled.insert("yare.theme".to_string());
    let disabled_reg = PluginRegistry::discover_all(
        Some(&user_plugins),
        &[],
        Some(&app_plugins),
        &disabled,
    );
    assert!(disabled_reg.all_themes().is_empty());

    let _ = fs::remove_dir_all(&app_plugins);
    let _ = fs::remove_dir_all(&user_plugins);
}

#[test]
fn yare_rust_analyzer_package_pairs_cleanly_with_sweetline_rust() {
    let plugins_dir = fresh_temp_dir("rust-analyzer-pair");

    install_extension_file(&plugins_dir, &dist_dir().join("yare-rust-analyzer.yare"))
        .expect("install yare-rust-analyzer.yare");
    install_extension_file(&plugins_dir, &dist_dir().join("yare-sweetline-rust.yare"))
        .expect("install yare-sweetline-rust.yare");

    let reg = PluginRegistry::discover(Some(&plugins_dir), &[], &HashSet::new());
    assert!(reg.load_errors().is_empty(), "{:?}", reg.load_errors());
    assert_eq!(reg.plugins().len(), 2);

    // 1. Metadata & README loaded cleanly
    let ra = reg
        .get_plugin("yare.rust-analyzer")
        .expect("yare.rust-analyzer plugin");
    assert!(ra.manifest.readme_path.as_deref().is_some_and(Path::is_file));
    assert_eq!(ra.manifest.license.as_deref(), Some("MIT"));

    // 2. Zero highlighter conflict: only `yare.sweetline-rust` provides the `.rs` syntax grammar
    let grammars = reg.matching_grammars_for_path("/cloud/proj/src/lib.rs");
    assert_eq!(grammars.len(), 1);
    assert_eq!(grammars[0].id, "yare.sweetline-rust::sweetline::rust");

    // 3. LSP resolves directly to `rust-analyzer` with cargo/procMacro init opts, settings,
    //    cross-platform launch command, multi-strategy install plans, and Cargo tasks
    let lsp = reg
        .resolve_lsp_for_path("/cloud/proj/src/lib.rs")
        .expect("rust-analyzer LSP resolved");
    assert_eq!(lsp.plugin_id, "yare.rust-analyzer");
    assert_eq!(lsp.language_id, "rust");
    assert_eq!(lsp.command, "rust-analyzer");

    let linux_env = parse_remote_probe_output(
        "YARE_OS=Linux\nYARE_ARCH=x86_64\nYARE_UID=1000\nYARE_HOME=/home/dev\nYARE_TOOLS=rustup curl gzip\n",
    );
    let linux_launch = lsp.launch_command_for(&linux_env);
    assert!(linux_launch.contains("rust-analyzer"));
    assert!(linux_launch.contains("rustup run stable rust-analyzer"));
    assert!(linux_launch.contains("/home/dev/.local/share/yare/lsp/yare.rust-analyzer/bin"));

    let plans = lsp.resolve_install_plans(&linux_env);
    assert!(plans.iter().any(|p| p.recommended
        && p.scope == InstallScope::Sandbox
        && p.badge == "Sandbox · GitHub"
        && p.command.contains("/home/dev/.local/share/yare/lsp/yare.rust-analyzer")));
    assert!(plans.iter().any(|p| p.available
        && p.scope == InstallScope::System
        && p.badge == "rustup"
        && p.command.contains("rustup component add 'rust-analyzer'")));

    let init = lsp
        .initialization_options
        .expect("initialization_options present");
    assert_eq!(init["checkOnSave"], serde_json::json!(true));
    assert_eq!(init["procMacro"]["enable"], serde_json::json!(true));
    assert_eq!(
        init["cargo"]["buildScripts"]["enable"],
        serde_json::json!(true)
    );
    let settings = lsp.settings.expect("workspace settings present");
    assert_eq!(settings["rust-analyzer"]["checkOnSave"], serde_json::json!(true));

    // 4. Rust snippets & Cargo Quick Run tasks loaded cleanly
    let snippets = reg.snippets_for_language("rust");
    assert!(
        snippets.len() >= 10,
        "expected curated Rust snippets, got {}",
        snippets.len()
    );
    assert!(snippets.iter().any(|s| s.prefixes.iter().any(|p| p == "fn")));
    assert!(snippets.iter().any(|s| s.prefixes.iter().any(|p| p == "tmod")));

    let tasks = reg.tasks_for_language(Some("rust"), Some(HostOs::Linux));
    assert!(tasks.iter().any(|t| t.name == "Cargo Check"));
    assert!(tasks.iter().any(|t| t.name == "Cargo Test"));

    let _ = fs::remove_dir_all(&plugins_dir);
}

#[test]
fn all_six_official_lsp_yare_packages_resolve_cross_platform_installers_and_tasks() {
    let plugins_dir = fresh_temp_dir("all-lsp-packages");
    for archive in [
        "yare-rust-analyzer.yare",
        "yare-clangd.yare",
        "yare-gopls.yare",
        "yare-basedpyright.yare",
        "yare-marksman.yare",
        "yare-typescript.yare",
    ] {
        install_extension_file(&plugins_dir, &dist_dir().join(archive))
            .unwrap_or_else(|e| panic!("failed to install {archive}: {e:#}"));
    }

    let reg = PluginRegistry::discover(Some(&plugins_dir), &[], &HashSet::new());
    assert!(reg.load_errors().is_empty(), "{:?}", reg.load_errors());
    assert_eq!(reg.plugins().len(), 6);

    let linux_env = parse_remote_probe_output(
        "YARE_OS=Linux\nYARE_ARCH=x86_64\nYARE_UID=1000\nYARE_HOME=/home/dev\nYARE_DISTRO=ubuntu\nYARE_TOOLS=rustup go uv python3 npm curl gzip unzip tar apt-get sudo\n",
    );
    let win_env = parse_remote_probe_output(
        "YARE_OS=windows\nYARE_ARCH=AMD64\nYARE_HOME=C:\\Users\\dev\nYARE_LSP_ROOT=C:\\Users\\dev\\AppData\\Local\\yare\\lsp\nYARE_TOOLS=rustup go uv python npm winget scoop\n",
    );

    let cases = [
        ("src/main.rs", "yare.rust-analyzer", "Sandbox · GitHub", "Sandbox · GitHub", "--version"),
        ("src/main.cpp", "yare.clangd", "Sandbox · GitHub", "Sandbox · GitHub", "--version"),
        ("cmd/app/main.go", "yare.gopls", "Sandbox · go", "Sandbox · go", "version"),
        ("app.py", "yare.basedpyright", "Sandbox · uv venv", "Sandbox · uv venv", "--version"),
        ("docs/README.md", "yare.marksman", "Sandbox · GitHub", "Sandbox · GitHub", "--version"),
        ("src/index.ts", "yare.typescript", "Sandbox · npm", "Sandbox · npm", "--version"),
    ];

    for (file, expected_id, expected_linux_badge, expected_win_badge, expected_ver_arg) in cases {
        let lsp = reg
            .resolve_lsp_for_path(file)
            .unwrap_or_else(|| panic!("expected LSP for {file}"));
        assert_eq!(lsp.plugin_id, expected_id);
        assert!(!lsp.root_markers.is_empty(), "{expected_id} missing root_markers");
        assert!(lsp.config.auto_check_updates, "{expected_id} should enable auto_check_updates by default");
        assert_eq!(
            lsp.config.version_args.first().map(String::as_str),
            Some(expected_ver_arg),
            "{expected_id} version_args mismatch"
        );

        let linux_plans = lsp.resolve_install_plans(&linux_env);
        let linux_rec = linux_plans
            .iter()
            .find(|p| p.recommended)
            .unwrap_or_else(|| panic!("{expected_id} has no recommended Linux plan: {linux_plans:?}"));
        assert_eq!(linux_rec.scope, InstallScope::Sandbox, "{expected_id} must recommend Sandbox on Linux");
        assert_eq!(linux_rec.badge, expected_linux_badge, "{expected_id} linux plan");
        assert!(
            linux_rec.command.contains(&format!("/yare/lsp/{expected_id}")),
            "{expected_id} linux sandbox command must target per-plugin sandbox: {}",
            linux_rec.command
        );
        assert!(
            !linux_rec.command.contains("npm install -g")
                && !linux_rec.command.contains("uv tool install")
                && !linux_rec.command.contains("--user"),
            "{expected_id} linux sandbox command must not pollute user global dirs: {}",
            linux_rec.command
        );

        let win_plans = lsp.resolve_install_plans(&win_env);
        let win_rec = win_plans
            .iter()
            .find(|p| p.recommended)
            .unwrap_or_else(|| panic!("{expected_id} has no recommended Windows plan: {win_plans:?}"));
        assert_eq!(win_rec.scope, InstallScope::Sandbox, "{expected_id} must recommend Sandbox on Windows");
        assert_eq!(win_rec.badge, expected_win_badge, "{expected_id} windows plan");
        assert!(
            win_rec.command.contains(&format!("\\yare\\lsp\\{expected_id}")),
            "{expected_id} windows sandbox command must target per-plugin sandbox: {}",
            win_rec.command
        );
        assert!(
            !win_rec.command.contains("npm install -g")
                && !win_rec.command.contains("uv tool install")
                && !win_rec.command.contains("--user"),
            "{expected_id} windows sandbox command must not pollute user global dirs: {}",
            win_rec.command
        );

        // Dual probe & clean sandbox uninstall commands must resolve on both platforms
        let linux_probe = lsp.dual_probe_command_for(&linux_env);
        assert!(linux_probe.contains("YARE_SYS_PATH="));
        assert!(linux_probe.contains("YARE_SBX_PATH="));
        let linux_rm = lsp.sandbox_uninstall_command_for(&linux_env).unwrap();
        assert!(linux_rm.contains(&format!("/yare/lsp/{expected_id}")));
        let win_rm = lsp.sandbox_uninstall_command_for(&win_env).unwrap();
        assert!(win_rm.contains(&format!("\\yare\\lsp\\{expected_id}")));
    }

    // Verify OS-filtered tasks for Python (`python3` on Linux vs `python` on Windows)
    let py_linux_tasks = reg.tasks_for_language(Some("python"), Some(HostOs::Linux));
    assert!(py_linux_tasks.iter().any(|t| t.command.contains("python3")));
    assert!(!py_linux_tasks.iter().any(|t| t.command == "python \"{file}\""));

    let py_win_tasks = reg.tasks_for_language(Some("python"), Some(HostOs::Windows));
    assert!(py_win_tasks.iter().any(|t| t.command == "python \"{file}\""));
    assert!(!py_win_tasks.iter().any(|t| t.command.contains("python3")));

    let _ = fs::remove_dir_all(&plugins_dir);
}

#[test]
fn delimiter_folding_handles_utf8_cjk_emoji_in_strings_and_real_rust_files() {
    let plugins_dir = fresh_temp_dir("utf8-folding");
    for archive in [
        "yare-rust-analyzer.yare",
        "yare-sweetline-rust.yare",
        "yare-sweetline-golang.yare",
        "yare-sweetline-python.yare",
    ] {
        install_extension_file(&plugins_dir, &dist_dir().join(archive)).unwrap();
    }
    let reg = PluginRegistry::discover(Some(&plugins_dir), &[], &HashSet::new());

    // Regression: multi-byte UTF-8 (CJK, ellipsis `…`, emoji `⚡`) inside `"..."`, `'...'`, `` `...` ``
    let rust_utf8 = "\
fn greet() {
    let msg = \"你好世界 … ⚡ {不匹配花括号}\";
    let ch = '中';
    println!(\"{msg} {ch}\");
}
";
    let rust_res = analyze_file_with_registry(&reg, "src/utf8.rs", rust_utf8);
    assert!(rust_res.fold_regions.iter().any(|r| r.start_line == 0 && r.end_line == 3));

    let go_utf8 = "\
func main() {
\ts := `中文模板字符串 ⚡ {
\t第二行 }`
\t_ = s
}
";
    let go_res = analyze_file_with_registry(&reg, "main.go", go_utf8);
    assert!(go_res.fold_regions.iter().any(|r| r.start_line == 0 && r.end_line == 3));

    let py_utf8 = "\
def demo():
    items = [
        '中文单引号字符串 ⚡ ]',
        \"双引号 … ]\",
    ]
    return items
";
    let py_res = analyze_file_with_registry(&reg, "demo.py", py_utf8);
    assert!(py_res.fold_regions.iter().any(|r| r.start_line == 0 && r.end_line == 5));
    assert!(py_res.fold_regions.iter().any(|r| r.start_line == 1 && r.end_line == 3));

    // Stress test against real large Rust source files in this workspace (thousands of lines + CJK/emoji)
    let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    for rel in [
        "crates/yare-workbench/src/workbench.rs",
        "crates/yare-app/src/elements/sweet_editor.rs",
        "crates/yare-plugin/src/lib.rs",
        "crates/yare-plugin/src/platform.rs",
        "crates/yare-syntax/src/folding.rs",
    ] {
        let src = fs::read_to_string(workspace_root.join(rel))
            .unwrap_or_else(|e| panic!("read {rel}: {e}"));
        let analysis = analyze_file_with_registry(&reg, rel, &src);
        assert!(
            !analysis.fold_regions.is_empty(),
            "expected fold regions for {rel}"
        );
    }

    let _ = fs::remove_dir_all(&plugins_dir);
}

fn to_folding_ctx(cfg: &LanguageConfiguration) -> LanguageFoldingContext {
    LanguageFoldingContext {
        line_comment: cfg.line_comment.clone(),
        block_comment: cfg.block_comment.clone(),
        single_quote_strings: cfg.auto_closing_pairs.contains(&('\'', '\'')),
        backtick_strings: cfg.auto_closing_pairs.contains(&('`', '`')),
        off_side: cfg.folding.as_ref().is_some_and(|f| f.off_side),
        start_marker: cfg.folding.as_ref().and_then(|f| f.start_marker.clone()),
        end_marker: cfg.folding.as_ref().and_then(|f| f.end_marker.clone()),
    }
}

fn to_folding_specs(rules: &[FoldRule]) -> Vec<FoldingRuleSpec> {
    rules
        .iter()
        .map(|r| FoldingRuleSpec {
            kind: r.kind.clone(),
            start: r.start.clone(),
            end: r.end.clone(),
            nested: r.nested,
            include_end: r.include_end,
            opaque: r.opaque,
            fence: r.fence.clone(),
            group: r.group.clone(),
            min_lines: r.min_lines,
            section: r.section.clone(),
            delimiters: r.delimiters.clone(),
            prefix: r.prefix.clone(),
            replace_line: r.replace_line,
            collapsed_text: r.collapsed_text.clone(),
        })
        .collect()
}

fn analyze_file_with_registry(
    reg: &PluginRegistry,
    file_path: &str,
    src: &str,
) -> yare_syntax::StructureAnalysis {
    let lang = reg
        .resolve_language_for_path(file_path)
        .unwrap_or_else(|| panic!("no language resolved for {file_path}"));
    let ctx = lang.configuration.as_ref().map(to_folding_ctx);
    let specs = to_folding_specs(&reg.folding_rules_for_language(&lang.id));
    analyze_structure_with_rules(src, 4, ctx.as_ref(), &specs)
}

#[test]
fn all_packaged_language_plugins_provide_complete_declarative_code_folding() {
    let plugins_dir = fresh_temp_dir("folding-all");
    for archive in [
        "yare-sweetline-rust.yare",
        "yare-rust-analyzer.yare",
        "yare-sweetline-python.yare",
        "yare-sweetline-golang.yare",
        "yare-sweetline-markdown.yare",
        "yare-sweetline-cpp.yare",
    ] {
        install_extension_file(&plugins_dir, &dist_dir().join(archive))
            .unwrap_or_else(|e| panic!("failed to install {archive}: {e:#}"));
    }

    let reg = PluginRegistry::discover(Some(&plugins_dir), &[], &HashSet::new());
    assert!(reg.load_errors().is_empty(), "{:?}", reg.load_errors());

    // 1. Rust: `//!`, `use`, `/* ... */`, `///`, `// #region`, and unindented `{ ... }`
    let rust_src = "\
//! Module doc 1
//! Module doc 2

use std::fs;
use std::io;

/*
 * Block comment
 */

// #region Demo
/// Doc line 1
/// Doc line 2
fn run<'a>(s: &'a str) {
let c = '{';
println!(\"{s} {c}\");
}
// #endregion
";
    let rust = analyze_file_with_registry(&reg, "src/lib.rs", rust_src);
    assert!(rust.fold_regions.iter().any(|r| r.start_line == 0 && r.end_line == 1 && r.start_column == Some(3)));
    assert!(rust.fold_regions.iter().any(|r| r.start_line == 3 && r.end_line == 4 && r.start_column == Some(3)));
    assert!(rust.fold_regions.iter().any(|r| r.start_line == 6 && r.end_line == 8 && r.collapsed_text.as_deref() == Some("… */")));
    assert!(rust.fold_regions.iter().any(|r| r.start_line == 10 && r.end_line == 17));
    assert!(rust.fold_regions.iter().any(|r| r.start_line == 11 && r.end_line == 12 && r.start_column == Some(3)));
    assert!(rust.fold_regions.iter().any(|r| r.start_line == 13 && r.end_line == 15));

    // 2. Python: `from`/`import` group, `# region`, `def`, `"""..."""` docstring, `#` comments
    let py_src = "\
# Header 1
# Header 2
from pathlib import Path
import os

# region Core
def greet():
    \"\"\"
    Multi-line docstring
    \"\"\"
    return 1
# endregion
";
    let py = analyze_file_with_registry(&reg, "app.py", py_src);
    assert!(py.fold_regions.iter().any(|r| r.start_line == 0 && r.end_line == 1 && r.start_column == Some(1)));
    assert!(py.fold_regions.iter().any(|r| r.start_line == 2 && r.end_line == 3 && r.start_column == Some(4)));
    assert!(py.fold_regions.iter().any(|r| r.start_line == 5 && r.end_line == 11));
    assert!(py.fold_regions.iter().any(|r| r.start_line == 6 && r.end_line == 10));
    assert!(py.fold_regions.iter().any(|r| r.start_line == 7 && r.end_line == 9 && r.collapsed_text.as_deref() == Some("… \"\"\"")));

    // 3. Go + go.mod: `/* ... */`, `import (...)`, `{ ... }`, and `require (...)`
    let go_src = "\
/*
Header comment
*/
package main

import (
\t\"fmt\"
\t\"os\"
)

func main() {
\tfmt.Println(os.Args)
}
";
    let go = analyze_file_with_registry(&reg, "main.go", go_src);
    assert!(go.fold_regions.iter().any(|r| r.start_line == 0 && r.end_line == 2 && r.collapsed_text.as_deref() == Some("… */")));
    assert!(go.fold_regions.iter().any(|r| r.start_line == 5 && r.end_line == 8 && r.collapsed_text.as_deref() == Some("… )")));
    assert!(go.fold_regions.iter().any(|r| r.start_line == 10 && r.end_line == 11));

    let gomod_src = "module demo\n\nrequire (\n\texample.com/a v1.0.0\n\texample.com/b v1.2.0\n)\n";
    let gomod = analyze_file_with_registry(&reg, "go.mod", gomod_src);
    assert!(gomod.fold_regions.iter().any(|r| r.start_line == 2 && r.end_line == 4));

    // 4. Markdown: ATX headings, opaque fenced code block, HTML comments, `<!-- #region -->`
    let md_src = "\
# Guide

Intro.

## Example

```python
# not a heading
print(1)
```

<!--
note
-->

## End

Bye.
";
    let md = analyze_file_with_registry(&reg, "README.md", md_src);
    assert!(md.fold_regions.iter().any(|r| r.start_line == 0 && r.end_line == 17));
    assert!(md.fold_regions.iter().any(|r| r.start_line == 4 && r.end_line == 13));
    assert!(md.fold_regions.iter().any(|r| r.start_line == 6 && r.end_line == 9));
    assert!(!md.fold_regions.iter().any(|r| r.start_line == 7), "opaque fence leaked heading fold: {:?}", md.fold_regions);
    assert!(md.fold_regions.iter().any(|r| r.start_line == 11 && r.end_line == 13 && r.collapsed_text.as_deref() == Some("… -->")));
    assert!(md.fold_regions.iter().any(|r| r.start_line == 15 && r.end_line == 17));

    // 5. C/C++: `#include`, `#ifdef..#endif`, `#pragma region`, unindented `namespace`, `/* ... */`
    let cpp_src = "\
/*
 * License
 */
#include <iostream>
#include <vector>

#ifdef DEBUG
int dbg = 1;
#endif

#pragma region Core
namespace demo {
int value = 1;
int other = 2;
}
#pragma endregion
";
    let cpp = analyze_file_with_registry(&reg, "main.cpp", cpp_src);
    assert!(cpp.fold_regions.iter().any(|r| r.start_line == 0 && r.end_line == 2 && r.collapsed_text.as_deref() == Some("… */")));
    assert!(cpp.fold_regions.iter().any(|r| r.start_line == 3 && r.end_line == 4 && r.start_column == Some(8)));
    assert!(cpp.fold_regions.iter().any(|r| r.start_line == 6 && r.end_line == 7));
    assert!(cpp.fold_regions.iter().any(|r| r.start_line == 10 && r.end_line == 15));
    assert!(cpp.fold_regions.iter().any(|r| r.start_line == 11 && r.end_line == 13));

    let _ = fs::remove_dir_all(&plugins_dir);
}

#[test]
fn hello_lang_plugin_example_loads_highlights_and_folds_sample_file() {
    let example_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("plugins")
        .join("examples");
    let hello_dir = example_root.join("hello-lang");
    assert!(hello_dir.join("plugin.toml").is_file());

    // Copy `hello-lang/` into a fresh plugins dir to verify unpacked directory loading (zero packing required)
    let plugins_dir = fresh_temp_dir("hello-lang-example");
    let dest = plugins_dir.join("example.hello-lang");
    copy_dir_recursive(&hello_dir, &dest);

    let reg = PluginRegistry::discover(Some(&plugins_dir), &[], &HashSet::new());
    assert!(reg.load_errors().is_empty(), "{:?}", reg.load_errors());
    let plugin = reg
        .get_plugin("example.hello-lang")
        .expect("hello-lang loaded");
    assert!(plugin.manifest.readme_path.as_deref().is_some_and(Path::is_file));
    assert_eq!(plugin.manifest.grammars.len(), 1);
    assert_eq!(plugin.manifest.themes.len(), 1);
    assert_eq!(plugin.manifest.snippets.len(), 1);
    assert!(plugin.manifest.folding.len() >= 5);

    // Load its theme + compile its SweetLine grammar + highlight `sample.hello`
    let theme = reg
        .load_theme("example.hello-lang::Hello Example Dark")
        .expect("load Hello Example Dark");
    let rules: Vec<TokenColorRuleInput> = theme
        .token_colors
        .iter()
        .map(|r| TokenColorRuleInput {
            scopes: r.scopes.clone(),
            foreground: r.foreground.clone(),
            background: r.background.clone(),
            font_style: r.font_style.clone(),
        })
        .collect();
    let palette = TokenPalette::from_vscode_rules(&rules);
    let mut engine = SyntaxEngine::new();
    let warnings = engine.rebuild(&to_syntax_specs(&reg), &palette);
    assert!(warnings.is_empty(), "hello-lang warnings: {warnings:?}");

    let sample_src = fs::read_to_string(hello_dir.join("sample.hello")).expect("read sample.hello");
    let gid = reg.matching_grammars_for_path("sample.hello")[0].id.clone();
    let spans = engine.highlight_with_grammar(&gid, &sample_src, &palette);
    assert!(spans.len() >= 5, "expected rich syntax spans: {spans:?}");
    assert!(
        !spans
            .iter()
            .flat_map(|(_, row)| row.iter())
            .any(|s| s.style_id == palette.deprecated_style_id()),
        "hello-lang emitted deprecated style ID"
    );

    // Verify snippets
    let snippets = reg.snippets_for_language("hello");
    assert_eq!(snippets.len(), 3);

    // Verify ALL declarative folding modes on `sample.hello`
    let folded = analyze_file_with_registry(&reg, "sample.hello", &sample_src);
    // Block comment `/* ... */` (lines 0..=3) -> `/* … */`
    assert!(folded.fold_regions.iter().any(|r| r.start_line == 0 && r.end_line == 3 && r.collapsed_text.as_deref() == Some("… */")));
    // Consecutive `import` group (lines 5..=7) -> `import …`
    assert!(folded.fold_regions.iter().any(|r| r.start_line == 5 && r.end_line == 7 && r.start_column == Some(6)));
    // Level-2 section `// == 核心逻辑` (line 9..=26)
    assert!(folded.fold_regions.iter().any(|r| r.start_line == 9 && r.end_line == 26));
    // Consecutive `///` doc comments (lines 11..=12) -> `/// …`
    assert!(folded.fold_regions.iter().any(|r| r.start_line == 11 && r.end_line == 12 && r.start_column == Some(3)));
    // `fn greet(name) { ... }` (lines 13..=16) ignoring `{` in string and `}` in comment
    assert!(folded.fold_regions.iter().any(|r| r.start_line == 13 && r.end_line == 16));
    // Nested level-3 section `// === 工具函数` (line 19..=26)
    assert!(folded.fold_regions.iter().any(|r| r.start_line == 19 && r.end_line == 26));
    // `// #region Helpers` .. `// #endregion` (lines 21..=26)
    assert!(folded.fold_regions.iter().any(|r| r.start_line == 21 && r.end_line == 26));
    // Unindented `fn add(a, b) { ... }` (lines 22..=24)
    assert!(folded.fold_regions.iter().any(|r| r.start_line == 22 && r.end_line == 24));
    // Opaque fence block (lines 30..=33) suppressing inner `// ===` on line 31
    assert!(folded.fold_regions.iter().any(|r| r.start_line == 30 && r.end_line == 33));
    assert!(
        !folded.fold_regions.iter().any(|r| r.start_line == 31),
        "fence must mask inner section header on line 31: {:?}",
        folded.fold_regions
    );

    let _ = fs::remove_dir_all(&plugins_dir);
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let ty = entry.file_type().unwrap();
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}
