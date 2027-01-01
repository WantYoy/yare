use sweeteditor::{
    FONT_STYLE_BOLD, FONT_STYLE_ITALIC, FONT_STYLE_NORMAL, FONT_STYLE_STRIKETHROUGH, TextStyle,
};
use syntect::parsing::ScopeStack;

/// Input token color rule loaded dynamically from an external VS Code `.vsix` theme.
#[derive(Debug, Clone)]
pub struct TokenColorRuleInput {
    pub scopes: Vec<String>,
    pub foreground: Option<String>,
    pub background: Option<String>,
    pub font_style: Option<String>,
}

#[derive(Debug, Clone)]
struct CompiledRule {
    /// Dot-separated lowercase TextMate scope prefix (e.g. `"keyword.control"`).
    prefix: String,
    specificity: usize,
    style_id: u32,
}

/// Dynamic TextMate + LSP semantic token style table registered with SweetEditor.
///
/// Populated from the active external `.vsix` color theme (`TokenPalette::from_vscode_rules`).
/// When no theme extension is installed, `TokenPalette::neutral_fallback()` provides a minimal,
/// unbranded neutral base so installed grammar/LSP extensions remain readable out of the box.
#[derive(Debug, Clone)]
pub struct TokenPalette {
    styles: Vec<(u32, TextStyle)>,
    rules: Vec<CompiledRule>,
    deprecated_style_id: u32,
}

impl Default for TokenPalette {
    fn default() -> Self {
        Self::neutral_fallback()
    }
}

impl TokenPalette {
    /// Minimal neutral token style fallback used only when no external theme `.vsix` is active.
    pub fn neutral_fallback() -> Self {
        let base_rules = vec![
            TokenColorRuleInput {
                scopes: vec!["comment".into(), "punctuation.definition.comment".into()],
                foreground: Some("#7C8594".into()),
                background: None,
                font_style: Some("italic".into()),
            },
            TokenColorRuleInput {
                scopes: vec!["keyword".into(), "storage".into()],
                foreground: Some("#7AA2F7".into()),
                background: None,
                font_style: None,
            },
            TokenColorRuleInput {
                scopes: vec!["string".into()],
                foreground: Some("#9ECE6A".into()),
                background: None,
                font_style: None,
            },
            TokenColorRuleInput {
                scopes: vec!["constant.numeric".into(), "constant.language".into()],
                foreground: Some("#E0AF68".into()),
                background: None,
                font_style: None,
            },
            TokenColorRuleInput {
                scopes: vec!["entity.name.function".into(), "support.function".into()],
                foreground: Some("#DCDCAA".into()),
                background: None,
                font_style: None,
            },
            TokenColorRuleInput {
                scopes: vec![
                    "entity.name.type".into(),
                    "support.type".into(),
                    "entity.name.class".into(),
                ],
                foreground: Some("#4EC9B0".into()),
                background: None,
                font_style: None,
            },
            TokenColorRuleInput {
                scopes: vec!["variable".into(), "entity.name.tag".into()],
                foreground: Some("#B4D7F5".into()),
                background: None,
                font_style: None,
            },
            TokenColorRuleInput {
                scopes: vec!["markup.heading".into()],
                foreground: Some("#7AA2F7".into()),
                background: None,
                font_style: Some("bold".into()),
            },
            TokenColorRuleInput {
                scopes: vec!["markup.bold".into()],
                foreground: None,
                background: None,
                font_style: Some("bold".into()),
            },
            TokenColorRuleInput {
                scopes: vec!["markup.italic".into()],
                foreground: None,
                background: None,
                font_style: Some("italic".into()),
            },
            TokenColorRuleInput {
                scopes: vec!["markup.inline.raw".into(), "markup.fenced_code".into()],
                foreground: Some("#CE9178".into()),
                background: None,
                font_style: None,
            },
        ];
        Self::from_vscode_rules(&base_rules)
    }

    /// Compiles a VS Code `.vsix` theme's `tokenColors` into a SweetEditor style table and
    /// longest-prefix TextMate scope matcher.
    pub fn from_vscode_rules(inputs: &[TokenColorRuleInput]) -> Self {
        let mut styles: Vec<(u32, TextStyle)> = Vec::new();
        let mut rules: Vec<CompiledRule> = Vec::new();
        let mut next_id: u32 = 1;

        for input in inputs {
            let fg = input
                .foreground
                .as_deref()
                .and_then(parse_hex_argb)
                .unwrap_or(0);
            let bg = input
                .background
                .as_deref()
                .and_then(parse_hex_argb)
                .unwrap_or(0);
            let font_style = input
                .font_style
                .as_deref()
                .map(parse_font_style)
                .unwrap_or(FONT_STYLE_NORMAL);

            if fg == 0 && bg == 0 && font_style == FONT_STYLE_NORMAL {
                continue;
            }

            let style_id = next_id;
            next_id += 1;
            styles.push((
                style_id,
                TextStyle {
                    color: fg,
                    background_color: bg,
                    font_style,
                },
            ));

            for raw_scope in &input.scopes {
                // Take the rightmost scope selector segment for fast prefix matching
                let selector = raw_scope
                    .split_whitespace()
                    .last()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                if selector.is_empty() {
                    continue;
                }
                let specificity = selector.split('.').count();
                rules.push(CompiledRule {
                    prefix: selector,
                    specificity,
                    style_id,
                });
            }
        }

        let deprecated_style_id = next_id;
        styles.push((
            deprecated_style_id,
            TextStyle {
                color: argb(0xFF, 0x9D, 0x9D, 0x9D),
                background_color: 0,
                font_style: FONT_STYLE_STRIKETHROUGH,
            },
        ));

        Self {
            styles,
            rules,
            deprecated_style_id,
        }
    }

