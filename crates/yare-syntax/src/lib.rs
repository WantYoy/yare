pub mod folding;
pub mod textmate;
pub mod theme;
pub mod tm_convert;

pub use folding::{
    FoldingRuleSpec, LanguageFoldingContext, StructureAnalysis, analyze_structure,
    analyze_structure_with_rules,
};
pub use sweetline::{
    EditSummary, HighlightToken, ScopeIndentGuide, SweetLineSession, ViewportHighlight,
};
pub use textmate::{ExternalGrammarSpec, GrammarBackend, SyntaxEngine};
pub use theme::{TokenColorRuleInput, TokenPalette, parse_hex_argb};
pub use tm_convert::{load_external_grammar, tm_json_to_sublime_syntax};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dual_engine_supports_conflicting_textmate_and_sweetline_plugins_independently() {
        let mut engine = SyntaxEngine::new();
        assert_eq!(engine.loaded_grammar_count(), 0);

        let pid = std::process::id();
        let tm_a = std::env::temp_dir().join(format!("yare-tm-a-{pid}.tmLanguage.json"));
        let tm_b = std::env::temp_dir().join(format!("yare-tm-b-{pid}.tmLanguage.json"));
        let sl_c = std::env::temp_dir().join(format!("yare-sl-c-{pid}.json"));

        // Plugin A (TextMate): highlights `alpha` as keyword
        std::fs::write(
            &tm_a,
            r#"{
                "name": "DemoA",
                "scopeName": "source.demo",
                "patterns": [{ "match": "\\balpha\\b", "name": "keyword.control.demo" }]
            }"#,
        )
        .unwrap();

        // Plugin B (TextMate with IDENTICAL scopeName `source.demo`!): highlights `beta` as string
        std::fs::write(
            &tm_b,
            r#"{
                "name": "DemoB",
                "scopeName": "source.demo",
                "patterns": [{ "match": "\\bbeta\\b", "name": "string.quoted.demo" }]
            }"#,
        )
        .unwrap();

        // Plugin C (SweetLine): highlights `gamma` as keyword & `//...` as comment
        std::fs::write(
            &sl_c,
            r#"{
                "name": "demo",
                "fileSuffixes": [".demo"],
                "keywords": { "keyword": ["gamma"] },
                "states": {
                    "default": [
                        { "useKeywords": "keyword" },
                        { "pattern": "//[^\\n]*", "style": "comment" }
                    ]
                }
            }"#,
        )
        .unwrap();

        let palette = TokenPalette::from_vscode_rules(&[
            TokenColorRuleInput {
                scopes: vec!["keyword".into()],
                foreground: Some("#FF0000".into()),
                background: None,
                font_style: Some("bold".into()),
            },
            TokenColorRuleInput {
                scopes: vec!["string".into()],
                foreground: Some("#00FF00".into()),
                background: None,
                font_style: None,
            },
            TokenColorRuleInput {
                scopes: vec!["comment".into()],
                foreground: Some("#888888".into()),
                background: None,
                font_style: Some("italic".into()),
            },
        ]);

        let warnings = engine.rebuild(
            &[
                ExternalGrammarSpec {
                    id: "ext-a::textmate::source.demo".into(),
                    backend: GrammarBackend::TextMate,
                    language_id: Some("demo".into()),
                    syntax_key: "source.demo".into(),
                    path: tm_a.clone(),
                    inline_style: false,
                    macros: vec![],
                    extensions: vec!["demo".into()],
                    filenames: vec![],
                },
                ExternalGrammarSpec {
                    id: "ext-b::textmate::source.demo".into(),
                    backend: GrammarBackend::TextMate,
                    language_id: Some("demo".into()),
                    syntax_key: "source.demo".into(),
                    path: tm_b.clone(),
                    inline_style: false,
                    macros: vec![],
                    extensions: vec!["demo".into()],
                    filenames: vec![],
                },
                ExternalGrammarSpec {
                    id: "ext-c::sweetline::demo".into(),
                    backend: GrammarBackend::SweetLine,
                    language_id: Some("demo".into()),
                    syntax_key: "demo".into(),
                    path: sl_c.clone(),
                    inline_style: false,
                    macros: vec![],
                    extensions: vec!["demo".into()],
                    filenames: vec![],
                },
            ],
            &palette,
        );
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
        assert_eq!(engine.loaded_grammar_count(), 3);

        let src = "alpha beta gamma // hi\n";

        // Selecting Plugin A highlights ONLY `alpha` (col 0, style 1)
        let spans_a = engine.highlight_with_grammar("ext-a::textmate::source.demo", src, &palette);
        assert_eq!(spans_a[0].1.len(), 1);
        assert_eq!(spans_a[0].1[0].column, 0);
        assert_eq!(spans_a[0].1[0].style_id, 1);

        // Selecting Plugin B (same scopeName!) highlights ONLY `beta` (col 6, style 2)
        let spans_b = engine.highlight_with_grammar("ext-b::textmate::source.demo", src, &palette);
        assert_eq!(spans_b[0].1.len(), 1);
        assert_eq!(spans_b[0].1[0].column, 6);
        assert_eq!(spans_b[0].1[0].style_id, 2);

        // Selecting Plugin C (SweetLine) highlights `gamma` (col 11, style 1) and `// hi` (col 17, style 3)
        let spans_c = engine.highlight_with_grammar("ext-c::sweetline::demo", src, &palette);
        assert!(spans_c[0].1.iter().any(|s| s.column == 11 && s.length == 5 && s.style_id == 1));
        assert!(spans_c[0].1.iter().any(|s| s.column == 17 && s.style_id == 3));

        // Incremental SweetLine session works directly from `SyntaxEngine`
        let mut session = engine
            .create_sweetline_session("ext-c::sweetline::demo", "a.demo", src, 4)
            .unwrap();
        let vp = session.query_viewport_highlight(0, 1, true, 0).unwrap();
        assert!(vp.lines[0].1.iter().any(|t| t.start == 11 && t.style_id == 1));

        let _ = std::fs::remove_file(&tm_a);
        let _ = std::fs::remove_file(&tm_b);
        let _ = std::fs::remove_file(&sl_c);
    }

    #[test]
    fn sweetline_prunes_missing_optional_import_syntax_while_preserving_installed_ones() {
        let pid = std::process::id();
        let sub_path = std::env::temp_dir().join(format!("yare-sl-sub-{pid}.json"));
        let host_path = std::env::temp_dir().join(format!("yare-sl-host-{pid}.json"));

        std::fs::write(
            &sub_path,
            r#"{
                "name": "sublang",
                "fileSuffixes": [".sub"],
                "keywords": { "keyword": ["fn"] },
                "states": {
                    "default": [{ "useKeywords": "keyword" }]
                }
            }"#,
        )
        .unwrap();

        std::fs::write(
            &host_path,
            r#"{
                "name": "hostdoc",
                "fileSuffixes": [".hdoc"],
                "fragments": {
                    "close": [{ "pattern": "^```$", "style": "punctuation", "state": "default" }]
                },
                "states": {
                    "default": [
                        { "pattern": "^```sub$", "style": "annotation", "state": "inSub" },
                        { "pattern": "^```missing$", "style": "annotation", "state": "inMissing" },
                        { "pattern": "^#.*$", "style": "heading" }
                    ],
                    "inSub": [
                        { "include": "close" },
                        { "importSyntax": "sublang" }
                    ],
                    "inMissing": [
                        { "include": "close" },
                        { "importSyntax": "not_installed_lang" }
                    ]
                }
            }"#,
        )
        .unwrap();

        let palette = TokenPalette::neutral_fallback();
        let sub_spec = ExternalGrammarSpec {
            id: "ext.sub::sweetline::sublang".into(),
            backend: GrammarBackend::SweetLine,
            language_id: Some("sublang".into()),
            syntax_key: "sublang".into(),
            path: sub_path.clone(),
            inline_style: false,
            macros: vec![],
            extensions: vec!["sub".into()],
            filenames: vec![],
        };
        let host_spec = ExternalGrammarSpec {
            id: "ext.host::sweetline::hostdoc".into(),
            backend: GrammarBackend::SweetLine,
            language_id: Some("hostdoc".into()),
            syntax_key: "hostdoc".into(),
            path: host_path.clone(),
            inline_style: false,
            macros: vec![],
            extensions: vec!["hdoc".into()],
            filenames: vec![],
        };

        let sample = "# Title\n```sub\nfn main\n```\n```missing\nraw code\n```\n";

        // 1. Host installed ALONE (neither `sublang` nor `not_installed_lang` installed) -> compiles cleanly!
        let mut alone = SyntaxEngine::new();
        let warns_alone = alone.rebuild(std::slice::from_ref(&host_spec), &palette);
        assert!(warns_alone.is_empty(), "standalone warnings: {warns_alone:?}");
        let spans_alone = alone.highlight_with_grammar(&host_spec.id, sample, &palette);
        let code_style = palette.style_id_for_sweetline_style("code").unwrap();
        assert!(
            spans_alone
                .iter()
                .any(|(ln, s)| *ln == 2 && s.iter().any(|sp| sp.style_id == code_style)),
            "expected fallback code style on line 2 when sublang is absent: {spans_alone:?}"
        );

        // 2. Host + Sublang installed together -> `sublang` is linked via real `importSyntax`, while
        //    `not_installed_lang` still gracefully falls back to `code`!
        let mut combined = SyntaxEngine::new();
        let warns_combined = combined.rebuild(&[host_spec.clone(), sub_spec], &palette);
        assert!(
            warns_combined.is_empty(),
            "combined warnings: {warns_combined:?}"
        );
        let spans_combined = combined.highlight_with_grammar(&host_spec.id, sample, &palette);
        let kw_style = palette.style_id_for_sweetline_style("keyword").unwrap();
        assert!(
            spans_combined
                .iter()
                .any(|(ln, s)| *ln == 2 && s.iter().any(|sp| sp.column == 0 && sp.length == 2 && sp.style_id == kw_style)),
            "expected embedded sublang `fn` keyword on line 2: {spans_combined:?}"
        );
        assert!(
            spans_combined
                .iter()
                .any(|(ln, s)| *ln == 5 && s.iter().any(|sp| sp.style_id == code_style)),
            "expected fallback code style on line 5 for uninstalled language: {spans_combined:?}"
        );

        let _ = std::fs::remove_file(&sub_path);
        let _ = std::fs::remove_file(&host_path);
    }

    #[test]
    fn analyzes_language_agnostic_indentation_folding_and_guides() {
        let yaml_src = "\
jobs:
  build:
    steps:
      - run: echo hi
      - run: echo ok
  publish:
    needs: build
";
        let yaml = analyze_structure(yaml_src, 2);
        assert!(
            yaml.fold_regions
                .iter()
                .any(|r| r.start_line == 0 && r.end_line == 6),
            "expected top-level indented block (0..=6), got {:?}",
            yaml.fold_regions
        );
        assert!(
            yaml.fold_regions
                .iter()
                .any(|r| r.start_line == 1 && r.end_line == 4),
            "expected nested indented block (1..=4), got {:?}",
            yaml.fold_regions
        );
    }

    #[test]
    fn declarative_folding_supports_fences_sections_groups_markers_and_delimiters() {
        // 1. Markdown-style opaque fences + HTML comments + hierarchical headings
        let md_src = "\
# Chapter 1

Intro text.

## Code Block

```python
# Not a heading inside fenced code!
def helper():
    return 42
```

<!--
multi-line
comment
-->

## Summary

Done.
";
        let md_rules = vec![
            FoldingRuleSpec {
                kind: Some("region".into()),
                fence: Some(r"^\s*(`{3,}|~{3,})".into()),
                ..Default::default()
            },
            FoldingRuleSpec {
                kind: Some("comment".into()),
                start: Some(r"^\s*<!--".into()),
                end: Some(r"-->".into()),
                nested: Some(false),
                opaque: true,
                prefix: Some("<!--".into()),
                collapsed_text: Some("… -->".into()),
                ..Default::default()
            },
            FoldingRuleSpec {
                kind: Some("region".into()),
                section: Some(r"^\s*(#{1,6})(?:\s+|$)".into()),
                ..Default::default()
            },
        ];
        let md = analyze_structure_with_rules(md_src, 4, None, &md_rules);
        // `# Chapter 1` (line 0) folds through line 19 (`Done.`)
        assert!(
            md.fold_regions
                .iter()
                .any(|r| r.start_line == 0 && r.end_line == 19),
            "expected H1 fold 0..=19, got {:?}",
            md.fold_regions
        );
        // `## Code Block` (line 4) stops before `## Summary` (line 17), trimming blank line 16 -> 4..=15
        assert!(
            md.fold_regions
                .iter()
                .any(|r| r.start_line == 4 && r.end_line == 15),
            "expected H2 fold 4..=15, got {:?}",
            md.fold_regions
        );
        // Fenced code block (lines 6..=10) folds cleanly AND suppresses line 7 (`# Not a heading!`)
        assert!(
            md.fold_regions
                .iter()
                .any(|r| r.start_line == 6 && r.end_line == 10),
            "expected fenced code fold 6..=10, got {:?}",
            md.fold_regions
        );
        assert!(
            !md.fold_regions.iter().any(|r| r.start_line == 7),
            "heading inside opaque code fence must not fold: {:?}",
            md.fold_regions
        );
        // HTML comment (lines 12..=15) folds with `<!--` prefix & `… -->` placeholder
        let html_cmt = md
            .fold_regions
            .iter()
            .find(|r| r.start_line == 12 && r.end_line == 15)
            .expect("expected HTML comment fold 12..=15");
        assert_eq!(html_cmt.start_column, Some(4));
        assert_eq!(html_cmt.collapsed_text.as_deref(), Some("… -->"));
        // `## Summary` (line 17..=19)
        assert!(
            md.fold_regions
                .iter()
                .any(|r| r.start_line == 17 && r.end_line == 19),
            "expected H2 Summary fold 17..=19, got {:?}",
            md.fold_regions
        );

        // 2. Code-style consecutive groups, symmetric docstrings, region markers, & delimiters
        //    (verifies lifetimes `'a`, char literal `'{'`, single-line `/* ok */`, and unindented `{}`)
        let code_src = "\
use std::fs;
use std::io;
use std::path::Path;

/* single line comment */
/*
 * block comment
 */
// #region Demo
fn demo<'a>(x: &'a str) {
let ch = '{';
let s = \"}\";
// } ignored comment brace
let ok = x;
}
// #endregion
";
        let lang_ctx = LanguageFoldingContext {
            line_comment: Some("//".into()),
            block_comment: Some(("/*".into(), "*/".into())),
            single_quote_strings: false,
            backtick_strings: false,
            off_side: false,
            start_marker: Some(r"^\s*//\s*#?region\b".into()),
            end_marker: Some(r"^\s*//\s*#?endregion\b".into()),
        };
        let code_rules = vec![
            FoldingRuleSpec {
                kind: Some("comment".into()),
                start: Some(r"^\s*/\*".into()),
                end: Some(r"\*/".into()),
                nested: Some(false),
                opaque: true,
                prefix: Some("/*".into()),
                collapsed_text: Some("… */".into()),
                ..Default::default()
            },
            FoldingRuleSpec {
                kind: Some("imports".into()),
                group: Some(r"^\s*use\b".into()),
                prefix: Some("use".into()),
                ..Default::default()
            },
            FoldingRuleSpec {
                delimiters: Some(("{".into(), "}".into())),
                ..Default::default()
            },
        ];
        let code = analyze_structure_with_rules(code_src, 4, Some(&lang_ctx), &code_rules);
        // `use` group (0..=2) with `start_column = 3` (`use …`)
        let uses = code
            .fold_regions
            .iter()
            .find(|r| r.start_line == 0 && r.end_line == 2)
            .expect("expected use import group fold 0..=2");
        assert_eq!(uses.start_column, Some(3));
        // Single-line `/* single line comment */` (line 4) must NOT fold
        assert!(!code.fold_regions.iter().any(|r| r.start_line == 4));
        // Multi-line `/* ... */` (5..=7) folds as `/* … */`
        let cmt = code
            .fold_regions
            .iter()
            .find(|r| r.start_line == 5 && r.end_line == 7)
            .expect("expected block comment fold 5..=7");
        assert_eq!(cmt.start_column, Some(2));
        assert_eq!(cmt.collapsed_text.as_deref(), Some("… */"));
        // `#region` .. `#endregion` from language-configuration.json (8..=15)
        assert!(
            code.fold_regions
                .iter()
                .any(|r| r.start_line == 8 && r.end_line == 15),
            "expected #region fold 8..=15, got {:?}",
            code.fold_regions
        );
        // Unindented `{ ... }` block on line 9..=13 (line 14 is `}`) despite `'a`, `'{'`, `"}"`, `// }`!
        assert!(
            code.fold_regions
                .iter()
                .any(|r| r.start_line == 9 && r.end_line == 13),
            "expected unindented brace fold 9..=13, got {:?}",
            code.fold_regions
        );

        // 3. Symmetric toggle delimiter (e.g. triple-quoted docstring `"""`)
        let py_src = "\
def run():
    \"\"\"single line\"\"\"
    \"\"\"
    multi-line
    docstring
    \"\"\"
    return 1
";
        let py_rules = vec![FoldingRuleSpec {
            kind: Some("comment".into()),
            start: Some("\"\"\"".into()),
            end: Some("\"\"\"".into()),
            nested: Some(false),
            opaque: true,
            prefix: Some("\"\"\"".into()),
            collapsed_text: Some("… \"\"\"".into()),
            ..Default::default()
        }];
        let py = analyze_structure_with_rules(py_src, 4, None, &py_rules);
        // Line 1 single-line docstring does NOT fold; lines 2..=5 DO fold!
        assert!(!py.fold_regions.iter().any(|r| r.start_line == 1));
        let doc = py
            .fold_regions
            .iter()
            .find(|r| r.start_line == 2 && r.end_line == 5)
            .expect("expected multi-line docstring fold 2..=5");
        assert_eq!(doc.start_column, Some(7));
        assert_eq!(doc.collapsed_text.as_deref(), Some("… \"\"\""));
        // Outer `def run():` folds via indentation fallback (0..=6)
        assert!(py.fold_regions.iter().any(|r| r.start_line == 0 && r.end_line == 6));
    }
}
