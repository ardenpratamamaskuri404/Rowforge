use rf_io::ensure_no_bidi;

use crate::errors::{CommandLang, CoreError};

/// Token kinds emitted by the Rowforge command lexer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Word { normalized: String, raw: String },
    StringLit(String),
    Number(String),
    Op(String),
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
}

/// Token with byte offset for user-friendly error positioning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub pos: usize,
}

/// Tokenizes and normalizes synonyms for English or Indonesian structured commands.
pub fn tokenize(input: &str, lang: CommandLang) -> Result<Vec<Token>, CoreError> {
    ensure_no_bidi(input, "command text")?;

    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut tokens = Vec::new();

    while i < len {
        let ch = input[i..].chars().next().ok_or_else(|| {
            CoreError::parse(
                lang,
                i,
                "unexpected end of input",
                "akhir perintah tidak terduga",
                "check command syntax",
                "periksa tata bahasa perintah",
            )
        })?;

        if ch.is_whitespace() {
            i += ch.len_utf8();
            continue;
        }

        let start = i;
        match ch {
            '(' => {
                tokens.push(Token {
                    kind: TokenKind::LParen,
                    pos: start,
                });
                i += 1;
            }
            ')' => {
                tokens.push(Token {
                    kind: TokenKind::RParen,
                    pos: start,
                });
                i += 1;
            }
            '[' => {
                tokens.push(Token {
                    kind: TokenKind::LBracket,
                    pos: start,
                });
                i += 1;
            }
            ']' => {
                tokens.push(Token {
                    kind: TokenKind::RBracket,
                    pos: start,
                });
                i += 1;
            }
            ',' => {
                tokens.push(Token {
                    kind: TokenKind::Comma,
                    pos: start,
                });
                i += 1;
            }
            '"' | '\'' => {
                let quote = ch;
                i += 1;
                let mut lit = String::new();
                let mut closed = false;
                while i < len {
                    let c = input[i..].chars().next().unwrap_or(quote);
                    i += c.len_utf8();
                    if c == '\\' && i < len {
                        let next = input[i..].chars().next().unwrap_or(c);
                        i += next.len_utf8();
                        lit.push(next);
                        continue;
                    }
                    if c == quote {
                        closed = true;
                        break;
                    }
                    lit.push(c);
                }
                if !closed {
                    return Err(CoreError::parse(
                        lang,
                        start,
                        "unclosed quoted string literal",
                        "tanda kutip teks belum ditutup",
                        "add a closing quote",
                        "tambahkan tanda kutip penutup",
                    ));
                }
                tokens.push(Token {
                    kind: TokenKind::StringLit(lit),
                    pos: start,
                });
            }
            '=' => {
                tokens.push(Token {
                    kind: TokenKind::Op("=".to_owned()),
                    pos: start,
                });
                i += 1;
            }
            '!' if input[i..].starts_with("!=") => {
                tokens.push(Token {
                    kind: TokenKind::Op("!=".to_owned()),
                    pos: start,
                });
                i += 2;
            }
            '>' => {
                if input[i..].starts_with(">=") {
                    tokens.push(Token {
                        kind: TokenKind::Op(">=".to_owned()),
                        pos: start,
                    });
                    i += 2;
                } else {
                    tokens.push(Token {
                        kind: TokenKind::Op(">".to_owned()),
                        pos: start,
                    });
                    i += 1;
                }
            }
            '<' => {
                if input[i..].starts_with("<=") {
                    tokens.push(Token {
                        kind: TokenKind::Op("<=".to_owned()),
                        pos: start,
                    });
                    i += 2;
                } else {
                    tokens.push(Token {
                        kind: TokenKind::Op("<".to_owned()),
                        pos: start,
                    });
                    i += 1;
                }
            }
            '-' if is_signed_number_start(&input[i..]) => {
                let end = scan_number(&input[i..]);
                tokens.push(Token {
                    kind: TokenKind::Number(input[i..i + end].to_owned()),
                    pos: start,
                });
                i += end;
            }
            c if c.is_ascii_digit() => {
                let rest = &input[i..];
                let num_end = scan_number(rest);
                let after = rest[num_end..].chars().next();
                // Keep tokens like `2024_data.csv` or `1st` as path/word tokens rather than splitting numbers.
                if after.is_some_and(is_word_char) {
                    let word_end = scan_word(rest);
                    let raw = rest[..word_end].to_owned();
                    let normalized = normalize_synonym(&raw, lang);
                    tokens.push(Token {
                        kind: TokenKind::Word { normalized, raw },
                        pos: start,
                    });
                    i += word_end;
                } else {
                    tokens.push(Token {
                        kind: TokenKind::Number(rest[..num_end].to_owned()),
                        pos: start,
                    });
                    i += num_end;
                }
            }
            c if is_word_start(c) => {
                let word_end = scan_word(&input[i..]);
                let raw = input[i..i + word_end].to_owned();
                if lang == CommandLang::En && raw.eq_ignore_ascii_case("equals") {
                    tokens.push(Token {
                        kind: TokenKind::Op("=".to_owned()),
                        pos: start,
                    });
                } else {
                    let normalized = normalize_synonym(&raw, lang);
                    tokens.push(Token {
                        kind: TokenKind::Word { normalized, raw },
                        pos: start,
                    });
                }
                i += word_end;
            }
            other => {
                return Err(CoreError::parse(
                    lang,
                    start,
                    &format!("unexpected character '{other}'"),
                    &format!("karakter tidak dikenali '{other}'"),
                    "remove invalid punctuation or wrap values in quotes",
                    "hapus tanda baca yang tidak valid atau apit nilai dengan tanda kutip",
                ));
            }
        }
    }

    Ok(tokens)
}