    /// Returns the SweetEditor batch text style table to register on each editor instance.
    pub fn sweeteditor_styles(&self) -> &[(u32, TextStyle)] {
        &self.styles
    }

    /// Returns the first unused positive SweetEditor `style_id` above this palette's entries.
    pub fn next_free_style_id(&self) -> u32 {
        self.deprecated_style_id + 1
    }

    /// Returns the style ID reserved for LSP `deprecated` semantic tokens (strikethrough).
    pub fn deprecated_style_id(&self) -> u32 {
        self.deprecated_style_id
    }

    /// Maps a SweetLine grammar semantic style name (e.g. `"keyword"`, `"class"`, `"method"`,
    /// `"string"`, `"comment"`, `"preprocessor"`, `"annotation"`, or any TextMate-like scope)
    /// dynamically through the active theme's TextMate `tokenColors`.
    pub fn style_id_for_sweetline_style(&self, style_name: &str) -> Option<u32> {
        let lower = style_name.trim().to_ascii_lowercase();
        if lower.is_empty() {
            return None;
        }
        // 1. Direct match if the style name itself is a TextMate scope (e.g. `keyword.control`)
        if let Some(id) = self.match_scope_str(&lower) {
            return Some(id);
        }

        // 2. Standard SweetLine semantic style name -> TextMate scope fallback chain
        let candidates: &[&str] = match lower.as_str() {
            "keyword" | "control" => &["keyword.control", "keyword", "storage.type"],
            "storage" | "modifier" => &["storage.type", "storage.modifier", "keyword"],
            "string" | "char" => &["string.quoted", "string"],
            "number" | "numeric" => &["constant.numeric"],
            "boolean" | "bool" | "null" | "nil" | "builtin" => {
                &["constant.language", "support.constant", "keyword"]
            }
            "constant" => &["constant.other", "constant.language", "variable.other.constant"],
            "comment" | "doc" | "doccomment" => &["comment.block.documentation", "comment"],
            "class" | "type" | "struct" | "enum" | "interface" | "trait" | "typedef" => {
                &["entity.name.type", "entity.name.class", "support.type", "storage.type"]
            }
            "method" | "function" | "func" => {
                &["entity.name.function", "support.function"]
            }
            "macro" => &["entity.name.function.macro", "support.function", "keyword"],
            "variable" | "identifier" => &["variable.other", "variable"],
            "parameter" | "param" => &["variable.parameter", "variable"],
            "property" | "field" | "member" | "key" => {
                &["variable.other.property", "support.type.property-name", "variable"]
            }
            "namespace" | "module" | "package" => {
                &["entity.name.namespace", "entity.name.type", "support.type"]
            }
            "annotation" | "attribute" | "decorator" => {
                &["meta.decorator", "entity.other.attribute-name", "storage.type", "keyword"]
            }
            "preprocessor" | "directive" | "meta" => {
                &["meta.preprocessor", "keyword.control", "keyword"]
            }
            "operator" => &["keyword.operator", "operator"],
            "punctuation" | "delimiter" | "bracket" => &["punctuation"],
            "tag" => &["entity.name.tag", "keyword"],
            "lifetime" | "label" => &["storage.modifier.lifetime", "entity.name.label", "storage", "keyword"],
            "escape" => &["constant.character.escape", "constant.numeric", "string"],
            "regexp" | "regex" => &["string.regexp", "string"],
            "heading" | "title" | "header" | "section" => &["markup.heading", "keyword"],
            "bold" | "strong" => &["markup.bold", "keyword"],
            "italic" | "emphasis" => &["markup.italic", "comment"],
            "link" | "url" => &["markup.underline.link", "string", "keyword"],
            "code" | "raw" | "inlinecode" => &["markup.inline.raw", "markup.fenced_code", "string"],
            "quote" => &["markup.quote", "comment"],
            "list" => &["markup.list", "punctuation", "keyword"],
            "error" | "invalid" => &["invalid.illegal", "invalid"],
            _ => &[],
        };
        for scope in candidates {
            if let Some(id) = self.match_scope_str(scope) {
                return Some(id);
            }
        }
        None
    }

