use crate::diagnostics::{Diagnostic, Span};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Fn,
    Const,
    Let,
    Var,
    If,
    Else,
    While,
    Return,
    True,
    False,
    Print,
    I32,
    Bool,
    Ident(String),
    Int(i64),
    Str(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Bang,
    Assign,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Arrow,
    LParen,
    RParen,
    LBrace,
    RBrace,
    Comma,
    Colon,
    Semi,
    Eof,
}

impl TokenKind {
    pub fn found(&self) -> String {
        match self {
            TokenKind::Fn => "`fn`".into(),
            TokenKind::Const => "`const`".into(),
            TokenKind::Let => "`let`".into(),
            TokenKind::Var => "`var`".into(),
            TokenKind::If => "`if`".into(),
            TokenKind::Else => "`else`".into(),
            TokenKind::While => "`while`".into(),
            TokenKind::Return => "`return`".into(),
            TokenKind::True => "`true`".into(),
            TokenKind::False => "`false`".into(),
            TokenKind::Print => "`print`".into(),
            TokenKind::I32 => "`i32`".into(),
            TokenKind::Bool => "`bool`".into(),
            TokenKind::Ident(name) => format!("identifier `{name}`"),
            TokenKind::Int(value) => format!("integer `{value}`"),
            TokenKind::Str(_) => "string literal".into(),
            TokenKind::Plus => "`+`".into(),
            TokenKind::Minus => "`-`".into(),
            TokenKind::Star => "`*`".into(),
            TokenKind::Slash => "`/`".into(),
            TokenKind::Percent => "`%`".into(),
            TokenKind::Bang => "`!`".into(),
            TokenKind::Assign => "`=`".into(),
            TokenKind::EqEq => "`==`".into(),
            TokenKind::NotEq => "`!=`".into(),
            TokenKind::Lt => "`<`".into(),
            TokenKind::Le => "`<=`".into(),
            TokenKind::Gt => "`>`".into(),
            TokenKind::Ge => "`>=`".into(),
            TokenKind::Arrow => "`->`".into(),
            TokenKind::LParen => "`(`".into(),
            TokenKind::RParen => "`)`".into(),
            TokenKind::LBrace => "`{`".into(),
            TokenKind::RBrace => "`}`".into(),
            TokenKind::Comma => "`,`".into(),
            TokenKind::Colon => "`:`".into(),
            TokenKind::Semi => "`;`".into(),
            TokenKind::Eof => "end of file".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Token {
    pub kind: TokenKind,
    pub span: Span,
}

pub fn lex(source: &str) -> Result<Vec<Token>, Diagnostic> {
    Lexer::new(source).run()
}

struct Lexer {
    chars: Vec<char>,
    index: usize,
    line: usize,
    col: usize,
}

impl Lexer {
    fn new(source: &str) -> Self {
        Self {
            chars: source.chars().collect(),
            index: 0,
            line: 1,
            col: 1,
        }
    }

    fn run(mut self) -> Result<Vec<Token>, Diagnostic> {
        let mut tokens = Vec::new();
        loop {
            self.skip_trivia()?;
            let start_index = self.index;
            let span = Span::new(self.line, self.col, 1);
            let Some(c) = self.peek() else {
                tokens.push(Token {
                    kind: TokenKind::Eof,
                    span,
                });
                return Ok(tokens);
            };

            let kind = match c {
                'a'..='z' | 'A'..='Z' | '_' => self.ident_or_keyword(),
                '0'..='9' => self.integer(span)?,
                '"' => self.string(span)?,
                '+' => {
                    self.bump();
                    TokenKind::Plus
                }
                '-' => {
                    self.bump();
                    if self.peek() == Some('>') {
                        self.bump();
                        TokenKind::Arrow
                    } else {
                        TokenKind::Minus
                    }
                }
                '*' => {
                    self.bump();
                    TokenKind::Star
                }
                '/' => {
                    self.bump();
                    TokenKind::Slash
                }
                '%' => {
                    self.bump();
                    TokenKind::Percent
                }
                '!' => {
                    self.bump();
                    if self.peek() == Some('=') {
                        self.bump();
                        TokenKind::NotEq
                    } else {
                        TokenKind::Bang
                    }
                }
                '=' => {
                    self.bump();
                    if self.peek() == Some('=') {
                        self.bump();
                        TokenKind::EqEq
                    } else {
                        TokenKind::Assign
                    }
                }
                '<' => {
                    self.bump();
                    if self.peek() == Some('=') {
                        self.bump();
                        TokenKind::Le
                    } else {
                        TokenKind::Lt
                    }
                }
                '>' => {
                    self.bump();
                    if self.peek() == Some('=') {
                        self.bump();
                        TokenKind::Ge
                    } else {
                        TokenKind::Gt
                    }
                }
                '(' => {
                    self.bump();
                    TokenKind::LParen
                }
                ')' => {
                    self.bump();
                    TokenKind::RParen
                }
                '{' => {
                    self.bump();
                    TokenKind::LBrace
                }
                '}' => {
                    self.bump();
                    TokenKind::RBrace
                }
                ',' => {
                    self.bump();
                    TokenKind::Comma
                }
                ':' => {
                    self.bump();
                    TokenKind::Colon
                }
                ';' => {
                    self.bump();
                    TokenKind::Semi
                }
                other => {
                    return Err(Diagnostic::new(
                        format!("unexpected character `{other}`"),
                        span,
                    ));
                }
            };

            let len = self.index - start_index;
            tokens.push(Token {
                kind,
                span: Span::new(span.line, span.col, len),
            });
        }
    }

    fn skip_trivia(&mut self) -> Result<(), Diagnostic> {
        loop {
            while let Some(c) = self.peek() {
                match c {
                    ' ' | '\t' => {
                        self.bump();
                    }
                    '\n' => {
                        self.bump();
                        self.line += 1;
                        self.col = 1;
                    }
                    '\r' => {
                        self.bump();
                        if self.peek() == Some('\n') {
                            self.bump();
                        }
                        self.line += 1;
                        self.col = 1;
                    }
                    _ if c.is_whitespace() => {
                        self.bump();
                    }
                    _ => break,
                }
            }

            if self.peek() == Some('/') && self.peek_next() == Some('/') {
                while let Some(c) = self.peek() {
                    if c == '\n' || c == '\r' {
                        break;
                    }
                    self.bump();
                }
                continue;
            }
            if self.peek() == Some('/') && self.peek_next() == Some('*') {
                self.block_comment()?;
                continue;
            }
            return Ok(());
        }
    }

    fn block_comment(&mut self) -> Result<(), Diagnostic> {
        let opening = Span::new(self.line, self.col, 2);
        self.bump();
        self.bump();
        loop {
            match self.peek() {
                None => return Err(Diagnostic::new("unterminated block comment", opening)),
                Some('*') if self.peek_next() == Some('/') => {
                    self.bump();
                    self.bump();
                    return Ok(());
                }
                Some('\n') => {
                    self.bump();
                    self.line += 1;
                    self.col = 1;
                }
                Some('\r') => {
                    self.bump();
                    if self.peek() == Some('\n') {
                        self.bump();
                    }
                    self.line += 1;
                    self.col = 1;
                }
                Some(_) => self.bump(),
            }
        }
    }

    fn ident_or_keyword(&mut self) -> TokenKind {
        let mut name = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || c == '_' {
                name.push(c);
                self.bump();
            } else {
                break;
            }
        }
        match name.as_str() {
            "fn" => TokenKind::Fn,
            "const" => TokenKind::Const,
            "let" => TokenKind::Let,
            "var" => TokenKind::Var,
            "if" => TokenKind::If,
            "else" => TokenKind::Else,
            "while" => TokenKind::While,
            "return" => TokenKind::Return,
            "true" => TokenKind::True,
            "false" => TokenKind::False,
            "print" => TokenKind::Print,
            "i32" => TokenKind::I32,
            "bool" => TokenKind::Bool,
            _ => TokenKind::Ident(name),
        }
    }

    fn integer(&mut self, start: Span) -> Result<TokenKind, Diagnostic> {
        let (radix, radix_name, prefix) = if self.peek() == Some('0') {
            match self.peek_next() {
                Some('x' | 'X') => {
                    self.bump();
                    self.bump();
                    (16, "hexadecimal", Some("0x"))
                }
                Some('b' | 'B') => {
                    self.bump();
                    self.bump();
                    (2, "binary", Some("0b"))
                }
                _ => (10, "decimal", None),
            }
        } else {
            (10, "decimal", None)
        };

        let mut digits = String::new();
        let mut saw_digit = false;
        let mut after_separator = false;
        while let Some(c) = self.peek() {
            if c == '_' {
                if !saw_digit || after_separator {
                    return Err(Diagnostic::new(
                        "`_` must be between digits in an integer literal",
                        self.literal_span(start),
                    ));
                }
                after_separator = true;
                self.bump();
            } else if c.is_digit(radix) {
                digits.push(c);
                saw_digit = true;
                after_separator = false;
                self.bump();
            } else if radix != 10 && c.is_ascii_alphanumeric() {
                return Err(Diagnostic::new(
                    format!("invalid digit `{c}` in {radix_name} literal"),
                    self.literal_span(start),
                ));
            } else {
                break;
            }
        }

        if !saw_digit {
            let message = match prefix {
                Some(prefix) => format!("expected at least one digit after `{prefix}`"),
                None => "expected an integer literal".to_string(),
            };
            return Err(Diagnostic::new(message, self.literal_span(start)));
        }
        if after_separator {
            return Err(Diagnostic::new(
                "`_` must be between digits in an integer literal",
                self.literal_span(start),
            ));
        }
        match i64::from_str_radix(&digits, radix) {
            Ok(value) => Ok(TokenKind::Int(value)),
            Err(_) => Err(Diagnostic::new(
                "integer literal is too large",
                self.literal_span(start),
            )),
        }
    }

    fn literal_span(&self, start: Span) -> Span {
        let width = self.col.saturating_sub(start.col).max(1);
        Span::new(start.line, start.col, width)
    }

    fn string(&mut self, opening: Span) -> Result<TokenKind, Diagnostic> {
        self.bump();
        let mut value = String::new();
        loop {
            let Some(c) = self.peek() else {
                return Err(Diagnostic::new("unterminated string literal", opening));
            };
            match c {
                '"' => {
                    self.bump();
                    return Ok(TokenKind::Str(value));
                }
                '\n' | '\r' => {
                    return Err(Diagnostic::new("unterminated string literal", opening));
                }
                '\\' => {
                    let escape_span = Span::new(self.line, self.col, 2);
                    self.bump();
                    let Some(escaped) = self.peek() else {
                        return Err(Diagnostic::new("unterminated string literal", opening));
                    };
                    let decoded = match escaped {
                        '\\' => '\\',
                        '"' => '"',
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        other => {
                            return Err(Diagnostic::new(
                                format!("unknown escape sequence `\\{other}`"),
                                escape_span,
                            ));
                        }
                    };
                    self.bump();
                    value.push(decoded);
                }
                _ => {
                    self.bump();
                    value.push(c);
                }
            }
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.index).copied()
    }

    fn peek_next(&self) -> Option<char> {
        self.chars.get(self.index + 1).copied()
    }

    fn bump(&mut self) {
        if let Some(c) = self.peek() {
            self.index += 1;
            if c != '\n' && c != '\r' {
                self.col += 1;
            }
        }
    }
}
