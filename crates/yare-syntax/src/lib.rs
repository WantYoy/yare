pub mod folding;
pub mod highlighter;
pub mod language;
mod markdown;
pub mod plugin_highlight;
pub mod theme;

pub use folding::{StructureAnalysis, analyze_structure};
pub use highlighter::SyntaxEngine;
pub use language::LanguageId;
pub use plugin_highlight::{CustomHighlightRules, highlight_with_custom_rules};
pub use theme::{HIGHLIGHT_NAMES, dark_syntax_styles, style_id_for_scope};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_languages_from_remote_paths() {
        assert_eq!(LanguageId::from_path("/srv/app/src/main.rs"), Some(LanguageId::Rust));
        assert_eq!(LanguageId::from_path("/opt/script.py"), Some(LanguageId::Python));
        assert_eq!(LanguageId::from_path("/app/index.tsx"), Some(LanguageId::Tsx));
        assert_eq!(LanguageId::from_path("/app/Cargo.toml"), Some(LanguageId::Toml));
        assert_eq!(LanguageId::from_path("/app/README.md"), Some(LanguageId::Markdown));
        assert_eq!(LanguageId::from_path("/app/docs/guide.markdown"), Some(LanguageId::Markdown));
        assert_eq!(LanguageId::from_path("/app/README.unknown"), None);
    }

    #[test]
    fn highlights_rust_and_maps_utf16_columns_with_cjk_and_emoji() {
        let mut engine = SyntaxEngine::new();
        // Line 0: `let msg = "你好🚀"; // 注释`
        // UTF-16 positions on line 0:
        // `let ` = 4, `msg ` = 4, `= ` = 2 -> `"` starts at col 10
        // `"你好🚀"`: `"`(1) + `你`(1) + `好`(1) + `🚀`(2 UTF-16 surrogate pair!) + `"`(1) = 6 UTF-16 units!
        // `; ` = 2 -> `// 注释` starts at col 10 + 6 + 2 = 18!
        let src = "let msg = \"你好🚀\"; // 注释\nfn hello() -> usize { 42 }\n";
        let lines = engine.highlight(LanguageId::Rust, src);
        assert!(lines.len() >= 2);

        let line0 = &lines.iter().find(|(l, _)| *l == 0).unwrap().1;
        // Keyword `let` at col 0, len 3 (style_id 2 = keyword)
        assert!(line0.iter().any(|s| s.column == 0 && s.length == 3 && s.style_id == 2));
        // Comment `// 注释` starts at exact UTF-16 column 18 (style_id 1 = comment)
        assert!(
            line0.iter().any(|s| s.column == 18 && s.style_id == 1),
            "expected comment span at UTF-16 column 18, got {line0:?}"
        );

        let line1 = &lines.iter().find(|(l, _)| *l == 1).unwrap().1;
        // `fn` at col 0, len 2
        assert!(line1.iter().any(|s| s.column == 0 && s.length == 2 && s.style_id == 2));
    }

    #[test]
    fn highlights_python_and_json() {
        let mut engine = SyntaxEngine::new();
        let py = engine.highlight(LanguageId::Python, "def greet(name):\n    return \"hi\"\n");
        assert!(!py.is_empty());

        let json = engine.highlight(LanguageId::Json, "{\"name\": \"yare\", \"port\": 22}\n");
        assert!(!json.is_empty());
    }

    #[test]
    fn analyzes_language_agnostic_indentation_folding_and_guides() {
        let code_src = "\
func main() {
    if ok {
        work()
    }
}
";
        let code = analyze_structure(code_src, 4);
        assert!(
            code.fold_regions
                .iter()
                .any(|r| r.start_line == 0 && r.end_line == 3),
            "expected outer indented block (0..=3), got {:?}",
            code.fold_regions
        );
        assert!(
            code.fold_regions
                .iter()
                .any(|r| r.start_line == 1 && r.end_line == 2),
            "expected inner indented block (1..=2), got {:?}",
            code.fold_regions
        );
        assert!(!code.indent_guides.is_empty());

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
            "expected top-level YAML fold (0..=6), got {:?}",
            yaml.fold_regions
        );
        assert!(
            yaml.fold_regions
                .iter()
                .any(|r| r.start_line == 1 && r.end_line == 4),
            "expected nested YAML fold (1..=4), got {:?}",
            yaml.fold_regions
        );
    }

    #[test]
    fn highlights_source_with_plugin_declarative_rules_and_utf16_columns() {
        let rules = CustomHighlightRules {
            line_comments: vec!["//".to_string()],
            block_comment: Some(("/*".to_string(), "*/".to_string())),
            string_delimiters: vec!['"', '`'],
            keywords: vec!["func".to_string(), "return".to_string()],
            types: vec!["int".to_string(), "string".to_string()],
            constants: vec!["nil".to_string()],
            prefix_rules: vec![("@".to_string(), "attribute".to_string())],
            case_insensitive: false,
        };
        let src = "@route\nfunc greet(s string) int {\n    /* multi\n       comment */\n    return 42 // 你好\n}\n";
        let lines = highlight_with_custom_rules(src, &rules);
        // Line 0: `@route` -> attribute (style 16)
        assert!(lines[0].1.iter().any(|s| s.column == 0 && s.length == 6 && s.style_id == 16));
        // Line 1: `func` (keyword=2), `greet` (function=5), `string` (type=3), `int` (type=3)
        let l1 = &lines.iter().find(|(l, _)| *l == 1).unwrap().1;
        assert!(l1.iter().any(|s| s.column == 0 && s.length == 4 && s.style_id == 2));
        assert!(l1.iter().any(|s| s.column == 5 && s.length == 5 && s.style_id == 5));
        assert!(l1.iter().any(|s| s.column == 13 && s.length == 6 && s.style_id == 3));
        // Line 2 & 3: multi-line block comment (comment=1)
        assert!(lines.iter().any(|(l, s)| *l == 2 && s[0].style_id == 1));
        assert!(lines.iter().any(|(l, s)| *l == 3 && s[0].style_id == 1));
        // Line 4: `return` (keyword=2), `42` (number=11), `// 你好` (comment=1)
        let l4 = &lines.iter().find(|(l, _)| *l == 4).unwrap().1;
        assert!(l4.iter().any(|s| s.style_id == 2));
        assert!(l4.iter().any(|s| s.style_id == 11));
        assert!(l4.iter().any(|s| s.style_id == 1));
    }

    #[test]
    fn highlights_markdown_elements_cjk_and_embedded_code_fences() {
        let mut engine = SyntaxEngine::new();
        let md = "\
# 标题 Heading
- [x] **粗体** 和 `code` 以及 [yare](https://example.com)
> 引用内容
```rust
fn main() { let x = 42; }
```
";
        let lines = engine.highlight(LanguageId::Markdown, md);
        // Line 0: ATX heading (style 29)
        let l0 = &lines.iter().find(|(l, _)| *l == 0).unwrap().1;
        assert!(l0.iter().any(|s| s.column == 0 && s.style_id == 29));
        // Line 1: list marker (35), checked box (3), bold (30), inline code (9), link label (14) + url (34)
        let l1 = &lines.iter().find(|(l, _)| *l == 1).unwrap().1;
        assert!(l1.iter().any(|s| s.style_id == 35));
        assert!(l1.iter().any(|s| s.style_id == 3));
        assert!(l1.iter().any(|s| s.style_id == 30));
        assert!(l1.iter().any(|s| s.style_id == 9));
        assert!(l1.iter().any(|s| s.style_id == 14));
        assert!(l1.iter().any(|s| s.style_id == 34));
        // Line 2: blockquote marker (35) + comment-styled quote text (1)
        let l2 = &lines.iter().find(|(l, _)| *l == 2).unwrap().1;
        assert!(l2.iter().any(|s| s.style_id == 1));
        // Line 3: opening ```rust fence tag (3)
        let l3 = &lines.iter().find(|(l, _)| *l == 3).unwrap().1;
        assert!(l3.iter().any(|s| s.style_id == 3));
        // Line 4: embedded Tree-sitter Rust highlight (`fn` keyword = 2, `42` number = 11)
        let l4 = &lines.iter().find(|(l, _)| *l == 4).unwrap().1;
        assert!(
            l4.iter().any(|s| s.column == 0 && s.length == 2 && s.style_id == 2),
            "expected embedded Rust `fn` keyword highlight inside fenced block, got {l4:?}"
        );
    }
}
