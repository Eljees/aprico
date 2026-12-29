use crate::ast::{
    BinOp, Block, ConstDecl, ElseBranch, Expr, ExprKind, Function, PrintArg, Program, Stmt,
    StmtKind, Type, UnaryOp,
};
use crate::diagnostics::{Diagnostic, Span};
use std::collections::HashMap;

#[derive(Debug, Clone)]
struct Signature {
    params: Vec<Type>,
    ret: Option<Type>,
}

#[derive(Debug, Clone, Copy)]
struct Binding {
    id: usize,
    ty: Type,
    mutable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ConstValue {
    I32(i32),
    Bool(bool),
}

impl ConstValue {
    fn to_expr_kind(self) -> ExprKind {
        match self {
            ConstValue::I32(value) => ExprKind::Int(i64::from(value)),
            ConstValue::Bool(value) => ExprKind::Bool(value),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct ConstBinding {
    ty: Type,
    value: ConstValue,
}

pub fn check(program: &mut Program) -> Result<(), Diagnostic> {
    let mut checker = Checker::new();

    for function in &program.functions {
        if checker.signatures.contains_key(&function.name.name) {
            return Err(Diagnostic::new(
                format!("function `{}` is already defined", function.name.name),
                function.name.span,
            ));
        }
        if program
            .consts
            .iter()
            .any(|constant| constant.name.name == function.name.name)
        {
            return Err(Diagnostic::new(
                format!("`{}` is already defined as a constant", function.name.name),
                function.name.span,
            ));
        }
        checker.signatures.insert(
            function.name.name.clone(),
            Signature {
                params: function.params.iter().map(|param| param.ty).collect(),
                ret: function.ret,
            },
        );
    }

    for constant in &mut program.consts {
        checker.check_const(constant)?;
    }

    let Some(main) = program
        .functions
        .iter()
        .find(|function| function.name.name == "main")
    else {
        return Err(Diagnostic::new(
            "program must define `fn main()`",
            Span::new(1, 1, 1),
        ));
    };
    if let Some(first_param) = main.params.first() {
        return Err(Diagnostic::new(
            "`main` must not take parameters",
            first_param.name.span,
        ));
    }
    if main.ret.is_some() {
        return Err(Diagnostic::new(
            "`main` must not return a value",
            main.name.span,
        ));
    }

    for function in &mut program.functions {
        checker.check_function(function)?;
    }
    Ok(())
}

struct Checker {
    signatures: HashMap<String, Signature>,
    consts: HashMap<String, ConstBinding>,
    scopes: Vec<HashMap<String, Binding>>,
    next_id: usize,
    current_ret: Option<Type>,
    current_name: String,
}

impl Checker {
    fn new() -> Self {
        Self {
            signatures: HashMap::new(),
            consts: HashMap::new(),
            scopes: Vec::new(),
            next_id: 1,
            current_ret: None,
            current_name: String::new(),
        }
    }

    fn check_const(&mut self, constant: &mut ConstDecl) -> Result<(), Diagnostic> {
        if self.consts.contains_key(&constant.name.name) {
            return Err(Diagnostic::new(
                format!("constant `{}` is already defined", constant.name.name),
                constant.name.span,
            ));
        }
        if self.signatures.contains_key(&constant.name.name) {
            return Err(Diagnostic::new(
                format!("`{}` is already defined as a function", constant.name.name),
                constant.name.span,
            ));
        }
        if let Some(span) = first_call_span(&constant.init) {
            return Err(Diagnostic::new(
                "function calls are not allowed in constant initializers",
                span,
            ));
        }

        let init_ty = self.check_expr(&mut constant.init)?;
        let ty = match constant.ty {
            Some(declared) if declared != init_ty => {
                return Err(Diagnostic::new(
                    format!("type mismatch: expected `{declared}`, found `{init_ty}`"),
                    constant.init.span,
                ));
            }
            Some(declared) => declared,
            None => init_ty,
        };
        let value = eval_const_expr(&constant.init)?;
        self.consts
            .insert(constant.name.name.clone(), ConstBinding { ty, value });
        Ok(())
    }

    fn fresh_id(&mut self) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn check_function(&mut self, function: &mut Function) -> Result<(), Diagnostic> {
        self.scopes.clear();
        self.scopes.push(HashMap::new());
        self.current_ret = function.ret;
        self.current_name = function.name.name.clone();

        for param in &mut function.params {
            if self
                .scopes
                .last()
                .is_some_and(|scope| scope.contains_key(&param.name.name))
            {
                return Err(Diagnostic::new(
                    format!("parameter `{}` is already defined", param.name.name),
                    param.name.span,
                ));
            }
            let id = self.fresh_id();
            param.binding = Some(id);
            if let Some(scope) = self.scopes.last_mut() {
                scope.insert(
                    param.name.name.clone(),
                    Binding {
                        id,
                        ty: param.ty,
                        mutable: true,
                    },
                );
            }
        }

        self.check_block_contents(&mut function.body)?;

        if let Some(ret) = function.ret
            && !block_always_returns(&function.body)
        {
            return Err(Diagnostic::new(
                format!(
                    "function `{}` must return a value of type `{ret}` on every path",
                    function.name.name
                ),
                function.body.span,
            ));
        }

        self.scopes.pop();
        Ok(())
    }

    fn check_block_scoped(&mut self, block: &mut Block) -> Result<(), Diagnostic> {
        self.scopes.push(HashMap::new());
        self.check_block_contents(block)?;
        self.scopes.pop();
        Ok(())
    }

    fn check_block_contents(&mut self, block: &mut Block) -> Result<(), Diagnostic> {
        for stmt in &mut block.stmts {
            self.check_stmt(stmt)?;
        }
        Ok(())
    }

    fn check_stmt(&mut self, stmt: &mut Stmt) -> Result<(), Diagnostic> {
        match &mut stmt.kind {
            StmtKind::Let {
                name,
                ty,
                init,
                mutable,
                binding,
            } => {
                let init_ty = self.check_expr(init)?;
                let value_ty = match ty {
                    Some(declared) if *declared != init_ty => {
                        return Err(Diagnostic::new(
                            format!("type mismatch: expected `{declared}`, found `{init_ty}`"),
                            init.span,
                        ));
                    }
                    Some(declared) => *declared,
                    None => init_ty,
                };
                if self
                    .scopes
                    .last()
                    .is_some_and(|scope| scope.contains_key(&name.name))
                {
                    return Err(Diagnostic::new(
                        format!("`{}` is already defined in this scope", name.name),
                        name.span,
                    ));
                }
                let id = self.fresh_id();
                *binding = Some(id);
                if let Some(scope) = self.scopes.last_mut() {
                    scope.insert(
                        name.name.clone(),
                        Binding {
                            id,
                            ty: value_ty,
                            mutable: *mutable,
                        },
                    );
                }
            }
            StmtKind::Assign {
                name,
                value,
                binding,
            } => {
                let Some(existing) = self.lookup(&name.name) else {
                    if self.consts.contains_key(&name.name) {
                        return Err(Diagnostic::new(
                            format!("cannot assign to constant `{}`", name.name),
                            name.span,
                        ));
                    }
                    return Err(Diagnostic::new(
                        format!("unknown name `{}`", name.name),
                        name.span,
                    ));
                };
                if !existing.mutable {
                    return Err(Diagnostic::new(
                        format!("cannot assign to `let` binding `{}`", name.name),
                        name.span,
                    ));
                }
                let value_ty = self.check_expr(value)?;
                if value_ty != existing.ty {
                    return Err(Diagnostic::new(
                        format!(
                            "cannot assign `{value_ty}` to `{}` of type `{}`",
                            name.name, existing.ty
                        ),
                        value.span,
                    ));
                }
                *binding = Some(existing.id);
            }
            StmtKind::If {
                cond,
                then_block,
                else_branch,
            } => {
                self.check_condition(cond, "if")?;
                self.check_block_scoped(then_block)?;
                if let Some(branch) = else_branch {
                    match branch {
                        ElseBranch::Block(block) => self.check_block_scoped(block)?,
                        ElseBranch::If(nested) => self.check_stmt(nested)?,
                    }
                }
            }
            StmtKind::While { cond, body } => {
                self.check_condition(cond, "while")?;
                self.check_block_scoped(body)?;
            }
            StmtKind::Block(block) => self.check_block_scoped(block)?,
            StmtKind::Return(value) => match (self.current_ret, value) {
                (None, None) => {}
                (None, Some(expr)) => {
                    return Err(Diagnostic::new(
                        format!(
                            "cannot return a value from `{}`, which has no return type",
                            self.current_name
                        ),
                        expr.span,
                    ));
                }
                (Some(ret), None) => {
                    return Err(Diagnostic::new(
                        format!("expected a value of type `{ret}` after `return`"),
                        stmt.span,
                    ));
                }
                (Some(ret), Some(expr)) => {
                    let actual = self.check_expr(expr)?;
                    if actual != ret {
                        return Err(Diagnostic::new(
                            format!("return type mismatch: expected `{ret}`, found `{actual}`"),
                            expr.span,
                        ));
                    }
                }
            },
            StmtKind::Print(arg) => {
                if let PrintArg::Expr(expr) = arg {
                    self.check_expr(expr)?;
                }
            }
            StmtKind::Expr(expr) => {
                if !matches!(&expr.kind, ExprKind::Call { .. }) {
                    return Err(Diagnostic::new(
                        "only function calls can be used as statements",
                        expr.span,
                    ));
                }
                self.check_call_expr(expr, true)?;
            }
        }
        Ok(())
    }

    fn check_condition(&mut self, cond: &mut Expr, keyword: &str) -> Result<(), Diagnostic> {
        let actual = self.check_expr(cond)?;
        if actual != Type::Bool {
            return Err(Diagnostic::new(
                format!("`{keyword}` condition must be `bool`, found `{actual}`"),
                cond.span,
            ));
        }
        Ok(())
    }

    fn lookup(&self, name: &str) -> Option<Binding> {
        for scope in self.scopes.iter().rev() {
            if let Some(binding) = scope.get(name) {
                return Some(*binding);
            }
        }
        None
    }

    fn check_expr(&mut self, expr: &mut Expr) -> Result<Type, Diagnostic> {
        if matches!(&expr.kind, ExprKind::Call { .. }) {
            let Some(ty) = self.check_call_expr(expr, false)? else {
                return Err(Diagnostic::new(
                    "function call does not produce a value",
                    expr.span,
                ));
            };
            return Ok(ty);
        }

        let variable_name = match &expr.kind {
            ExprKind::Var { name, .. } => Some(name.clone()),
            _ => None,
        };
        if let Some(name) = variable_name {
            if let Some(found) = self.lookup(&name) {
                if let ExprKind::Var { binding, .. } = &mut expr.kind {
                    *binding = Some(found.id);
                }
                expr.ty = Some(found.ty);
                return Ok(found.ty);
            }
            if let Some(constant) = self.consts.get(&name).copied() {
                expr.kind = constant.value.to_expr_kind();
                expr.ty = Some(constant.ty);
                return Ok(constant.ty);
            }
            return Err(Diagnostic::new(format!("unknown name `{name}`"), expr.span));
        }

        let ty = match &mut expr.kind {
            ExprKind::Int(value) => {
                if *value > i64::from(i32::MAX) {
                    return Err(Diagnostic::new(
                        format!("integer literal `{value}` is out of range for `i32`"),
                        expr.span,
                    ));
                }
                Type::I32
            }
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Var { .. } => unreachable!("variables are resolved above"),
            ExprKind::Unary { op, expr: operand } => {
                let is_i32_min = matches!(op, UnaryOp::Neg)
                    && matches!(operand.kind, ExprKind::Int(value) if value == i64::from(i32::MAX) + 1);
                if is_i32_min {
                    operand.ty = Some(Type::I32);
                    Type::I32
                } else {
                    let actual = self.check_expr(operand)?;
                    match op {
                        UnaryOp::Neg => {
                            if actual != Type::I32 {
                                return Err(Diagnostic::new(
                                    format!("operator `-` expects `i32`, found `{actual}`"),
                                    operand.span,
                                ));
                            }
                            Type::I32
                        }
                        UnaryOp::Not => {
                            if actual != Type::Bool {
                                return Err(Diagnostic::new(
                                    format!("operator `!` expects `bool`, found `{actual}`"),
                                    operand.span,
                                ));
                            }
                            Type::Bool
                        }
                    }
                }
            }
            ExprKind::Binary { op, left, right } => {
                let left_ty = self.check_expr(left)?;
                let right_ty = self.check_expr(right)?;
                self.check_binary(*op, left_ty, right_ty, left.span, right.span)?
            }
            ExprKind::Call { .. } => {
                return Err(Diagnostic::new(
                    "function call does not produce a value",
                    expr.span,
                ));
            }
        };
        expr.ty = Some(ty);
        Ok(ty)
    }

    fn check_binary(
        &self,
        op: BinOp,
        left: Type,
        right: Type,
        left_span: Span,
        right_span: Span,
    ) -> Result<Type, Diagnostic> {
        let symbol = op.symbol();
        if op.is_arithmetic() {
            if left != Type::I32 {
                return Err(Diagnostic::new(
                    format!("operator `{symbol}` expects `i32` operands, found `{left}`"),
                    left_span,
                ));
            }
            if right != Type::I32 {
                return Err(Diagnostic::new(
                    format!("operator `{symbol}` expects `i32` operands, found `{right}`"),
                    right_span,
                ));
            }
            return Ok(Type::I32);
        }

        if op.is_ordering() {
            if left != Type::I32 {
                return Err(Diagnostic::new(
                    format!("operator `{symbol}` expects `i32` operands, found `{left}`"),
                    left_span,
                ));
            }
            if right != Type::I32 {
                return Err(Diagnostic::new(
                    format!("operator `{symbol}` expects `i32` operands, found `{right}`"),
                    right_span,
                ));
            }
            return Ok(Type::Bool);
        }

        if left != right {
            return Err(Diagnostic::new(
                format!("cannot compare `{left}` and `{right}` with `{symbol}`"),
                right_span,
            ));
        }
        Ok(Type::Bool)
    }

    fn check_call_expr(
        &mut self,
        expr: &mut Expr,
        allow_void: bool,
    ) -> Result<Option<Type>, Diagnostic> {
        let call_span = expr.span;
        let ExprKind::Call { callee, args } = &mut expr.kind else {
            return Err(Diagnostic::new("expected a function call", call_span));
        };
        let name = callee.name.clone();
        let callee_span = callee.span;
        let Some(signature) = self.signatures.get(&name).cloned() else {
            return Err(Diagnostic::new(
                format!("unknown function `{name}`"),
                callee_span,
            ));
        };

        if args.len() != signature.params.len() {
            let expected = signature.params.len();
            let plural = if expected == 1 { "" } else { "s" };
            return Err(Diagnostic::new(
                format!(
                    "function `{name}` expects {expected} argument{plural}, found {}",
                    args.len()
                ),
                call_span,
            ));
        }

        for (index, (arg, expected)) in args.iter_mut().zip(&signature.params).enumerate() {
            let actual = self.check_expr(arg)?;
            if actual != *expected {
                return Err(Diagnostic::new(
                    format!(
                        "argument {} to `{name}` has type `{actual}`, expected `{expected}`",
                        index + 1
                    ),
                    arg.span,
                ));
            }
        }

        if signature.ret.is_none() && !allow_void {
            return Err(Diagnostic::new(
                format!("function `{name}` does not return a value"),
                call_span,
            ));
        }

        expr.ty = signature.ret;
        Ok(signature.ret)
    }
}

fn first_call_span(expr: &Expr) -> Option<Span> {
    match &expr.kind {
        ExprKind::Call { .. } => Some(expr.span),
        ExprKind::Unary { expr, .. } => first_call_span(expr),
        ExprKind::Binary { left, right, .. } => {
            first_call_span(left).or_else(|| first_call_span(right))
        }
        ExprKind::Int(_) | ExprKind::Bool(_) | ExprKind::Var { .. } => None,
    }
}

fn eval_const_expr(expr: &Expr) -> Result<ConstValue, Diagnostic> {
    match &expr.kind {
        ExprKind::Int(value) => {
            let value = i32::try_from(*value).map_err(|_| {
                Diagnostic::new(
                    format!("integer literal `{value}` is out of range for `i32`"),
                    expr.span,
                )
            })?;
            Ok(ConstValue::I32(value))
        }
        ExprKind::Bool(value) => Ok(ConstValue::Bool(*value)),
        ExprKind::Unary { op, expr: operand } => {
            if matches!(op, UnaryOp::Neg)
                && matches!(operand.kind, ExprKind::Int(value) if value == i64::from(i32::MAX) + 1)
            {
                return Ok(ConstValue::I32(i32::MIN));
            }
            let value = eval_const_expr(operand)?;
            match (op, value) {
                (UnaryOp::Neg, ConstValue::I32(value)) => Ok(ConstValue::I32(value.wrapping_neg())),
                (UnaryOp::Not, ConstValue::Bool(value)) => Ok(ConstValue::Bool(!value)),
                _ => Err(Diagnostic::new("invalid constant expression", expr.span)),
            }
        }
        ExprKind::Binary { op, left, right } => {
            let left = eval_const_expr(left)?;
            let right = eval_const_expr(right)?;
            eval_const_binary(*op, left, right, expr.span)
        }
        ExprKind::Var { .. } => Err(Diagnostic::new(
            "constant initializer must only use literals and earlier constants",
            expr.span,
        )),
        ExprKind::Call { .. } => Err(Diagnostic::new(
            "function calls are not allowed in constant initializers",
            expr.span,
        )),
    }
}

fn eval_const_binary(
    op: BinOp,
    left: ConstValue,
    right: ConstValue,
    span: Span,
) -> Result<ConstValue, Diagnostic> {
    match (op, left, right) {
        (BinOp::Add, ConstValue::I32(a), ConstValue::I32(b)) => {
            Ok(ConstValue::I32(a.wrapping_add(b)))
        }
        (BinOp::Sub, ConstValue::I32(a), ConstValue::I32(b)) => {
            Ok(ConstValue::I32(a.wrapping_sub(b)))
        }
        (BinOp::Mul, ConstValue::I32(a), ConstValue::I32(b)) => {
            Ok(ConstValue::I32(a.wrapping_mul(b)))
        }
        (BinOp::Div, ConstValue::I32(a), ConstValue::I32(b)) => {
            if b == 0 {
                return Err(Diagnostic::new(
                    "division by zero in constant expression",
                    span,
                ));
            }
            Ok(ConstValue::I32(a.wrapping_div(b)))
        }
        (BinOp::Rem, ConstValue::I32(a), ConstValue::I32(b)) => {
            if b == 0 {
                return Err(Diagnostic::new(
                    "remainder by zero in constant expression",
                    span,
                ));
            }
            Ok(ConstValue::I32(a.wrapping_rem(b)))
        }
        (BinOp::Lt, ConstValue::I32(a), ConstValue::I32(b)) => Ok(ConstValue::Bool(a < b)),
        (BinOp::Le, ConstValue::I32(a), ConstValue::I32(b)) => Ok(ConstValue::Bool(a <= b)),
        (BinOp::Gt, ConstValue::I32(a), ConstValue::I32(b)) => Ok(ConstValue::Bool(a > b)),
        (BinOp::Ge, ConstValue::I32(a), ConstValue::I32(b)) => Ok(ConstValue::Bool(a >= b)),
        (BinOp::Eq, a, b) => Ok(ConstValue::Bool(a == b)),
        (BinOp::Ne, a, b) => Ok(ConstValue::Bool(a != b)),
        _ => Err(Diagnostic::new("invalid constant expression", span)),
    }
}

fn block_always_returns(block: &Block) -> bool {
    block.stmts.iter().any(stmt_always_returns)
}

fn stmt_always_returns(stmt: &Stmt) -> bool {
    match &stmt.kind {
        StmtKind::Return(_) => true,
        StmtKind::Block(block) => block_always_returns(block),
        StmtKind::If {
            then_block,
            else_branch: Some(branch),
            ..
        } => {
            let else_returns = match branch {
                ElseBranch::Block(block) => block_always_returns(block),
                ElseBranch::If(nested) => stmt_always_returns(nested),
            };
            block_always_returns(then_block) && else_returns
        }
        _ => false,
    }
}
