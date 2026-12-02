#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Syntax {
    Rust,
    TypeScript,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comment {
    pub line: usize,
    pub doc: bool,
}

#[derive(Debug, Default)]
pub struct Scan {
    pub code: String,
    pub strings: Vec<String>,
    pub comments: Vec<Comment>,
}

pub fn scan(source: &str, syntax: Syntax) -> Scan {
    let mut lexer = Lexer {
        chars: source.chars().collect(),
        at: 0,
        line: 1,
        syntax,
        scan: Scan::default(),
    };
    lexer.run();
    lexer.scan
}

struct Lexer {
    chars: Vec<char>,
    at: usize,
    line: usize,
    syntax: Syntax,
    scan: Scan,
}

impl Lexer {
    fn run(&mut self) {
        while let Some(current) = self.peek(0) {
            let typescript = self.syntax == Syntax::TypeScript;
            match (current, self.peek(1)) {
                ('/', Some('/')) => self.line_comment(),
                ('/', Some('*')) => self.block_comment(),
                ('"', _) => self.quoted('"'),
                ('\'' | '`', _) if typescript => self.quoted(current),
                ('\'', _) => self.char_or_lifetime(),
                ('r', Some('"' | '#')) if !typescript && self.starts_raw_string() => {
                    self.raw_string();
                }
                _ => {
                    self.bump();
                    self.scan.code.push(current);
                }
            }
        }
    }

    fn peek(&self, offset: usize) -> Option<char> {
        self.chars.get(self.at + offset).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let current = self.peek(0)?;
        self.at += 1;
        if current == '\n' {
            self.line += 1;
        }
        Some(current)
    }

    fn line_comment(&mut self) {
        let doc = matches!(self.peek(2), Some('/' | '!')) && self.peek(3) != Some('/');
        let line = self.line;
        while self.peek(0).is_some_and(|current| current != '\n') {
            self.bump();
        }
        self.scan.comments.push(Comment { line, doc });
    }

    fn block_comment(&mut self) {
        let doc = matches!(self.peek(2), Some('*' | '!')) && self.peek(3) != Some('/');
        let line = self.line;
        self.bump();
        self.bump();
        let mut depth = 1_usize;
        while depth > 0 {
            match (self.bump(), self.peek(0)) {
                (None, _) => break,
                (Some('*'), Some('/')) => {
                    self.bump();
                    depth -= 1;
                }
                (Some('/'), Some('*')) if self.syntax == Syntax::Rust => {
                    self.bump();
                    depth += 1;
                }
                _ => {}
            }
        }
        self.scan.comments.push(Comment { line, doc });
        self.scan.code.push(' ');
    }

    fn quoted(&mut self, delimiter: char) {
        self.bump();
        let mut text = String::new();
        while let Some(current) = self.bump() {
            if current == '\\' {
                text.extend(self.bump());
            } else if current == delimiter {
                break;
            } else {
                text.push(current);
            }
        }
        self.scan.strings.push(text);
        self.scan.code.push_str("\"\"");
    }

    fn char_or_lifetime(&mut self) {
        let is_char = self.peek(1) == Some('\\') || self.peek(2) == Some('\'');
        self.bump();
        if !is_char {
            self.scan.code.push('\'');
            return;
        }
        while let Some(current) = self.bump() {
            if current == '\\' {
                self.bump();
            } else if current == '\'' {
                break;
            }
        }
        self.scan.code.push_str("' '");
    }

    fn starts_raw_string(&self) -> bool {
        let before = |back: usize| self.at.checked_sub(back).and_then(|at| self.chars.get(at));
        let is_identifier = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric() || *c == '_');
        let joins_identifier = match before(1) {
            Some('b') => is_identifier(before(2)),
            previous => is_identifier(previous),
        };
        let hashes = self.chars[self.at + 1..]
            .iter()
            .take_while(|&&c| c == '#')
            .count();
        !joins_identifier && self.peek(1 + hashes) == Some('"')
    }

    fn raw_string(&mut self) {
        self.bump();
        let mut hashes = 0;
        while self.peek(0) == Some('#') {
            self.bump();
            hashes += 1;
        }
        self.bump();
        let mut text = String::new();
        while let Some(current) = self.bump() {
            if current == '"' && (0..hashes).all(|offset| self.peek(offset) == Some('#')) {
                for _ in 0..hashes {
                    self.bump();
                }
                break;
            }
            text.push(current);
        }
        self.scan.strings.push(text);
        self.scan.code.push_str("\"\"");
    }
}
