use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use yare_plugin::{GrammarEngine, PluginRegistry, install_extension_file};
use yare_syntax::{ExternalGrammarSpec, GrammarBackend, SyntaxEngine, TokenPalette};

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
```java
class Uninstalled {}
```
";

    let md_gid = reg.matching_grammars_for_path("README.md")[0].id.clone();
    let spans = engine.highlight_with_grammar(&md_gid, md, &palette);
    let kw_style = palette.style_id_for_sweetline_style("keyword").unwrap();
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
    // Line 18: `class Uninstalled {}` -> uninstalled `java` gracefully falls back to `code` style!
    assert!(
        spans.iter().any(|(ln, row)| *ln == 18 && row.iter().any(|sp| sp.style_id == code_style)),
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
