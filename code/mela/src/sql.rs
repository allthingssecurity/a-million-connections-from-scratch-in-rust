//! Chapter 11: the SQL mela understands, and nothing more. One table,
//! `notices`, with two columns, `id` (a 64-bit integer, the key) and
//! `notice` (text), and five statements:
//!
//! ```text
//!   INSERT INTO notices VALUES (1, 'Gudiya, 5 years, ...')
//!   SELECT * FROM notices WHERE id = 1
//!   SELECT * FROM notices WHERE id BETWEEN 1 AND 10
//!   SELECT * FROM notices                    (every row, in id order)
//!   SELECT count(*) FROM notices
//!   DELETE FROM notices WHERE id = 1
//! ```
//!
//! Keywords in any case, as SQL allows; a string in single quotes, with
//! `''` for a quote inside it. Anything else is refused with an error that
//! `psql` prints, never a panic. It is a hand-written reader for six
//! sentences, not a SQL engine.

use std::fmt;
use std::ops::RangeInclusive;

/// One statement.
#[derive(Debug, PartialEq)]
pub enum Statement {
    Insert { id: i64, notice: String },
    Select { ids: RangeInclusive<i64> },
    Count,
    Delete { id: i64 },
}

/// What was wrong, with the SQLSTATE code PostgreSQL uses for it: 42601
/// a syntax error, 42P01 no such table, 0A000 not supported.
#[derive(Debug, PartialEq)]
pub struct SqlError {
    pub code: &'static str,
    pub why: String,
}

impl fmt::Display for SqlError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} ({})", self.why, self.code)
    }
}

fn syntax(why: impl Into<String>) -> SqlError {
    SqlError {
        code: "42601",
        why: why.into(),
    }
}

#[derive(Debug, PartialEq, Clone)]
enum Token {
    Word(String), // a keyword or a name, in upper case
    Number(i64),
    Text(String),
    Sym(char),
}

/// A token as an error message shows it, PostgreSQL's way: `at or near
/// "x"`.
impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Token::Word(w) => write!(f, "\"{w}\""),
            Token::Number(n) => write!(f, "\"{n}\""),
            Token::Text(t) => write!(f, "\"'{t}'\""),
            Token::Sym(c) => write!(f, "\"{c}\""),
        }
    }
}

/// What an error names: the token, or the end of the text.
fn near(t: Option<&Token>) -> String {
    t.map_or("at the end".to_string(), |t| format!("at or near {t}"))
}

fn tokens(sql: &str) -> Result<Vec<Token>, SqlError> {
    let mut out = Vec::new();
    let mut cs = sql.chars().peekable();
    while let Some(&c) = cs.peek() {
        if c.is_whitespace() {
            cs.next();
        } else if c == '/' || c == '-' {
            // A comment, /* like this */ or -- to the end of the line.
            cs.next();
            match (c, cs.peek()) {
                ('/', Some('*')) => {
                    let mut last = ' ';
                    for d in cs.by_ref() {
                        if last == '*' && d == '/' {
                            break;
                        }
                        last = d;
                    }
                }
                ('-', Some('-')) => {
                    for d in cs.by_ref() {
                        if d == '\n' {
                            break;
                        }
                    }
                }
                ('-', Some(d)) if d.is_ascii_digit() => {
                    let n = number(&mut cs, String::from('-'))?;
                    out.push(Token::Number(n));
                }
                _ => {
                    return Err(syntax(format!(
                        "syntax error at or near \"{c}\""
                    )));
                }
            }
        } else if c.is_ascii_alphabetic() || c == '_' {
            let mut w = String::new();
            while let Some(&c) = cs.peek() {
                if !(c.is_ascii_alphanumeric() || c == '_') {
                    break;
                }
                w.push(c.to_ascii_uppercase());
                cs.next();
            }
            out.push(Token::Word(w));
        } else if c.is_ascii_digit() {
            let n = number(&mut cs, String::new())?;
            out.push(Token::Number(n));
        } else if c == '\'' {
            cs.next();
            let mut t = String::new();
            loop {
                match cs.next() {
                    Some('\'') if cs.peek() == Some(&'\'') => {
                        cs.next();
                        t.push('\'');
                    }
                    Some('\'') => break,
                    Some(c) => t.push(c),
                    None => {
                        return Err(syntax("a string with no closing quote"));
                    }
                }
            }
            out.push(Token::Text(t));
        } else if "(),*=;".contains(c) {
            out.push(Token::Sym(c));
            cs.next();
        } else {
            return Err(syntax(format!("syntax error at or near \"{c}\"")));
        }
    }
    Ok(out)
}

