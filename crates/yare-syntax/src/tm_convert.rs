use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Map, Value};
use syntect::parsing::SyntaxDefinition;

/// Loads an external TextMate (`.tmLanguage.json`, `.tmLanguage` XML plist) or Sublime
/// (`.sublime-syntax`) grammar file into a `syntect::parsing::SyntaxDefinition`.
///
/// The IDE kernel ships ZERO built-in grammars; all definitions come from external `.vsix` files.
pub fn load_external_grammar(
    path: &Path,
    extra_extensions: &[String],
    fallback_scope: Option<&str>,
) -> Result<SyntaxDefinition> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if ext == "sublime-syntax" {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        return SyntaxDefinition::load_from_str(&raw, true, None)
            .map_err(|e| anyhow!("failed to parse sublime-syntax {}: {e}", path.display()));
    }

    let json = if ext == "json" || path.to_string_lossy().to_ascii_lowercase().ends_with(".tmlanguage.json") {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        let cleaned = strip_jsonc_simple(&raw);
        serde_json::from_str::<Value>(&cleaned)
            .with_context(|| format!("failed to parse JSON grammar {}", path.display()))?
    } else {
        let bytes = fs::read(path)
            .with_context(|| format!("failed to read {}", path.display()))?;
        // Some `.tmLanguage` files are actually JSON; try plist first, fall back to JSONC.
        match plist::Value::from_reader(Cursor::new(&bytes)) {
            Ok(pv) => plist_to_json(pv),
            Err(_) => {
                let text = String::from_utf8_lossy(&bytes);
                let cleaned = strip_jsonc_simple(&text);
                serde_json::from_str::<Value>(&cleaned).with_context(|| {
                    format!("failed to parse plist/JSON grammar {}", path.display())
                })?
            }
        }
    };

    let yaml = tm_json_to_sublime_syntax(&json, extra_extensions, fallback_scope)?;
    SyntaxDefinition::load_from_str(&yaml, true, None)
        .map_err(|e| anyhow!("failed to compile converted TextMate grammar {}: {e}", path.display()))
}

/// Converts a TextMate grammar JSON tree (from `.tmLanguage.json` or `.tmLanguage` plist) into
/// a `syntect`-compatible `.sublime-syntax` YAML document.
pub fn tm_json_to_sublime_syntax(
    root: &Value,
    extra_extensions: &[String],
    fallback_scope: Option<&str>,
) -> Result<String> {
    let Some(obj) = root.as_object() else {
        bail!("TextMate grammar root must be an object");
    };
    let scope_name = obj
        .get("scopeName")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or(fallback_scope)
        .ok_or_else(|| anyhow!("TextMate grammar missing `scopeName`"))?;

    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(scope_name);

    let mut exts: Vec<String> = obj
        .get("fileTypes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(|s| s.trim().trim_start_matches('.').to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    for e in extra_extensions {
        let clean = e.trim().trim_start_matches('.');
        if !clean.is_empty() && !exts.iter().any(|x| x.eq_ignore_ascii_case(clean)) {
            exts.push(clean.to_string());
        }
    }

    // Build stable sanitized context names for every entry in `repository`
    let repo_obj = obj.get("repository").and_then(Value::as_object);
    let mut repo_map: HashMap<String, String> = HashMap::new();
    let mut used_names: HashSet<String> = HashSet::new();
    used_names.insert("main".to_string());
    used_names.insert("prototype".to_string());

    if let Some(repo) = repo_obj {
        let mut keys: Vec<&String> = repo.keys().collect();
        keys.sort();
        for key in keys {
            let mut candidate = sanitize_context_name(key);
            while used_names.contains(&candidate) {
                candidate.push('_');
            }
            used_names.insert(candidate.clone());
            repo_map.insert(key.clone(), candidate);
        }
    }

    let mut yaml = String::with_capacity(4096);
    yaml.push_str("%YAML 1.2\n---\n");
    yaml.push_str(&format!("name: {}\n", yq(name)));
    yaml.push_str(&format!("scope: {}\n", yq(scope_name)));
    yaml.push_str("file_extensions:\n");
    for e in &exts {
        yaml.push_str(&format!("  - {}\n", yq(e)));
    }
    yaml.push_str("contexts:\n");

    // `main` context
    yaml.push_str("  main:\n");
    let main_patterns = obj
        .get("patterns")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut emitted_main = 0usize;
    for rule in main_patterns {
        emitted_main += emit_rule(&mut yaml, rule, 4, &repo_map);
    }
    if emitted_main == 0 {
        yaml.push_str("    []\n");
    }

    // Repository contexts
    if let Some(repo) = repo_obj {
        let mut keys: Vec<&String> = repo.keys().collect();
        keys.sort();
        for key in keys {
            let ctx_name = &repo_map[key];
            yaml.push_str(&format!("  {ctx_name}:\n"));
            let rule = &repo[key];
            let count = if rule.get("match").is_none()
                && rule.get("begin").is_none()
                && rule.get("include").is_none()
                && let Some(pats) = rule.get("patterns").and_then(Value::as_array)
            {
                let mut c = 0;
                for sub in pats {
                    c += emit_rule(&mut yaml, sub, 4, &repo_map);
                }
                c
            } else {
                emit_rule(&mut yaml, rule, 4, &repo_map)
            };
            if count == 0 {
                yaml.push_str("    []\n");
            }
        }
    }

    Ok(yaml)
}

