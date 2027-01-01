pub mod folding;
pub mod textmate;
pub mod theme;
pub mod tm_convert;

pub use folding::{StructureAnalysis, analyze_structure};
pub use textmate::{ExternalGrammarSpec, SyntaxEngine};
pub use theme::{TokenColorRuleInput, TokenPalette, parse_hex_argb};
pub use tm_convert::{load_external_grammar, tm_json_to_sublime_syntax};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_engine_has_zero_builtin_grammars_and_loads_external_tmlanguage_json() {
        let mut engine = SyntaxEngine::new();
        assert_eq!(engine.loaded_grammar_count(), 0);

        // Write a temporary external `.tmLanguage.json` grammar (zero built-in languages!)
        let tmp = std::env::temp_dir().join(format!("yare-tm-test-{}.tmLanguage.json", std::process::id()));
        std::fs::write(
            &tmp,
            r##"{
                "name": "DemoLang",
                "scopeName": "source.demolang",
                "fileTypes": ["demo"],
                "patterns": [
                    { "include": "#comments" },
                    { "include": "#strings" },
                    { "match": "\\b(fn|let|return)\\b", "name": "keyword.control.demolang" }
                ],
                "repository": {
                    "comments": {
                        "patterns": [
                            { "match": "//.*$", "name": "comment.line.double-slash.demolang" },
                            { "begin": "/\\*", "end": "\\*/", "name": "comment.block.demolang" }
                        ]
                    },
                    "strings": {
                        "begin": "\"",
                        "end": "\"",
                        "name": "string.quoted.double.demolang",
                        "patterns": [
                            { "match": "\\\\.", "name": "constant.character.escape.demolang" }
                        ]
                    }
                }
            }"##,
        )
        .unwrap();

        let warnings = engine.rebuild_from_grammars(&[ExternalGrammarSpec {
            language_id: Some("demolang".to_string()),
            scope_name: "source.demolang".to_string(),
            path: tmp.clone(),
            extensions: vec!["demo".to_string()],
        }]);
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");
        assert_eq!(engine.loaded_grammar_count(), 1);

        // Compile a custom VS Code theme palette and verify UTF-16 highlighting with CJK + Emoji!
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

        // Line 0: `let s = "你好🚀"; // 注释`
        // `let` col 0 len 3 -> keyword (style 1)
        // `"你好🚀"` col 8 len 6 (UTF-16!) -> string (style 2)
        // `// 注释` col 16 -> comment (style 3)
        let src = "let s = \"你好🚀\"; // 注释\n/* multi\n   block */\nfn ok()\n";
        let spans = engine.highlight(Some("demolang"), "/ws/a.demo", src, &palette);
        let l0 = &spans.iter().find(|(l, _)| *l == 0).unwrap().1;
        assert!(
            l0.iter().any(|s| s.column == 0 && s.length == 3 && s.style_id == 1),
            "expected keyword at col 0 len 3, got {l0:?}"
        );
        assert!(
            l0.iter().any(|s| s.column == 8 && s.length == 6 && s.style_id == 2),
            "expected UTF-16 string at col 8 len 6, got {l0:?}"
        );
        assert!(
            l0.iter().any(|s| s.column == 16 && s.style_id == 3),
            "expected UTF-16 comment at col 16, got {l0:?}"
        );
        // Multi-line block comment spans line 1 and line 2
        assert!(spans.iter().any(|(l, s)| *l == 1 && s[0].style_id == 3));
        assert!(spans.iter().any(|(l, s)| *l == 2 && s[0].style_id == 3));

        // LSP semantic token mapping uses the active theme dynamically
        assert_eq!(palette.style_id_for_lsp_semantic_token("keyword", &[]), Some(1));
        assert_eq!(palette.style_id_for_lsp_semantic_token("comment", &[]), Some(3));

        let _ = std::fs::remove_file(&tmp);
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