/// The digits that follow, after `n` (empty, or "-").
fn number(
    cs: &mut std::iter::Peekable<std::str::Chars>,
    mut n: String,
) -> Result<i64, SqlError> {
    while let Some(&c) = cs.peek() {
        if !c.is_ascii_digit() {
            break;
        }
        n.push(c);
        cs.next();
    }
    n.parse()
        .map_err(|_| syntax(format!("not a 64-bit integer: {n}")))
}

/// Splits a query string into its statements, at the semicolons outside
/// quotes, and reads each one. An empty string gives no statements.
pub fn parse(sql: &str) -> Result<Vec<Statement>, SqlError> {
    // psql's own commands, such as \d, ask PostgreSQL's catalog.
    if sql.to_ascii_lowercase().contains("pg_catalog") {
        return Err(SqlError {
            code: "42P01",
            why: "mela has no catalog (pg_catalog), only one table, notices"
                .into(),
        });
    }
    let all = tokens(sql)?;
    all.split(|t| *t == Token::Sym(';'))
        .filter(|s| !s.is_empty())
        .map(statement)
        .collect()
}

/// Takes tokens off the front, one expectation at a time.
struct Words<'a>(&'a [Token]);

impl Words<'_> {
    fn next(&mut self) -> Option<&Token> {
        let (t, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(t)
    }

    fn word(&mut self, w: &str) -> Result<(), SqlError> {
        match self.next() {
            Some(Token::Word(x)) if x == w => Ok(()),
            Some(t) => Err(syntax(format!(
                "syntax error {}: mela expected {w}",
                near(Some(t))
            ))),
            None => Err(syntax(format!("expected {w} at the end"))),
        }
    }

    fn sym(&mut self, c: char) -> Result<(), SqlError> {
        match self.next() {
            Some(Token::Sym(x)) if *x == c => Ok(()),
            Some(t) => Err(syntax(format!(
                "syntax error {}: mela expected \"{c}\"",
                near(Some(t))
            ))),
            None => Err(syntax(format!("expected \"{c}\" at the end"))),
        }
    }

    fn number(&mut self) -> Result<i64, SqlError> {
        match self.next() {
            Some(Token::Number(n)) => Ok(*n),
            t => Err(syntax(format!(
                "syntax error {}: mela expected an id, a whole number",
                near(t)
            ))),
        }
    }

    fn table(&mut self) -> Result<(), SqlError> {
        match self.next() {
            Some(Token::Word(t)) if t == "NOTICES" => Ok(()),
            Some(Token::Word(t)) => Err(SqlError {
                code: "42P01",
                why: format!(
                    "relation \"{}\" does not exist (mela has one table, \
                     notices)",
                    t.to_lowercase()
                ),
            }),
            t => Err(syntax(format!(
                "syntax error {}: mela expected a table",
                near(t)
            ))),
        }
    }

    fn end(&mut self) -> Result<(), SqlError> {
        match self.next() {
            None => Ok(()),
            Some(t) => Err(syntax(format!(
                "syntax error {}: more than mela reads",
                near(Some(t))
            ))),
        }
    }

    /// `WHERE id = N`
    fn where_id(&mut self) -> Result<i64, SqlError> {
        self.word("WHERE")?;
        self.word("ID")?;
        self.sym('=')?;
        self.number()
    }
}

