use sweeteditor::{FONT_STYLE_BOLD, FONT_STYLE_ITALIC, FONT_STYLE_NORMAL, TextStyle};

/// Ordered list of Tree-sitter capture names recognized by `yare-syntax`.
/// Index `i` maps to SweetEditor style ID `(i + 1) as u32`.
pub const HIGHLIGHT_NAMES: &[&str] = &[
    "comment",               // 1
    "keyword",               // 2
    "type",                  // 3
    "type.builtin",          // 4
    "function",              // 5
    "function.builtin",      // 6
    "function.method",       // 7
    "function.macro",        // 8
    "string",                // 9
    "escape",                // 10
    "number",                // 11
    "constant",              // 12
    "constant.builtin",      // 13
    "property",              // 14
    "operator",              // 15
    "attribute",             // 16
    "variable.builtin",      // 17
    "variable.parameter",    // 18
    "punctuation.bracket",   // 19
    "punctuation.delimiter", // 20
    "label",                 // 21
    "constructor",           // 22
];

const fn argb(a: u8, r: u8, g: u8, b: u8) -> i32 {
    u32::from_be_bytes([a, r, g, b]) as i32
}

/// Returns the SweetEditor batch text style table matching `HIGHLIGHT_NAMES`.
/// Styled with a calm, high-legibility Tokyo Night / One Dark hybrid palette.
pub fn dark_syntax_styles() -> Vec<(u32, TextStyle)> {
    let entries: &[(i32, i32)] = &[
        (argb(0xFF, 0x67, 0x72, 0x89), FONT_STYLE_ITALIC), // 1: comment
        (argb(0xFF, 0xBB, 0x9A, 0xF7), FONT_STYLE_BOLD),   // 2: keyword
        (argb(0xFF, 0xE0, 0xAF, 0x68), FONT_STYLE_NORMAL), // 3: type
        (argb(0xFF, 0x2A, 0xC3, 0xDE), FONT_STYLE_NORMAL), // 4: type.builtin
        (argb(0xFF, 0x7A, 0xA2, 0xF7), FONT_STYLE_NORMAL), // 5: function
        (argb(0xFF, 0x7D, 0xCF, 0xFF), FONT_STYLE_NORMAL), // 6: function.builtin
        (argb(0xFF, 0x7A, 0xA2, 0xF7), FONT_STYLE_NORMAL), // 7: function.method
        (argb(0xFF, 0x7D, 0xCF, 0xFF), FONT_STYLE_BOLD),   // 8: function.macro
        (argb(0xFF, 0x9E, 0xCE, 0x6A), FONT_STYLE_NORMAL), // 9: string
        (argb(0xFF, 0x89, 0xDD, 0xFF), FONT_STYLE_NORMAL), // 10: escape
        (argb(0xFF, 0xFF, 0x9E, 0x64), FONT_STYLE_NORMAL), // 11: number
        (argb(0xFF, 0xFF, 0x9E, 0x64), FONT_STYLE_NORMAL), // 12: constant
        (argb(0xFF, 0xFF, 0x9E, 0x64), FONT_STYLE_BOLD),   // 13: constant.builtin
        (argb(0xFF, 0x73, 0xDA, 0xCA), FONT_STYLE_NORMAL), // 14: property
        (argb(0xFF, 0x89, 0xDD, 0xFF), FONT_STYLE_NORMAL), // 15: operator
        (argb(0xFF, 0xE0, 0xAF, 0x68), FONT_STYLE_ITALIC), // 16: attribute
        (argb(0xFF, 0xF7, 0x76, 0x8E), FONT_STYLE_NORMAL), // 17: variable.builtin
        (argb(0xFF, 0xE0, 0xAF, 0x68), FONT_STYLE_NORMAL), // 18: variable.parameter
        (argb(0xFF, 0xA9, 0xB1, 0xD6), FONT_STYLE_NORMAL), // 19: punctuation.bracket
        (argb(0xFF, 0x89, 0xDD, 0xFF), FONT_STYLE_NORMAL), // 20: punctuation.delimiter
        (argb(0xFF, 0xF7, 0x76, 0x8E), FONT_STYLE_ITALIC), // 21: label
        (argb(0xFF, 0xE0, 0xAF, 0x68), FONT_STYLE_NORMAL), // 22: constructor
    ];

    entries
        .iter()
        .enumerate()
        .map(|(idx, &(color, font_style))| {
            (
                (idx + 1) as u32,
                TextStyle {
                    color,
                    background_color: 0,
                    font_style,
                },
            )
        })
        .collect()
}
