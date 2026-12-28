use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
    pub len: usize,
}

impl Span {
    pub fn new(line: usize, col: usize, len: usize) -> Self {
        Self {
            line,
            col,
            len: len.max(1),
        }
    }

    pub fn merge(self, other: Self) -> Self {
        if self.line == other.line {
            let end = other.col.saturating_add(other.len);
            Self {
                line: self.line,
                col: self.col,
                len: end.saturating_sub(self.col).max(1),
            }
        } else {
            self
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub message: String,
    pub span: Span,
}

impl Diagnostic {
    pub fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
        }
    }

    pub fn render(&self, path: &str, source: &str) -> String {
        let line_text = source
            .split('\n')
            .nth(self.span.line.saturating_sub(1))
            .unwrap_or("")
            .trim_end_matches('\r');
        let line_no = self.span.line.to_string();
        let gutter = " ".repeat(line_no.len());
        let prefix: String = line_text
            .chars()
            .take(self.span.col.saturating_sub(1))
            .map(|c| if c == '\t' { '\t' } else { ' ' })
            .collect();
        let carets = "^".repeat(self.span.len.max(1));

        let mut out = String::new();
        let _ = writeln!(out, "error: {}", self.message);
        let _ = writeln!(out, " --> {path}:{}:{}", self.span.line, self.span.col);
        let _ = writeln!(out, "{gutter} |");
        let _ = writeln!(out, "{line_no} | {line_text}");
        let _ = writeln!(out, "{gutter} | {prefix}{carets}");
        out
    }
}
