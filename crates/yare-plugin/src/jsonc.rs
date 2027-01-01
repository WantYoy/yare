/// Strips `//` line comments, `/* ... */` block comments, and trailing commas before `}` or `]`
/// outside JSON string literals so VS Code JSONC files (`package.json`, themes, snippets,
/// `language-configuration.json`) parse cleanly with `serde_json`.
pub fn strip_jsonc(input: &str) -> String {
    let input = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut no_comments = String::with_capacity(len);
    let mut i = 0usize;
    let mut in_string = false;

    while i < len {
        if in_string {
            let ch = input[i..].chars().next().unwrap();
            no_comments.push(ch);
            if ch == '\\' && i + 1 < len {
                let next = input[i + 1..].chars().next().unwrap();
                no_comments.push(next);
                i += 1 + next.len_utf8();
                continue;
            }
            if ch == '"' {
                in_string = false;
            }
            i += ch.len_utf8();
            continue;
        }

        if bytes[i] == b'"' {
            in_string = true;
            no_comments.push('"');
            i += 1;
            continue;
        }
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                if bytes[i] == b'\n' {
                    no_comments.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }

        let ch = input[i..].chars().next().unwrap();
        no_comments.push(ch);
        i += ch.len_utf8();
    }

    // Pass 2: remove trailing commas before `}` or `]` outside strings
    let b2 = no_comments.as_bytes();
    let len2 = b2.len();
    let mut out = String::with_capacity(len2);
    let mut j = 0usize;
    let mut in_str = false;

    while j < len2 {
        if in_str {
            let ch = no_comments[j..].chars().next().unwrap();
            out.push(ch);
            if ch == '\\' && j + 1 < len2 {
                let next = no_comments[j + 1..].chars().next().unwrap();
                out.push(next);
                j += 1 + next.len_utf8();
                continue;
            }
            if ch == '"' {
                in_str = false;
            }
            j += ch.len_utf8();
            continue;
        }

        if b2[j] == b'"' {
            in_str = true;
            out.push('"');
            j += 1;
            continue;
        }

        if b2[j] == b',' {
            let mut k = j + 1;
            while k < len2 && b2[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < len2 && matches!(b2[k], b'}' | b']') {
                j += 1;
                continue;
            }
        }

        let ch = no_comments[j..].chars().next().unwrap();
        out.push(ch);
        j += ch.len_utf8();
    }

    out
}

pub fn parse_jsonc(input: &str) -> Result<serde_json::Value, serde_json::Error> {
    let cleaned = strip_jsonc(input);
    serde_json::from_str(&cleaned)
}
