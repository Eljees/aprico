use crate::ast::{
    BinOp, Block, ConstDecl, ElseBranch, Expr, ExprKind, Function, Ident, Param, PrintArg, Program,
    Stmt, StmtKind, Type, UnaryOp,
};
use crate::diagnostics::Diagnostic;
use crate::lexer::{Token, TokenKind};
use std::mem::discriminant;

pub fn parse(tokens: Vec<Token>) -> Result<Program, Diagnostic> {
    Parser::new(tokens).parse_program()
}

const MAX_NESTING: usize = 256;

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            pos: 0,
            depth: 0,
        }
    }

    fn with_depth<T>(
        &mut self,
        parse: impl FnOnce(&mut Self) -> Result<T, Diagnostic>,
    ) -> Result<T, Diagnostic> {
        if self.depth >= MAX_NESTING {
            return Err(Diagnostic::new(
                "program is nested too deeply",
                self.peek().span,
            ));
        }
        self.depth += 1;
        let result = parse(self);
        self.depth -= 1;
        result
    }

    fn parse_program(mut self) -> Result<Program, Diagnostic> {
        let mut consts = Vec::new();
        let mut functions = Vec::new();
        while !self.at(&TokenKind::Eof) {
            if self.at(&TokenKind::Const) {
                consts.push(self.parse_const()?);
            } else if self.at(&TokenKind::Fn) {
                functions.push(self.parse_function()?);
            } else {
                return Err(self.expected("`fn` or `const`"));
            }
        }
        Ok(Program { consts, functions })
    }

    fn parse_const(&mut self) -> Result<ConstDecl, Diagnostic> {
        let keyword = self.advance();
        let name = self.expect_ident("a constant name")?;
        let ty = if self.eat(&TokenKind::Colon).is_some() {
            Some(self.parse_type()?)
        } else {
            None
        };
        self.expect(&TokenKind::Assign, "`=`")?;
        let init = self.parse_expr()?;
        let semi = self.expect(&TokenKind::Semi, "`;`")?;
        let span = keyword.span.merge(semi.span);
        Ok(ConstDecl {
            name,
            ty,
            init,
            span,
        })
    }

    fn parse_function(&mut self) -> Result<Function, Diagnostic> {
        let fn_token = self.expect(&TokenKind::Fn, "`fn`")?;
        let name = self.expect_ident("a function name")?;
        self.expect(&TokenKind::LParen, "`(`")?;

        let mut params = Vec::new();
        if !self.at(&TokenKind::RParen) {
            loop {
                let param_name = self.expect_ident("a parameter name")?;
                self.expect(&TokenKind::Colon, "`:`")?;
                let ty = self.parse_type()?;
                params.push(Param {
                    name: param_name,
                    ty,
                    binding: None,
                });
                if self.eat(&TokenKind::Comma).is_none() {
                    break;
                }
            }
        }
        self.expect(&TokenKind::RParen, "`)`")?;

        let ret = if self.eat(&TokenKind::Arrow).is_some() {
            Some(self.parse_type()?)
        } else {
            None
        };
        let body = self.parse_block()?;
        let span = fn_token.span.merge(body.span);
        Ok(Function {
            name,
            params,
            ret,
            body,
            span,
        })
    }

    fn parse_type(&mut self) -> Result<Type, Diagnostic> {
        if self.eat(&TokenKind::I32).is_some() {
            Ok(Type::I32)
        } else if self.eat(&TokenKind::Bool).is_some() {
            Ok(Type::Bool)
        } else {
            Err(self.expected("type `i32` or `bool`"))
        }
    }

    fn parse_block(&mut self) -> Result<Block, Diagnostic> {
        let open = self.expect(&TokenKind::LBrace, "`{`")?;
        let mut stmts = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            stmts.push(self.parse_stmt()?);
        }
        let close = self.expect(&TokenKind::RBrace, "`}`")?;
        Ok(Block {
            stmts,
            span: open.span.merge(close.span),
        })
    }

    fn parse_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        self.with_depth(Self::parse_stmt_inner)
    }

    fn parse_stmt_inner(&mut self) -> Result<Stmt, Diagnostic> {
        match self.peek().kind.clone() {
            TokenKind::Let | TokenKind::Var => self.parse_binding(),
            TokenKind::If => {
                let if_token = self.advance();
                self.parse_if_after_keyword(if_token)
            }
            TokenKind::While => self.parse_while(),
            TokenKind::Return => self.parse_return(),
            TokenKind::Print => self.parse_print(),
            TokenKind::LBrace => {
                let block = self.parse_block()?;
                let span = block.span;
                Ok(Stmt {
                    kind: StmtKind::Block(block),
                    span,
                })
            }
            TokenKind::Ident(_) if matches!(self.peek_n(1).kind, TokenKind::Assign) => {
                self.parse_assign()
            }
            _ => self.parse_expr_stmt(),
        }
    }

    fn parse_binding(&mut self) -> Result<Stmt, Diagnostic> {
        let keyword = self.advance();
        let mutable = matches!(keyword.kind, TokenKind::Var);
        let name = self.expect_ident("a variable name")?;
        let ty = if self.eat(&TokenKind::Colon).is_some() {
            Some(self.parse_type()?)
        } else {
            None
        };
        self.expect(&TokenKind::Assign, "`=`")?;
        let init = self.parse_expr()?;
        let semi = self.expect(&TokenKind::Semi, "`;`")?;
        let span = keyword.span.merge(semi.span);
        Ok(Stmt {
            kind: StmtKind::Let {
                name,
                ty,
                init,
                mutable,
                binding: None,
            },
            span,
        })
    }

    fn parse_assign(&mut self) -> Result<Stmt, Diagnostic> {
        let name = self.expect_ident("a variable name")?;
        self.expect(&TokenKind::Assign, "`=`")?;
        let value = self.parse_expr()?;
        let semi = self.expect(&TokenKind::Semi, "`;`")?;
        let span = name.span.merge(semi.span);
        Ok(Stmt {
            kind: StmtKind::Assign {
                name,
                value,
                binding: None,
            },
            span,
        })
    }

    fn parse_if_after_keyword(&mut self, if_token: Token) -> Result<Stmt, Diagnostic> {
        let cond = self.parse_expr()?;
        let then_block = self.parse_block()?;
        let mut span = if_token.span.merge(then_block.span);

        let else_branch = if self.eat(&TokenKind::Else).is_some() {
            if let Some(else_if_token) = self.eat(&TokenKind::If) {
                let nested = self.parse_if_after_keyword(else_if_token)?;
                span = span.merge(nested.span);
                Some(ElseBranch::If(Box::new(nested)))
            } else {
                let block = self.parse_block()?;
                span = span.merge(block.span);
                Some(ElseBranch::Block(block))
            }
        } else {
            None
        };

        Ok(Stmt {
            kind: StmtKind::If {
                cond,
                then_block,
                else_branch,
            },
            span,
        })
    }

    fn parse_while(&mut self) -> Result<Stmt, Diagnostic> {
        let keyword = self.advance();
        let cond = self.parse_expr()?;
        let body = self.parse_block()?;
        let span = keyword.span.merge(body.span);
        Ok(Stmt {
            kind: StmtKind::While { cond, body },
            span,
        })
    }

    fn parse_return(&mut self) -> Result<Stmt, Diagnostic> {
        let keyword = self.advance();
        let (value, span) = if let Some(semi) = self.eat(&TokenKind::Semi) {
            (None, keyword.span.merge(semi.span))
        } else {
            let value = self.parse_expr()?;
            let semi = self.expect(&TokenKind::Semi, "`;`")?;
            (Some(value), keyword.span.merge(semi.span))
        };
        Ok(Stmt {
            kind: StmtKind::Return(value),
            span,
        })
    }

    fn parse_print(&mut self) -> Result<Stmt, Diagnostic> {
        let keyword = self.advance();
        self.expect(&TokenKind::LParen, "`(`")?;
        let arg = if let TokenKind::Str(text) = &self.peek().kind {
            let text = text.clone();
            self.advance();
            PrintArg::Text(text)
        } else {
            PrintArg::Expr(self.parse_expr()?)
        };
        self.expect(&TokenKind::RParen, "`)`")?;
        let semi = self.expect(&TokenKind::Semi, "`;`")?;
        Ok(Stmt {
            kind: StmtKind::Print(arg),
            span: keyword.span.merge(semi.span),
        })
    }

    fn parse_expr_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let expr = self.parse_expr()?;
        let semi = self.expect(&TokenKind::Semi, "`;`")?;
        let span = expr.span.merge(semi.span);
        Ok(Stmt {
            kind: StmtKind::Expr(expr),
            span,
        })
    }

    fn parse_expr(&mut self) -> Result<Expr, Diagnostic> {
        self.parse_expr_bp(1)
    }

    fn parse_expr_bp(&mut self, min_bp: u8) -> Result<Expr, Diagnostic> {
        self.with_depth(|parser| parser.parse_expr_bp_inner(min_bp))
    }

    fn parse_expr_bp_inner(&mut self, min_bp: u8) -> Result<Expr, Diagnostic> {
        let mut left = self.parse_prefix()?;

        while let Some((op, bp)) = self.peek_binary_op() {
            if bp < min_bp {
                break;
            }
            self.advance();
            let right = self.parse_expr_bp(bp + 1)?;
            let span = left.span.merge(right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
                ty: None,
            };
        }

        Ok(left)
    }

    fn parse_prefix(&mut self) -> Result<Expr, Diagnostic> {
        let token = self.peek().clone();
        match token.kind {
            TokenKind::Int(value) => {
                self.advance();
                Ok(Expr {
                    kind: ExprKind::Int(value),
                    span: token.span,
                    ty: None,
                })
            }
            TokenKind::True | TokenKind::False => {
                self.advance();
                let value = matches!(token.kind, TokenKind::True);
                Ok(Expr {
                    kind: ExprKind::Bool(value),
                    span: token.span,
                    ty: None,
                })
            }
            TokenKind::Ident(name) => {
                self.advance();
                let callee = Ident {
                    name,
                    span: token.span,
                };
                if self.eat(&TokenKind::LParen).is_some() {
                    let mut args = Vec::new();
                    if !self.at(&TokenKind::RParen) {
                        loop {
                            args.push(self.parse_expr()?);
                            if self.eat(&TokenKind::Comma).is_none() {
                                break;
                            }
                        }
                    }
                    let close = self.expect(&TokenKind::RParen, "`)`")?;
                    Ok(Expr {
                        span: callee.span.merge(close.span),
                        kind: ExprKind::Call { callee, args },
                        ty: None,
                    })
                } else {
                    Ok(Expr {
                        span: token.span,
                        kind: ExprKind::Var {
                            name: callee.name,
                            binding: None,
                        },
                        ty: None,
                    })
                }
            }
            TokenKind::LParen => {
                self.advance();
                let mut inner = self.parse_expr()?;
                let close = self.expect(&TokenKind::RParen, "`)`")?;
                inner.span = token.span.merge(close.span);
                Ok(inner)
            }
            TokenKind::Minus | TokenKind::Bang => {
                self.advance();
                let op = if matches!(token.kind, TokenKind::Minus) {
                    UnaryOp::Neg
                } else {
                    UnaryOp::Not
                };
                let operand = self.parse_expr_bp(4)?;
                let span = token.span.merge(operand.span);
                Ok(Expr {
                    kind: ExprKind::Unary {
                        op,
                        expr: Box::new(operand),
                    },
                    span,
                    ty: None,
                })
            }
            TokenKind::Str(_) => Err(Diagnostic::new(
                "text literals are only allowed inside `print(...)`",
                token.span,
            )),
            _ => Err(self.expected("an expression")),
        }
    }

    fn peek_binary_op(&self) -> Option<(BinOp, u8)> {
        match self.peek().kind {
            TokenKind::EqEq => Some((BinOp::Eq, 1)),
            TokenKind::NotEq => Some((BinOp::Ne, 1)),
            TokenKind::Lt => Some((BinOp::Lt, 1)),
            TokenKind::Le => Some((BinOp::Le, 1)),
            TokenKind::Gt => Some((BinOp::Gt, 1)),
            TokenKind::Ge => Some((BinOp::Ge, 1)),
            TokenKind::Plus => Some((BinOp::Add, 2)),
            TokenKind::Minus => Some((BinOp::Sub, 2)),
            TokenKind::Star => Some((BinOp::Mul, 3)),
            TokenKind::Slash => Some((BinOp::Div, 3)),
            TokenKind::Percent => Some((BinOp::Rem, 3)),
            _ => None,
        }
    }

    fn expect(
        &mut self,
        expected_kind: &TokenKind,
        description: &str,
    ) -> Result<Token, Diagnostic> {
        if self.at(expected_kind) {
            Ok(self.advance())
        } else {
            Err(self.expected(description))
        }
    }

    fn expect_ident(&mut self, description: &str) -> Result<Ident, Diagnostic> {
        if let TokenKind::Ident(name) = &self.peek().kind {
            let name = name.clone();
            let span = self.advance().span;
            Ok(Ident { name, span })
        } else {
            Err(self.expected(description))
        }
    }

    fn expected(&self, description: &str) -> Diagnostic {
        Diagnostic::new(
            format!("expected {description}, found {}", self.peek().kind.found()),
            self.peek().span,
        )
    }

    fn at(&self, kind: &TokenKind) -> bool {
        discriminant(&self.peek().kind) == discriminant(kind)
    }

    fn eat(&mut self, kind: &TokenKind) -> Option<Token> {
        if self.at(kind) {
            Some(self.advance())
        } else {
            None
        }
    }

    fn advance(&mut self) -> Token {
        let token = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        token
    }

    fn peek(&self) -> &Token {
        self.peek_n(0)
    }

    fn peek_n(&self, offset: usize) -> &Token {
        let last = self.tokens.len().saturating_sub(1);
        self.tokens
            .get(self.pos.saturating_add(offset))
            .unwrap_or(&self.tokens[last])
    }
}
