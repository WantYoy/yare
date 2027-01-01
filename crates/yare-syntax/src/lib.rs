pub mod folding;
pub mod textmate;
pub mod theme;
pub mod tm_convert;

pub use folding::{StructureAnalysis, analyze_structure};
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
}
