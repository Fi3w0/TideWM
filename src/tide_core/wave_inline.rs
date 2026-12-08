//! wave_inline: one-line Wave blocks, expanded to their multi-line form.
//!
//! `border { width = 2 }` parses exactly like
//!
//! ```text
//! border {
//! width = 2
//! }
//! ```
//!
//! Both the compiler and the formatter call [`expand_inline_block`], so
//! the grammar of the one-line form lives in one place. The module is
//! deliberately dependency-free: the standalone `wavefmt` binary pulls it
//! in through `wave_fmt.rs`.
//!
//! The rules (see `WAVE.md`, "Inline blocks"):
//!
//! - entries inside the braces are separated by whitespace or `;`; a new
//!   entry starts wherever a bare `key =` appears, after a `;`, or after
//!   a nested block's `}`;
//! - nested blocks may be inline too;
//! - a nested block that follows a leaf needs a `;` in front of it;
//! - only one block per line, followed by nothing but a comment;
//! - only leaves, nested blocks, `@` definitions and calls may appear
//!   inside; statements such as `if` or `bind` need the multi-line form.

/// The words a line may not start with as a config key.
pub(crate) fn is_reserved_word(word: &str) -> bool {
    matches!(
        word,
        "bind"
            | "include"
            | "fn"
            | "script"
            | "on"
            | "if"
            | "elseif"
            | "else"
            | "for"
            | "while"
            | "do"
            | "end"
            | "local"
            | "function"
            | "return"
    )
}

/// The characters of `text` that sit outside double-quoted strings, with
/// their byte offsets. A backslash escapes the next character in a string.
fn outside_quotes(text: &str) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut in_quotes = false;
    let mut escaped = false;
    text.char_indices().filter(move |&(_, ch)| {
        if in_quotes {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_quotes = false;
            }
            false
        } else if ch == '"' {
            in_quotes = true;
            false
        } else {
            true
        }
    })
}

/// Does `ident =` (a lone `=`, not `==`) start at byte `at` of `text`?
fn starts_assignment(text: &str, at: usize) -> bool {
    let rest = &text[at..];
    let name = rest
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    if name == 0 || rest.as_bytes()[0].is_ascii_digit() {
        return false;
    }
    let after = rest[name..].trim_start();
    after.starts_with('=') && !after.starts_with("==")
}

/// Does `text` hold a `}` outside quotes that no `{` in it opened? A
/// leaf such as `width = 2 }` is a block closed on the wrong line.
pub(crate) fn has_stray_close(text: &str) -> bool {
    let mut open = 0usize;
    for (_, ch) in outside_quotes(text) {
        match ch {
            '{' => open += 1,
            '}' if open == 0 => return true,
            '}' => open -= 1,
            _ => {}
        }
    }
    false
}

/// Splits the text between a block's braces into its entries: at `;`, at
/// the `}` that closes a nested block, and in front of every bare `key =`.
fn split_entries(body: &str) -> Vec<&str> {
    let (mut entries, mut start) = (Vec::new(), 0usize);
    let (mut braces, mut parens) = (0usize, 0usize);
    for (i, ch) in outside_quotes(body) {
        match ch {
            '(' | '[' => parens += 1,
            ')' | ']' => parens = parens.saturating_sub(1),
            '{' => braces += 1,
            '}' => {
                braces = braces.saturating_sub(1);
                if braces == 0 && parens == 0 {
                    entries.push(&body[start..=i]);
                    start = i + 1;
                }
            }
            ';' if braces == 0 && parens == 0 => {
                entries.push(&body[start..i]);
                start = i + 1;
            }
            c if braces == 0
                && parens == 0
                && (c.is_ascii_alphabetic() || c == '_')
                && i > start
                && !body[start..i].trim().is_empty()
                && body[..i].ends_with(char::is_whitespace)
                && starts_assignment(body, i) =>
            {
                entries.push(&body[start..i]);
                start = i;
            }
            _ => {}
        }
    }
    entries.push(&body[start..]);
    entries
        .into_iter()
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect()
}

/// Expands one inline entry into `out`: a nested block becomes its own
/// multi-line lines, anything else (a leaf, a definition, a call) stays
/// one line for the line parser to judge.
fn expand_entry(entry: &str, out: &mut Vec<String>) -> Result<(), String> {
    if let Some(nested) = expand_inline_block(entry)? {
        out.extend(nested);
        return Ok(());
    }
    let first = entry.split_whitespace().next().unwrap_or("");
    if is_reserved_word(first) {
        return Err(format!(
            "`{first}` cannot appear inside a one-line block; write the block over several lines"
        ));
    }
    if let Some(brace) = outside_quotes(entry)
        .find(|&(_, c)| c == '{')
        .map(|(i, _)| i)
    {
        let head_has_assignment = outside_quotes(&entry[..brace]).any(|(_, c)| c == '=');
        return Err(if head_has_assignment {
            "a nested block that follows a leaf needs a `;` in front of it, and leaf values cannot contain `{`; quote the value or use the multi-line form".to_string()
        } else {
            format!("cannot read `{entry}` as a nested block")
        });
    }
    out.push(entry.to_string());
    Ok(())
}

/// Expands a one-line block into the multi-line lines it stands for.
///
/// `line` is one source line without its comment. Returns `Ok(None)` when
/// the line is not a one-line block (a leaf, a call, a statement, or a
/// multi-line opener ending in `{`). The result is the opener, the body
/// entries one per line (nested blocks expanded the same way), and the
/// closing `}`; an empty block is just the opener and the closer.
pub(crate) fn expand_inline_block(line: &str) -> Result<Option<Vec<String>>, String> {
    let line = line.trim();
    if line.ends_with('{') {
        return Ok(None);
    }
    let Some(open) = outside_quotes(line)
        .find(|&(_, c)| c == '{')
        .map(|(i, _)| i)
    else {
        return Ok(None);
    };
    let head = line[..open].trim();
    let (keyword, header) = head.split_once(char::is_whitespace).unwrap_or((head, ""));
    if outside_quotes(head).any(|(_, c)| matches!(c, '=' | '(' | '[')) || is_reserved_word(keyword)
    {
        return Ok(None);
    }
    if keyword.is_empty() {
        return Err("expected a block name before `{`".to_string());
    }
    if !keyword
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Ok(None);
    }

    let mut depth = 0usize;
    let mut close = None;
    for (i, ch) in outside_quotes(line).filter(|&(i, _)| i >= open) {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(close) = close else {
        return Err(format!(
            "`{keyword}` opens a block with `{{` but the line never closes it; close it with `}}` on the same line, or end the line with `{{` and put the entries on the lines below"
        ));
    };
    let after = line[close + 1..].trim().trim_start_matches(';').trim();
    if !after.is_empty() {
        return Err(format!(
            "unexpected `{after}` after the closing `}}` of a one-line block; put one block on each line"
        ));
    }

    let mut out = vec![if header.is_empty() {
        format!("{keyword} {{")
    } else {
        format!("{keyword} {} {{", header.trim())
    }];
    for entry in split_entries(&line[open + 1..close]) {
        expand_entry(entry, &mut out)?;
    }
    out.push("}".to_string());
    Ok(Some(out))
}

#[cfg(test)]
#[path = "wave_inline_tests.rs"]
mod tests;