fn emit_rule(
    out: &mut String,
    rule: &Value,
    indent: usize,
    repo_map: &HashMap<String, String>,
) -> usize {
    let Some(obj) = rule.as_object() else {
        return 0;
    };
    let pad = " ".repeat(indent);

    // 1. `include`
    if let Some(inc) = obj.get("include").and_then(Value::as_str) {
        let trimmed = inc.trim();
        if trimmed == "$self" || trimmed == "$base" {
            out.push_str(&format!("{pad}- include: main\n"));
            return 1;
        }
        if let Some(local_key) = trimmed.strip_prefix('#') {
            if let Some(mapped) = repo_map.get(local_key) {
                out.push_str(&format!("{pad}- include: {mapped}\n"));
                return 1;
            }
            return 0;
        }
        // Cross-grammar include (e.g. `source.js` or `source.js#expression`): ignore fragment
        // safely when external scope is referenced so syntect resolves top-level scope cleanly.
        let base_scope = trimmed.split('#').next().unwrap_or(trimmed).trim();
        if !base_scope.is_empty() && !base_scope.starts_with('$') {
            out.push_str(&format!("{pad}- include: {}\n", yq(&format!("scope:{base_scope}"))));
            return 1;
        }
        return 0;
    }

    // 2. Single-line `match`
    if let Some(raw_re) = obj.get("match").and_then(Value::as_str) {
        let Some((re_str, cap_len)) = prepare_regex(raw_re, false) else {
            return 0;
        };
        out.push_str(&format!("{pad}- match: {}\n", yq(&re_str)));
        if let Some(scope) = obj.get("name").and_then(Value::as_str).filter(|s| !s.trim().is_empty())
        {
            out.push_str(&format!("{pad}  scope: {}\n", yq(scope)));
        }
        if let Some(caps) = obj.get("captures").and_then(Value::as_object) {
            emit_captures(out, caps, indent + 2, cap_len);
        }
        return 1;
    }

    // 3. Multi-line `begin` / `end` (or `while`)
    if let Some(raw_begin) = obj.get("begin").and_then(Value::as_str) {
        let Some((begin_re, begin_caps_len)) = prepare_regex(raw_begin, false) else {
            return 0;
        };
        let end_re_opt = obj
            .get("end")
            .and_then(Value::as_str)
            .and_then(|raw_end| prepare_regex(raw_end, true));

        // If a rule has `while` instead of `end`, close at end-of-line so it never leaks to EOF
        let (end_re, end_caps_len) = match end_re_opt {
            Some(pair) => pair,
            None => (r"(?=\n|$)".to_string(), None),
        };

        out.push_str(&format!("{pad}- match: {}\n", yq(&begin_re)));
        let begin_caps = obj
            .get("beginCaptures")
            .or_else(|| obj.get("captures"))
            .and_then(Value::as_object);
        if let Some(caps) = begin_caps {
            emit_captures(out, caps, indent + 2, begin_caps_len);
        }
        out.push_str(&format!("{pad}  push:\n"));

        let inner_pad = " ".repeat(indent + 4);
        if let Some(scope) = obj.get("name").and_then(Value::as_str).filter(|s| !s.trim().is_empty())
        {
            out.push_str(&format!("{inner_pad}- meta_scope: {}\n", yq(scope)));
        }
        if let Some(cscope) = obj
            .get("contentName")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
        {
            out.push_str(&format!("{inner_pad}- meta_content_scope: {}\n", yq(cscope)));
        }

        let apply_end_last = obj
            .get("applyEndPatternLast")
            .map(|v| v.as_bool() == Some(true) || v.as_i64() == Some(1))
            .unwrap_or(false);

        let emit_end = |out: &mut String| {
            out.push_str(&format!("{inner_pad}- match: {}\n", yq(&end_re)));
            let end_caps = obj
                .get("endCaptures")
                .or_else(|| obj.get("captures"))
                .and_then(Value::as_object);
            if let Some(caps) = end_caps {
                emit_captures(out, caps, indent + 6, end_caps_len);
            }
            out.push_str(&format!("{inner_pad}  pop: true\n"));
        };

        if !apply_end_last {
            emit_end(out);
        }
        if let Some(pats) = obj.get("patterns").and_then(Value::as_array) {
            for sub in pats {
                emit_rule(out, sub, indent + 4, repo_map);
            }
        }
        if apply_end_last {
            emit_end(out);
        }
        return 1;
    }

    // 4. Grouping wrapper `{ "patterns": [...] }`
    if let Some(pats) = obj.get("patterns").and_then(Value::as_array) {
        let mut emitted = 0;
        for sub in pats {
            emitted += emit_rule(out, sub, indent, repo_map);
        }
        return emitted;
    }

    0
}

