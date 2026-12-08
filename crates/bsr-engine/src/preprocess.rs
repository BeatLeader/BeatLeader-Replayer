//! `#ifdef` / `#ifndef` / `#if` / `#elif` / `#else` / `#endif` / `#define` over WGSL: a material's
//! keywords are the define set. Directive and skipped lines become empty lines so compiler errors
//! keep the line numbers.

use std::collections::BTreeSet;

#[derive(Debug)]
pub struct PreprocessError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for PreprocessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

struct Frame {
    active: bool,
    taken: bool,
    parent: bool,
    seen_else: bool,
}

pub fn preprocess(src: &str, defines: &BTreeSet<String>) -> Result<String, PreprocessError> {
    let mut defines = defines.clone();
    let mut out = String::with_capacity(src.len());
    let mut stack: Vec<Frame> = Vec::new();
    for (n, line) in src.lines().enumerate() {
        let lineno = n + 1;
        let emitting = stack.last().is_none_or(|f| f.active);
        let t = line.trim_start();
        let err = |m: &str| PreprocessError {
            line: lineno,
            message: m.to_string(),
        };
        if let Some(rest) = t.strip_prefix('#') {
            let (word, arg) = rest
                .split_once(char::is_whitespace)
                .map_or((rest.trim(), ""), |(w, a)| (w, a.trim()));
            match word {
                "ifdef" | "ifndef" | "if" => {
                    let v = match word {
                        "ifdef" => defines.contains(arg),
                        "ifndef" => !defines.contains(arg),
                        _ => eval(arg, &defines).map_err(|m| err(&m))?,
                    };
                    stack.push(Frame {
                        active: emitting && v,
                        taken: v,
                        parent: emitting,
                        seen_else: false,
                    });
                }
                "elif" => {
                    let f = stack.last_mut().ok_or_else(|| err("#elif without #if"))?;
                    if f.seen_else {
                        return Err(err("#elif after #else"));
                    }
                    let v = !f.taken && eval(arg, &defines).map_err(|m| err(&m))?;
                    f.active = f.parent && v;
                    f.taken |= v;
                }
                "else" => {
                    let f = stack.last_mut().ok_or_else(|| err("#else without #if"))?;
                    if f.seen_else {
                        return Err(err("second #else"));
                    }
                    f.seen_else = true;
                    f.active = f.parent && !f.taken;
                    f.taken = true;
                }
                "endif" => {
                    stack.pop().ok_or_else(|| err("#endif without #if"))?;
                }
                "define" => {
                    if emitting {
                        defines.insert(arg.split_whitespace().next().unwrap_or("").to_string());
                    }
                }
                _ => return Err(err(&format!("unknown directive #{word}"))),
            }
            out.push('\n');
            continue;
        }
        if emitting {
            out.push_str(line);
        }
        out.push('\n');
    }
    if !stack.is_empty() {
        return Err(PreprocessError {
            line: src.lines().count(),
            message: "unterminated #if".into(),
        });
    }
    Ok(out)
}

/// `||` binds loosest.
fn eval(expr: &str, defines: &BTreeSet<String>) -> Result<bool, String> {
    let tokens = tokenize(expr)?;
    let mut p = Parser {
        tokens: &tokens,
        at: 0,
        defines,
    };
    let v = p.or()?;
    if p.at != tokens.len() {
        return Err(format!("unexpected '{}' in #if {expr}", tokens[p.at]));
    }
    Ok(v)
}

fn tokenize(s: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if c.is_whitespace() {
            i += 1;
        } else if s[i..].starts_with("&&") || s[i..].starts_with("||") {
            out.push(s[i..i + 2].to_string());
            i += 2;
        } else if c == '!' || c == '(' || c == ')' {
            out.push(c.to_string());
            i += 1;
        } else if c.is_ascii_alphanumeric() || c == '_' {
            let start = i;
            while i < b.len() && ((b[i] as char).is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(s[start..i].to_string());
        } else if s[i..].starts_with("//") {
            break;
        } else {
            return Err(format!("unexpected character '{c}' in #if {s}"));
        }
    }
    Ok(out)
}

struct Parser<'a> {
    tokens: &'a [String],
    at: usize,
    defines: &'a BTreeSet<String>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.at).map(String::as_str)
    }

    fn or(&mut self) -> Result<bool, String> {
        let mut v = self.and()?;
        while self.peek() == Some("||") {
            self.at += 1;
            let r = self.and()?;
            v = v || r;
        }
        Ok(v)
    }

    fn and(&mut self) -> Result<bool, String> {
        let mut v = self.unary()?;
        while self.peek() == Some("&&") {
            self.at += 1;
            let r = self.unary()?;
            v = v && r;
        }
        Ok(v)
    }

    fn unary(&mut self) -> Result<bool, String> {
        match self.peek() {
            Some("!") => {
                self.at += 1;
                Ok(!self.unary()?)
            }
            Some("(") => {
                self.at += 1;
                let v = self.or()?;
                if self.peek() != Some(")") {
                    return Err("missing ')'".into());
                }
                self.at += 1;
                Ok(v)
            }
            Some("defined") => {
                self.at += 1;
                let paren = self.peek() == Some("(");
                if paren {
                    self.at += 1;
                }
                let name = self
                    .tokens
                    .get(self.at)
                    .ok_or("defined() without a name")?
                    .clone();
                self.at += 1;
                if paren {
                    if self.peek() != Some(")") {
                        return Err("missing ')' after defined(".into());
                    }
                    self.at += 1;
                }
                Ok(self.defines.contains(&name))
            }
            Some(t) if t != "&&" && t != "||" && t != ")" => {
                let v = self.defines.contains(t);
                self.at += 1;
                Ok(v)
            }
            _ => Err("expected an operand".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defs(d: &[&str]) -> BTreeSet<String> {
        d.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn nesting_and_expressions() {
        let src = "a\n#ifdef X\nx\n#if defined(Y) || !defined(Z)\ny\n#elif Z\nz\n#else\nw\n#endif\n#else\nnx\n#endif\nb\n";
        let out = |d: &[&str]| {
            preprocess(src, &defs(d))
                .unwrap()
                .lines()
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join(",")
        };
        assert_eq!(out(&[]), "a,nx,b");
        assert_eq!(out(&["X"]), "a,x,y,b");
        assert_eq!(out(&["X", "Z"]), "a,x,z,b");
        assert_eq!(out(&["X", "Y", "Z"]), "a,x,y,b");
        assert_eq!(
            preprocess(src, &defs(&[])).unwrap().lines().count(),
            src.lines().count()
        );
    }

    #[test]
    fn errors() {
        assert!(preprocess("#endif\n", &defs(&[])).is_err());
        assert!(preprocess("#ifdef X\n", &defs(&[])).is_err());
        assert!(preprocess("#if defined(X\n#endif\n", &defs(&[])).is_err());
    }
}
