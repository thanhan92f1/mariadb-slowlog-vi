//! Query normalisation ("fingerprinting").
//!
//! Literals become `?`, lists of literals become `(?+)`, multi-row `VALUES`
//! collapse to one group, comments are removed, identifiers are lower-cased and
//! whitespace is normalised, so `WHERE id = 1` and `where id=2` share one
//! fingerprint.

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Value,
    List,
    Punct(char),
}

/// Returns the normalised form of `sql`.
pub fn fingerprint(sql: &str) -> String {
    render(&collapse(tokenize(sql)))
}

/// Stable 16-hex-digit identifier of a fingerprint (64-bit FNV-1a).
pub fn fingerprint_id(fingerprint: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in fingerprint.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn tokenize(sql: &str) -> Vec<Tok> {
    let chars: Vec<char> = sql.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && next == Some('*') {
            i = skip_block_comment(&chars, i + 2);
        } else if c == '#' || (c == '-' && next == Some('-') && is_space_or_end(&chars, i + 2)) {
            i = skip_line(&chars, i);
        } else if c == '\'' || c == '"' {
            i = skip_quoted(&chars, i + 1, c);
            tokens.push(Tok::Value);
        } else if matches!(c, 'x' | 'X' | 'b' | 'B') && next == Some('\'') {
            i = skip_quoted(&chars, i + 2, '\'');
            tokens.push(Tok::Value);
        } else if c == '`' {
            let (name, end) = read_backtick(&chars, i + 1);
            tokens.push(Tok::Word(name.to_lowercase()));
            i = end;
        } else if c.is_ascii_digit() || (c == '.' && next.is_some_and(|n| n.is_ascii_digit())) {
            i = skip_number(&chars, i);
            tokens.push(Tok::Value);
        } else if c == '?' {
            i += 1;
            tokens.push(Tok::Value);
        } else if is_word_char(c) {
            let end = (i..chars.len())
                .find(|&j| !is_word_char(chars[j]))
                .unwrap_or(chars.len());
            let word: String = chars[i..end].iter().collect();
            tokens.push(Tok::Word(word.to_lowercase()));
            i = end;
        } else {
            tokens.push(Tok::Punct(c));
            i += 1;
        }
    }
    tokens
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$' | '@')
}

fn is_space_or_end(chars: &[char], i: usize) -> bool {
    chars.get(i).is_none_or(|c| c.is_whitespace())
}

fn skip_block_comment(chars: &[char], mut i: usize) -> usize {
    while i + 1 < chars.len() {
        if chars[i] == '*' && chars[i + 1] == '/' {
            return i + 2;
        }
        i += 1;
    }
    chars.len()
}

fn skip_line(chars: &[char], start: usize) -> usize {
    chars[start..]
        .iter()
        .position(|&c| c == '\n')
        .map_or(chars.len(), |p| start + p + 1)
}

fn skip_quoted(chars: &[char], mut i: usize, quote: char) -> usize {
    while i < chars.len() {
        let c = chars[i];
        let escaped = c == '\\' || (c == quote && chars.get(i + 1) == Some(&quote));
        if escaped {
            i += 2;
        } else if c == quote {
            return i + 1;
        } else {
            i += 1;
        }
    }
    chars.len()
}

fn read_backtick(chars: &[char], mut i: usize) -> (String, usize) {
    let mut name = String::new();
    while i < chars.len() {
        if chars[i] == '`' {
            if chars.get(i + 1) == Some(&'`') {
                name.push('`');
                i += 2;
                continue;
            }
            return (name, i + 1);
        }
        name.push(chars[i]);
        i += 1;
    }
    (name, chars.len())
}

fn skip_number(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() {
        let c = chars[i];
        let exponent_sign = matches!(c, '+' | '-') && matches!(chars[i - 1], 'e' | 'E');
        if c.is_ascii_alphanumeric() || c == '.' || c == '_' || exponent_sign {
            i += 1;
        } else {
            break;
        }
    }
    i
}

/// Collapses `IN (...)` literal lists and multi-row `VALUES`, drops trailing `;`.
fn collapse(tokens: Vec<Tok>) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        let end = match out.last() {
            Some(Tok::Word(w)) if w == "values" || w == "value" => values_end(&tokens, i),
            Some(Tok::Word(w)) if w == "in" => literal_list_end(&tokens, i),
            _ => None,
        };
        match end {
            Some(end) => {
                let repeats_list = out.len() >= 2
                    && out[out.len() - 1] == Tok::Punct(',')
                    && out[out.len() - 2] == Tok::List;
                if repeats_list {
                    out.pop();
                } else {
                    out.push(Tok::List);
                }
                i = end;
            }
            None => {
                out.push(tokens[i].clone());
                i += 1;
            }
        }
    }
    while out.last() == Some(&Tok::Punct(';')) {
        out.pop();
    }
    out
}

