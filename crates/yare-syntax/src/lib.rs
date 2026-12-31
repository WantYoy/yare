pub mod highlighter;
pub mod language;
pub mod theme;

pub use highlighter::SyntaxEngine;
pub use language::LanguageId;
pub use theme::{HIGHLIGHT_NAMES, dark_syntax_styles};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_languages_from_remote_paths() {
        assert_eq!(LanguageId::from_path("/srv/app/src/main.rs"), Some(LanguageId::Rust));
        assert_eq!(LanguageId::from_path("/opt/script.py"), Some(LanguageId::Python));
        assert_eq!(LanguageId::from_path("/app/index.tsx"), Some(LanguageId::Tsx));
        assert_eq!(LanguageId::from_path("/app/Cargo.toml"), Some(LanguageId::Toml));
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
}