fn is_signed_number_start(s: &str) -> bool {
    let mut chars = s.chars();
    matches!((chars.next(), chars.next()), (Some('-'), Some(d)) if d.is_ascii_digit())
}

fn scan_number(s: &str) -> usize {
    let mut idx = 0usize;
    let mut seen_dot = false;
    for (pos, ch) in s.char_indices() {
        if pos == 0 && ch == '-' {
            idx = 1;
            continue;
        }
        if ch.is_ascii_digit() {
            idx = pos + 1;
        } else if ch == '.'
            && !seen_dot
            && s[pos + 1..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
        {
            seen_dot = true;
            idx = pos + 1;
        } else {
            break;
        }
    }
    idx
}

fn is_word_start(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.' | '/' | '\\' | ':')
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '.' | '/' | '\\' | '-' | ':')
}

fn scan_word(s: &str) -> usize {
    let mut end = 0usize;
    for (pos, ch) in s.char_indices() {
        if is_word_char(ch) {
            end = pos + ch.len_utf8();
        } else {
            break;
        }
    }
    end
}

fn normalize_synonym(raw: &str, lang: CommandLang) -> String {
    let lower = raw.to_ascii_lowercase();
    match lang {
        CommandLang::En => match lower.as_str() {
            "read" | "load" | "open" => "from".to_owned(),
            "where" => "filter".to_owned(),
            "select" => "keep".to_owned(),
            "remove" => "drop".to_owned(),
            "order" => "sort".to_owned(),
            "ascending" => "asc".to_owned(),
            "descending" => "desc".to_owned(),
            "export" | "write" => "save".to_owned(),
            "partition" => "split".to_owned(),
            "dedup" => "deduplicate".to_owned(),
            "standardize" => "normalize".to_owned(),
            "combine" | "concat" => "merge".to_owned(),
            "average" => "avg".to_owned(),
            _ => lower,
        },
        CommandLang::Id => match lower.as_str() {
            "yg" => "yang".to_owned(),
            "baca" | "muat" | "buka" => "dari".to_owned(),
            "saring" | "jika" | "dimana" => "filter".to_owned(),
            "pilih" => "ambil".to_owned(),
            "hapus" => "buang".to_owned(),
            "ganti" => "ubah".to_owned(),
            "urut" => "urutkan".to_owned(),
            "terkecil" => "naik".to_owned(),
            "terbesar" => "turun".to_owned(),
            "ekspor" | "tulis" => "simpan".to_owned(),
            "hingga" => "sampai".to_owned(),
            "bagi" => "pisah".to_owned(),
            "bersihkan" => "rapikan".to_owned(),
            "satukan" => "gabung".to_owned(),
            _ => lower,
        },
    }
}