fn emit_captures(
    out: &mut String,
    caps: &Map<String, Value>,
    indent: usize,
    max_groups: Option<usize>,
) {
    let mut entries: Vec<(usize, &str)> = Vec::new();
    for (k, v) in caps {
        let Ok(idx) = k.parse::<usize>() else {
            continue;
        };
        if let Some(limit) = max_groups
            && idx >= limit
        {
            continue;
        }
        if let Some(scope) = v.get("name").and_then(Value::as_str).filter(|s| !s.trim().is_empty())
        {
            entries.push((idx, scope));
        }
    }
    if entries.is_empty() {
        return;
    }
    entries.sort_by_key(|(idx, _)| *idx);
    let pad = " ".repeat(indent);
    out.push_str(&format!("{pad}captures:\n"));
    for (idx, scope) in entries {
        out.push_str(&format!("{pad}  {idx}: {}\n", yq(scope)));
    }
}

/// Validates and sanitizes an Oniguruma regex for `fancy-regex` (`syntect`).
/// Returns `Some((sanitized_regex, Option<captures_len>))` if usable, or `None` to skip safely.
fn prepare_regex(raw: &str, allow_external_backrefs: bool) -> Option<(String, Option<usize>)> {
    if raw.is_empty() {
        return None;
    }
    if let Ok(re) = fancy_regex::Regex::new(raw) {
        return Some((raw.to_string(), Some(re.captures_len())));
    }

    let cleaned = sanitize_oniguruma_idioms(raw);
    if let Ok(re) = fancy_regex::Regex::new(&cleaned) {
        return Some((cleaned, Some(re.captures_len())));
    }

    // `end` regexes may contain `\1`..`\9` backreferences resolved dynamically against `begin`
    if allow_external_backrefs && has_numbered_backref(&cleaned) {
        let probe = replace_numbered_backrefs_for_probe(&cleaned);
        if fancy_regex::Regex::new(&probe).is_ok() {
            return Some((cleaned, None));
        }
    }

    tracing::debug!("skipping unsupported Oniguruma regex in external grammar: {raw}");
    None
}

