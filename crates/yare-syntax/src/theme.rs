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
/// Styled with authentic VS Code Dark+ syntax colors.
pub fn dark_syntax_styles() -> Vec<(u32, TextStyle)> {
    let entries: &[(i32, i32)] = &[
        (argb(0xFF, 0x6A, 0x99, 0x55), FONT_STYLE_ITALIC), // 1: comment (#6A9955)
        (argb(0xFF, 0x56, 0x9C, 0xD6), FONT_STYLE_NORMAL), // 2: keyword (#569CD6)
        (argb(0xFF, 0x4E, 0xC9, 0xB0), FONT_STYLE_NORMAL), // 3: type (#4EC9B0)
        (argb(0xFF, 0x4E, 0xC9, 0xB0), FONT_STYLE_NORMAL), // 4: type.builtin (#4EC9B0)
        (argb(0xFF, 0xDC, 0xDC, 0xAA), FONT_STYLE_NORMAL), // 5: function (#DCDCAA)
        (argb(0xFF, 0xDC, 0xDC, 0xAA), FONT_STYLE_NORMAL), // 6: function.builtin (#DCDCAA)
        (argb(0xFF, 0xDC, 0xDC, 0xAA), FONT_STYLE_NORMAL), // 7: function.method (#DCDCAA)
        (argb(0xFF, 0xC5, 0x86, 0xC0), FONT_STYLE_BOLD),   // 8: function.macro (#C586C0)
        (argb(0xFF, 0xCE, 0x91, 0x78), FONT_STYLE_NORMAL), // 9: string (#CE9178)
        (argb(0xFF, 0xD7, 0xBA, 0x7D), FONT_STYLE_NORMAL), // 10: escape (#D7BA7D)
        (argb(0xFF, 0xB5, 0xCE, 0xA8), FONT_STYLE_NORMAL), // 11: number (#B5CEA8)
        (argb(0xFF, 0x4F, 0xC1, 0xFF), FONT_STYLE_NORMAL), // 12: constant (#4FC1FF)
        (argb(0xFF, 0x56, 0x9C, 0xD6), FONT_STYLE_NORMAL), // 13: constant.builtin (#569CD6)
        (argb(0xFF, 0x9C, 0xDC, 0xFE), FONT_STYLE_NORMAL), // 14: property (#9CDCFE)
        (argb(0xFF, 0xD4, 0xD4, 0xD4), FONT_STYLE_NORMAL), // 15: operator (#D4D4D4)
        (argb(0xFF, 0xC5, 0x86, 0xC0), FONT_STYLE_NORMAL), // 16: attribute (#C586C0)
        (argb(0xFF, 0x56, 0x9C, 0xD6), FONT_STYLE_NORMAL), // 17: variable.builtin (#569CD6)
        (argb(0xFF, 0x9C, 0xDC, 0xFE), FONT_STYLE_NORMAL), // 18: variable.parameter (#9CDCFE)
        (argb(0xFF, 0xDA, 0x70, 0xD6), FONT_STYLE_NORMAL), // 19: punctuation.bracket (#DA70D6)
        (argb(0xFF, 0xD4, 0xD4, 0xD4), FONT_STYLE_NORMAL), // 20: punctuation.delimiter (#D4D4D4)
        (argb(0xFF, 0xC5, 0x86, 0xC0), FONT_STYLE_ITALIC), // 21: label (#C586C0)
        (argb(0xFF, 0x4E, 0xC9, 0xB0), FONT_STYLE_NORMAL), // 22: constructor (#4EC9B0)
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