fn statement(t: &[Token]) -> Result<Statement, SqlError> {
    let mut w = Words(t);
    let s = match w.next() {
        Some(Token::Word(k)) if k == "INSERT" => {
            w.word("INTO")?;
            w.table()?;
            w.word("VALUES")?;
            w.sym('(')?;
            let id = w.number()?;
            w.sym(',')?;
            let notice = match w.next() {
                Some(Token::Text(t)) => t.clone(),
                t => {
                    return Err(syntax(format!(
                        "syntax error {}: mela expected text in quotes",
                        near(t)
                    )));
                }
            };
            w.sym(')')?;
            Statement::Insert { id, notice }
        }
        Some(Token::Word(k)) if k == "SELECT" => {
            let count = match w.next() {
                Some(Token::Sym('*')) => false,
                Some(Token::Word(c)) if c == "COUNT" => {
                    w.sym('(')?;
                    w.sym('*')?;
                    w.sym(')')?;
                    true
                }
                t => {
                    return Err(SqlError {
                        code: "0A000",
                        why: format!("mela selects * or count(*); {}", near(t)),
                    });
                }
            };
            w.word("FROM")?;
            w.table()?;
            if count {
                Statement::Count
            } else if w.0.is_empty() {
                Statement::Select {
                    ids: i64::MIN..=i64::MAX,
                }
            } else {
                w.word("WHERE")?;
                w.word("ID")?;
                match w.next() {
                    Some(Token::Sym('=')) => {
                        let id = w.number()?;
                        Statement::Select { ids: id..=id }
                    }
                    Some(Token::Word(b)) if b == "BETWEEN" => {
                        let from = w.number()?;
                        w.word("AND")?;
                        let to = w.number()?;
                        Statement::Select { ids: from..=to }
                    }
                    t => {
                        return Err(syntax(format!(
                            "syntax error {}: mela expected = or BETWEEN",
                            near(t)
                        )));
                    }
                }
            }
        }
        Some(Token::Word(k)) if k == "DELETE" => {
            w.word("FROM")?;
            w.table()?;
            let id = w.where_id()?;
            Statement::Delete { id }
        }
        Some(Token::Word(k)) => {
            return Err(SqlError {
                code: "0A000",
                why: format!(
                    "mela reads INSERT, SELECT and DELETE on notices, not {k}"
                ),
            });
        }
        t => return Err(syntax(format!("syntax error {}", near(t)))),
    };
    w.end()?;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_six_sentences() {
        let got = parse(
            "insert into notices values (1, 'Gudiya, 5 years, red frock'); \
             SELECT * FROM notices WHERE id = 1; \
             SELECT * FROM notices WHERE id BETWEEN 1 AND 10; \
             SELECT * FROM notices; SELECT count(*) FROM notices; \
             DELETE FROM notices WHERE id = 1;",
        )
        .unwrap();
        assert_eq!(
            got,
            vec![
                Statement::Insert {
                    id: 1,
                    notice: "Gudiya, 5 years, red frock".into()
                },
                Statement::Select { ids: 1..=1 },
                Statement::Select { ids: 1..=10 },
                Statement::Select {
                    ids: i64::MIN..=i64::MAX
                },
                Statement::Count,
                Statement::Delete { id: 1 },
            ]
        );
    }

    #[test]
    fn a_quote_inside_a_notice() {
        let got = parse("INSERT INTO notices VALUES (2, 'Ram''s bag')");
        assert_eq!(
            got.unwrap()[0],
            Statement::Insert {
                id: 2,
                notice: "Ram's bag".into()
            }
        );
        assert_eq!(parse("").unwrap(), vec![]);
        assert_eq!(parse(" ; ;").unwrap(), vec![]);
    }

    #[test]
    fn what_mela_refuses() {
        let code = |s: &str| parse(s).unwrap_err().code;
        assert_eq!(code("SELECT * FROM pg_class"), "42P01");
        assert_eq!(code("UPDATE notices SET notice = 'x'"), "0A000");
        assert_eq!(code("SELECT id FROM notices"), "0A000");
        assert_eq!(code("SELECT * FROM notices WHERE id = 'one'"), "42601");
        assert_eq!(code("INSERT INTO notices VALUES (1, 'open"), "42601");
        assert_eq!(code("SELECT * FROM notices WHERE id = 1 OR 1"), "42601");
        assert_eq!(code("DELETE FROM notices"), "42601");
        assert_eq!(code("SELECT 99999999999999999999"), "42601");
    }

    #[test]
    fn random_text_never_panics() {
        let mut dice = crate::timer::Dice::new(3);
        let letters = b"SELECT*FROMnotices WHERE id=1;'(),-0123456789";
        for _ in 0..5000 {
            let n = (dice.roll() % 40) as usize;
            let s: String = (0..n)
                .map(|_| {
                    letters[(dice.roll() as usize) % letters.len()] as char
                })
                .collect();
            let _ = parse(&s);
        }
    }
}