    /// Matches a `syntect` TextMate `ScopeStack` against the compiled theme rules using
    /// deepest-scope + longest-prefix specificity (matching VS Code's TextMate matcher).
    pub fn match_scope_stack(&self, stack: &ScopeStack) -> Option<u32> {
        // Walk from innermost (most specific) scope outward
        for scope in stack.as_slice().iter().rev() {
            let scope_str = scope.build_string().to_ascii_lowercase();
            if let Some(id) = self.match_scope_str(&scope_str) {
                return Some(id);
            }
        }
        None
    }

    /// Matches a single lowercase TextMate scope string (e.g. `"keyword.control.rust"`).
    pub fn match_scope_str(&self, scope_lower: &str) -> Option<u32> {
        let mut best: Option<(usize, usize, u32)> = None;
        for (order, rule) in self.rules.iter().enumerate() {
            if scope_prefix_matches(scope_lower, &rule.prefix) {
                let candidate = (rule.specificity, order, rule.style_id);
                if best.is_none_or(|b| (candidate.0, candidate.1) >= (b.0, b.1)) {
                    best = Some(candidate);
                }
            }
        }
        best.map(|(_, _, id)| id)
    }

    /// Maps an LSP semantic token type + modifiers dynamically through the active `.vsix` theme's
    /// TextMate token rules so LSP semantic highlighting automatically matches any installed theme.
    pub fn style_id_for_lsp_semantic_token(
        &self,
        token_type: &str,
        modifiers: &[String],
    ) -> Option<u32> {
        if modifiers.iter().any(|m| m.eq_ignore_ascii_case("deprecated")) {
            return Some(self.deprecated_style_id);
        }
        let is_readonly = modifiers.iter().any(|m| m.eq_ignore_ascii_case("readonly"));

        let candidates: &[&str] = match token_type.to_ascii_lowercase().as_str() {
            "comment" => &["comment"],
            "keyword" | "modifier" => &["keyword.control", "keyword", "storage.type"],
            "string" => &["string.quoted", "string"],
            "number" => &["constant.numeric"],
            "regexp" => &["string.regexp", "string"],
            "operator" => &["keyword.operator", "operator"],
            "function" => &["entity.name.function", "support.function"],
            "method" => &["entity.name.function.method", "entity.name.function", "support.function"],
            "macro" => &["entity.name.function.macro", "support.function", "keyword"],
            "type" | "class" | "struct" | "interface" | "enum" | "typeparameter" => {
                &["entity.name.type", "entity.name.class", "support.type", "storage.type"]
            }
            "namespace" | "module" => &["entity.name.namespace", "entity.name.type", "support.type"],
            "enummember" => &["variable.other.enummember", "constant.other", "constant.language"],
            "property" => &["variable.other.property", "support.type.property-name", "variable"],
            "parameter" => &["variable.parameter", "variable"],
            "variable" | "event" => {
                if is_readonly {
                    &["variable.other.constant", "constant.other", "variable"]
                } else {
                    &["variable.other", "variable"]
                }
            }
            "decorator" => &["meta.decorator", "entity.name.function", "keyword"],
            _ => &[],
        };

        for scope in candidates {
            if let Some(id) = self.match_scope_str(scope) {
                return Some(id);
            }
        }
        None
    }
}

fn scope_prefix_matches(scope: &str, prefix: &str) -> bool {
    if scope == prefix {
        return true;
    }
    scope
        .strip_prefix(prefix)
        .is_some_and(|rest| rest.starts_with('.'))
}

/// Parses a `#RGB`, `#RGBA`, `#RRGGBB`, or `#RRGGBBAA` hex color into SweetEditor 32-bit ARGB.
pub fn parse_hex_argb(raw: &str) -> Option<i32> {
    let hex = raw.trim().strip_prefix('#')?;
    let (r, g, b, a) = match hex.len() {
        3 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            (r, g, b, 0xFF)
        }
        4 => {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()? * 17;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()? * 17;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()? * 17;
            let a = u8::from_str_radix(&hex[3..4], 16).ok()? * 17;
            (r, g, b, a)
        }
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            (r, g, b, 0xFF)
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            (r, g, b, a)
        }
        _ => return None,
    };
    Some(argb(a, r, g, b))
}

fn parse_font_style(raw: &str) -> i32 {
    let mut style = FONT_STYLE_NORMAL;
    for part in raw.split_whitespace() {
        match part.to_ascii_lowercase().as_str() {
            "bold" => style |= FONT_STYLE_BOLD,
            "italic" => style |= FONT_STYLE_ITALIC,
            "strikethrough" => style |= FONT_STYLE_STRIKETHROUGH,
            _ => {}
        }
    }
    style
}

const fn argb(a: u8, r: u8, g: u8, b: u8) -> i32 {
    u32::from_be_bytes([a, r, g, b]) as i32
}
