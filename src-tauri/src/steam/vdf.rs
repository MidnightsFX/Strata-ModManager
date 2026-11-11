//! Parser for Valve's text KeyValues format (`.vdf` / `.acf` files).

#[derive(Debug, Clone, PartialEq)]
pub enum Vdf {
    Str(String),
    Obj(Vec<(String, Vdf)>),
}

impl Vdf {
    /// Looks up a child by key, ignoring case as Steam does.
    pub fn get(&self, key: &str) -> Option<&Vdf> {
        match self {
            Vdf::Obj(entries) => entries.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Vdf::Str(_) => None,
        }
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Vdf::Str(s) => Some(s),
            Vdf::Obj(_) => None,
        }
    }

    pub fn entries(&self) -> &[(String, Vdf)] {
        match self {
            Vdf::Obj(entries) => entries,
            Vdf::Str(_) => &[],
        }
    }
}

struct Lexer<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
}

#[derive(Debug, PartialEq)]
enum Tok {
    Str(String),
    Open,
    Close,
}

impl Lexer<'_> {
    fn next(&mut self) -> Option<Tok> {
        loop {
            let c = *self.chars.peek()?;
            if c.is_whitespace() || c == '\u{feff}' {
                self.chars.next();
            } else if c == '/' {
                // `//` comment to end of line
                self.chars.next();
                for c in self.chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            } else {
                break;
            }
        }
        match self.chars.next()? {
            '{' => Some(Tok::Open),
            '}' => Some(Tok::Close),
            '"' => {
                let mut s = String::new();
                while let Some(c) = self.chars.next() {
                    match c {
                        '"' => break,
                        '\\' => match self.chars.next() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(other) => s.push(other),
                            None => break,
                        },
                        c => s.push(c),
                    }
                }
                Some(Tok::Str(s))
            }
            first => {
                let mut s = String::from(first);
                while let Some(&c) = self.chars.peek() {
                    if c.is_whitespace() || c == '{' || c == '}' || c == '"' {
                        break;
                    }
                    s.push(c);
                    self.chars.next();
                }
                Some(Tok::Str(s))
            }
        }
    }
}

pub fn parse(text: &str) -> Result<Vdf, String> {
    let mut lx = Lexer { chars: text.chars().peekable() };
    let mut stack: Vec<Vec<(String, Vdf)>> = vec![Vec::new()];
    let mut keys: Vec<String> = Vec::new();
    let mut pending_key: Option<String> = None;

    while let Some(tok) = lx.next() {
        match tok {
            Tok::Str(s) => {
                // Platform conditionals like [$WIN32] follow a value; skip them.
                if pending_key.is_none() && s.starts_with("[$") {
                    continue;
                }
                match pending_key.take() {
                    None => pending_key = Some(s),
                    Some(k) => stack.last_mut().unwrap().push((k, Vdf::Str(s))),
                }
            }
            Tok::Open => {
                let key = pending_key.take().ok_or("'{' without a key")?;
                keys.push(key);
                stack.push(Vec::new());
            }
            Tok::Close => {
                if stack.len() < 2 {
                    return Err("unbalanced '}'".into());
                }
                let obj = stack.pop().unwrap();
                let key = keys.pop().unwrap();
                stack.last_mut().unwrap().push((key, Vdf::Obj(obj)));
            }
        }
    }
    if stack.len() != 1 {
        return Err("unexpected end of file".into());
    }
    Ok(Vdf::Obj(stack.pop().unwrap()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_library_folders() {
        let text = r#"
"libraryfolders"
{
	"0"
	{
		"path"		"C:\\Program Files (x86)\\Steam"
		"apps"
		{
			"294100"		"1190327463"
		}
	}
	// comment
	"1" { "path" "D:\\Games" "apps" { } }
}"#;
        let v = parse(text).unwrap();
        let lf = v.get("LibraryFolders").unwrap();
        assert_eq!(lf.entries().len(), 2);
        assert_eq!(lf.get("0").unwrap().str("path"), Some(r"C:\Program Files (x86)\Steam"));
        assert!(lf.get("0").unwrap().get("apps").unwrap().get("294100").is_some());
        assert_eq!(lf.get("1").unwrap().str("path"), Some(r"D:\Games"));
    }

    #[test]
    fn rejects_unbalanced() {
        assert!(parse(r#""a" { "b" "c" "#).is_err());
    }
}