/// `( literal [, literal]* )` starting at `start`; returns the index after `)`.
fn literal_list_end(tokens: &[Tok], start: usize) -> Option<usize> {
    if tokens.get(start) != Some(&Tok::Punct('(')) {
        return None;
    }
    let mut i = start + 1;
    loop {
        if matches!(tokens.get(i), Some(Tok::Punct('-' | '+'))) {
            i += 1;
        }
        match tokens.get(i)? {
            Tok::Value | Tok::List => i += 1,
            Tok::Word(w) if w == "null" => i += 1,
            _ => return None,
        }
        match tokens.get(i)? {
            Tok::Punct(',') => i += 1,
            Tok::Punct(')') => return Some(i + 1),
            _ => return None,
        }
    }
}

/// `( ... ) [, ( ... )]*` after `VALUES`; returns the index after the last `)`.
fn values_end(tokens: &[Tok], start: usize) -> Option<usize> {
    let mut end = group_end(tokens, start)?;
    while tokens.get(end) == Some(&Tok::Punct(',')) {
        match group_end(tokens, end + 1) {
            Some(next) => end = next,
            None => break,
        }
    }
    Some(end)
}

/// Balanced parenthesised group starting at `start`.
fn group_end(tokens: &[Tok], start: usize) -> Option<usize> {
    if tokens.get(start) != Some(&Tok::Punct('(')) {
        return None;
    }
    let mut depth = 0usize;
    for (offset, tok) in tokens[start..].iter().enumerate() {
        match tok {
            Tok::Punct('(') => depth += 1,
            Tok::Punct(')') => {
                depth -= 1;
                if depth == 0 {
                    return Some(start + offset + 1);
                }
            }
            _ => {}
        }
    }
    None
}

fn render(tokens: &[Tok]) -> String {
    let mut out = String::new();
    let mut prev: Option<&Tok> = None;
    for tok in tokens {
        if prev.is_some_and(|p| needs_space(p, tok)) {
            out.push(' ');
        }
        match tok {
            Tok::Word(w) => out.push_str(w),
            Tok::Value => out.push('?'),
            Tok::List => out.push_str("(?+)"),
            Tok::Punct(c) => out.push(*c),
        }
        prev = Some(tok);
    }
    out
}

fn needs_space(prev: &Tok, tok: &Tok) -> bool {
    let tight_after = matches!(prev, Tok::Punct('(' | '.'));
    let tight_before = matches!(tok, Tok::Punct(')' | ',' | ';' | '.'));
    let call = matches!(prev, Tok::Word(_)) && *tok == Tok::Punct('(');
    !(tight_after || tight_before || call || (is_operator(prev) && is_operator(tok)))
}

fn is_operator(tok: &Tok) -> bool {
    matches!(tok, Tok::Punct('<' | '>' | '=' | '!' | '|' | '&' | ':'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_literals() {
        assert_eq!(
            fingerprint("SELECT * FROM orders WHERE customer_email = 'an@example.vn';"),
            "select * from orders where customer_email = ?"
        );
        assert_eq!(
            fingerprint("select *  from Orders\n where customer_email=\"x\""),
            "select * from orders where customer_email = ?"
        );
        assert_eq!(
            fingerprint("SELECT a FROM t WHERE x >= -1.5e-3 AND y <> 0x1F AND z = X'ff'"),
            "select a from t where x >= - ? and y <> ? and z = ?"
        );
    }

    #[test]
    fn keeps_function_arguments() {
        assert_eq!(fingerprint("SELECT SLEEP(2);"), "select sleep(?)");
    }

    #[test]
    fn collapses_in_lists() {
        let one = fingerprint("SELECT id FROM p WHERE c IN (5) LIMIT 50");
        let many = fingerprint("SELECT id FROM p WHERE c IN (3, 7, 12) LIMIT 20");
        assert_eq!(one, "select id from p where c in (?+) limit ?");
        assert_eq!(one, many);
    }

    #[test]
    fn collapses_multi_row_values() {
        assert_eq!(
            fingerprint(
                "INSERT INTO audit_log (user_id, action, created_at)\n\
                 VALUES (7, 'login', NOW()), (8, 'logout', NOW());"
            ),
            "insert into audit_log(user_id, action, created_at) values (?+)"
        );
        assert_eq!(
            fingerprint("INSERT INTO t VALUES (1),(2),(3) ON DUPLICATE KEY UPDATE n = n + 1"),
            "insert into t values (?+) on duplicate key update n = n + ?"
        );
    }

    #[test]
    fn strips_comments_and_backticks() {
        assert_eq!(
            fingerprint("SELECT /* dashboard */ COUNT(*) FROM `orders` -- note\nWHERE s = 1 # x"),
            "select count(*) from orders where s = ?"
        );
        assert_eq!(fingerprint("SELECT t.`Id` FROM t"), "select t.id from t");
    }

    #[test]
    fn keeps_unicode_identifiers_and_escaped_quotes() {
        assert_eq!(
            fingerprint("SELECT `Tên` FROM khách_hàng WHERE ghi_chú = 'It\\'s ''ok'''"),
            "select tên from khách_hàng where ghi_chú = ?"
        );
    }

    #[test]
    fn ids_are_stable() {
        assert_eq!(fingerprint_id(""), "cbf29ce484222325");
        assert_eq!(fingerprint_id("a"), "af63dc4c8601ec8c");
        assert_eq!(fingerprint_id("select ?").len(), 16);
    }
}