fn sanitize_oniguruma_idioms(raw: &str) -> String {
    // Strip possessive modifiers (`*+`, `++`, `?+`) outside escapes and replace `\G` anchor
    let mut out = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            if chars[i + 1] == 'G' {
                out.push('^');
                i += 2;
                continue;
            }
            out.push(chars[i]);
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if matches!(chars[i], '*' | '+' | '?') && chars.get(i + 1) == Some(&'+') {
            out.push(chars[i]);
            i += 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn has_numbered_backref(s: &str) -> bool {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'\\' {
            if bytes[i + 1].is_ascii_digit() && bytes[i + 1] != b'0' {
                return true;
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    false
}

fn replace_numbered_backrefs_for_probe(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            if bytes[i + 1].is_ascii_digit() && bytes[i + 1] != b'0' {
                out.push('X');
                i += 2;
                continue;
            }
            out.push(bytes[i] as char);
            out.push(bytes[i + 1] as char);
            i += 2;
            continue;
        }
        out.push(bytes[i] as char);
        i += 1;
    }
    out
}

fn sanitize_context_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 3);
    out.push_str("tm_");
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    out
}

fn yq(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

fn plist_to_json(val: plist::Value) -> Value {
    match val {
        plist::Value::Array(arr) => Value::Array(arr.into_iter().map(plist_to_json).collect()),
        plist::Value::Dictionary(dict) => {
            let mut m = Map::new();
            for (k, v) in dict {
                m.insert(k, plist_to_json(v));
            }
            Value::Object(m)
        }
        plist::Value::Boolean(b) => Value::Bool(b),
        plist::Value::String(s) => Value::String(s),
        plist::Value::Integer(n) => n
            .as_signed()
            .map(|i| Value::Number(i.into()))
            .or_else(|| n.as_unsigned().map(|u| Value::Number(u.into())))
            .unwrap_or(Value::Null),
        plist::Value::Real(f) => serde_json::Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn strip_jsonc_simple(input: &str) -> String {
    let input = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0;
    let mut in_str = false;

    while i < len {
        if in_str {
            let ch = input[i..].chars().next().unwrap();
            out.push(ch);
            if ch == '\\' && i + 1 < len {
                let next = input[i + 1..].chars().next().unwrap();
                out.push(next);
                i += 1 + next.len_utf8();
                continue;
            }
            if ch == '"' {
                in_str = false;
            }
            i += ch.len_utf8();
            continue;
        }
        if bytes[i] == b'"' {
            in_str = true;
            out.push('"');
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
                    out.push('\n');
                }
                i += 1;
            }
            i = (i + 2).min(len);
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }

    // Strip trailing commas before `}` or `]`
    let b2 = out.as_bytes();
    let mut cleaned = String::with_capacity(b2.len());
    let mut j = 0;
    let mut in_s = false;
    while j < b2.len() {
        if in_s {
            let ch = out[j..].chars().next().unwrap();
            cleaned.push(ch);
            if ch == '\\' && j + 1 < b2.len() {
                let next = out[j + 1..].chars().next().unwrap();
                cleaned.push(next);
                j += 1 + next.len_utf8();
                continue;
            }
            if ch == '"' {
                in_s = false;
            }
            j += ch.len_utf8();
            continue;
        }
        if b2[j] == b'"' {
            in_s = true;
            cleaned.push('"');
            j += 1;
            continue;
        }
        if b2[j] == b',' {
            let mut k = j + 1;
            while k < b2.len() && b2[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < b2.len() && matches!(b2[k], b'}' | b']') {
                j += 1;
                continue;
            }
        }
        let ch = out[j..].chars().next().unwrap();
        cleaned.push(ch);
        j += ch.len_utf8();
    }
    cleaned
}
