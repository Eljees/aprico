use crate::ast::{
    Block, ElseBranch, Expr, ExprKind, Function, Param, PrintArg, Program, Stmt, StmtKind, Type,
    UnaryOp,
};
use std::fmt::Write;

const PRELUDE: &str = r#"#include <inttypes.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
"#;

pub fn generate(program: &Program) -> String {
    let mut generator = Generator { next_temp: 0 };
    let mut out = String::new();
    out.push_str(PRELUDE);
    out.push('\n');

    for function in &program.functions {
        out.push_str(&format!("{};\n", generator.signature(function)));
    }
    out.push('\n');

    for function in &program.functions {
        generator.emit_function(function, &mut out);
        out.push('\n');
    }

    out
}

struct Generator {
    next_temp: usize,
}

impl Generator {
    fn signature(&self, function: &Function) -> String {
        let return_type = function_return_type(function);
        let params = function_params(function);
        format!(
            "{} {}({})",
            return_type,
            c_function_name(&function.name.name),
            params
        )
    }

    fn emit_function(&mut self, function: &Function, out: &mut String) {
        let is_main = function.name.name == "main";
        let return_type = function_return_type(function);
        let params = function_params(function);
        let _ = writeln!(
            out,
            "{} {}({}) {{",
            return_type,
            c_function_name(&function.name.name),
            params
        );
        for param in &function.params {
            let _ = writeln!(out, "    (void){};", param_c_name(param));
        }
        self.emit_stmts(&function.body, out, 1, is_main);
        if is_main {
            out.push_str("    return 0;\n");
        }
        out.push_str("}\n");
    }

    fn emit_stmts(&mut self, block: &Block, out: &mut String, indent: usize, is_main: bool) {
        for stmt in &block.stmts {
            self.emit_stmt(stmt, out, indent, is_main);
        }
    }

    fn emit_stmt(&mut self, stmt: &Stmt, out: &mut String, indent: usize, is_main: bool) {
        let pad = "    ".repeat(indent);
        match &stmt.kind {
            StmtKind::Let {
                name,
                init,
                binding,
                ..
            } => {
                let value = self.emit_expr(init, out, indent);
                let ty = init.ty.unwrap_or(Type::I32);
                let c_name = local_c_name(&name.name, binding.unwrap_or(0));
                let _ = writeln!(out, "{pad}{} {c_name} = {value};", c_type(ty, true));
                let _ = writeln!(out, "{pad}(void){c_name};");
            }
            StmtKind::Assign {
                name,
                value,
                binding,
            } => {
                let value = self.emit_expr(value, out, indent);
                let _ = writeln!(
                    out,
                    "{pad}{} = {value};",
                    local_c_name(&name.name, binding.unwrap_or(0))
                );
            }
            StmtKind::If {
                cond,
                then_block,
                else_branch,
            } => {
                let cond = self.emit_expr(cond, out, indent);
                let _ = writeln!(out, "{pad}if ({cond}) {{");
                self.emit_stmts(then_block, out, indent + 1, is_main);
                match else_branch {
                    Some(ElseBranch::Block(block)) => {
                        let _ = writeln!(out, "{pad}}} else {{");
                        self.emit_stmts(block, out, indent + 1, is_main);
                        let _ = writeln!(out, "{pad}}}");
                    }
                    Some(ElseBranch::If(nested)) => {
                        let _ = writeln!(out, "{pad}}} else {{");
                        self.emit_stmt(nested, out, indent + 1, is_main);
                        let _ = writeln!(out, "{pad}}}");
                    }
                    None => {
                        let _ = writeln!(out, "{pad}}}");
                    }
                }
            }
            StmtKind::While { cond, body } => {
                let mut prelude = String::new();
                let cond_c = self.emit_expr(cond, &mut prelude, indent + 1);
                if prelude.is_empty() {
                    let _ = writeln!(out, "{pad}while ({cond_c}) {{");
                    self.emit_stmts(body, out, indent + 1, is_main);
                    let _ = writeln!(out, "{pad}}}");
                } else {
                    let inner = "    ".repeat(indent + 1);
                    let _ = writeln!(out, "{pad}while (true) {{");
                    out.push_str(&prelude);
                    let _ = writeln!(out, "{inner}if (!({cond_c})) {{");
                    let _ = writeln!(out, "{inner}    break;");
                    let _ = writeln!(out, "{inner}}}");
                    self.emit_stmts(body, out, indent + 1, is_main);
                    let _ = writeln!(out, "{pad}}}");
                }
            }
            StmtKind::Block(block) => {
                let _ = writeln!(out, "{pad}{{");
                self.emit_stmts(block, out, indent + 1, is_main);
                let _ = writeln!(out, "{pad}}}");
            }
            StmtKind::Return(value) => match value {
                Some(value) => {
                    let value = self.emit_expr(value, out, indent);
                    let _ = writeln!(out, "{pad}return {value};");
                }
                None if is_main => {
                    let _ = writeln!(out, "{pad}return 0;");
                }
                None => {
                    let _ = writeln!(out, "{pad}return;");
                }
            },
            StmtKind::Print(arg) => match arg {
                PrintArg::Text(text) => {
                    let _ = writeln!(out, "{pad}puts({});", c_string(text));
                }
                PrintArg::Expr(expr) => {
                    let value = self.emit_expr(expr, out, indent);
                    match expr.ty {
                        Some(Type::Bool) => {
                            let _ = writeln!(out, "{pad}puts(({value}) ? \"true\" : \"false\");");
                        }
                        _ => {
                            let _ = writeln!(out, "{pad}printf(\"%\" PRId32 \"\\n\", {value});");
                        }
                    }
                }
            },
            StmtKind::Expr(expr) => {
                if let ExprKind::Call { callee, args } = &expr.kind {
                    self.emit_call(&callee.name, args, None, out, indent);
                }
            }
        }
    }

    fn emit_expr(&mut self, expr: &Expr, out: &mut String, indent: usize) -> String {
        match &expr.kind {
            ExprKind::Int(value) if *value == i64::from(i32::MIN) => {
                "(-2147483647 - 1)".to_string()
            }
            ExprKind::Int(value) => value.to_string(),
            ExprKind::Bool(value) => value.to_string(),
            ExprKind::Var { name, binding } => local_c_name(name, binding.unwrap_or(0)),
            ExprKind::Unary { op, expr: operand } => {
                if matches!(op, UnaryOp::Neg)
                    && matches!(
                        operand.kind,
                        ExprKind::Int(value) if value == i64::from(i32::MAX) + 1
                    )
                {
                    "(-2147483647 - 1)".to_string()
                } else {
                    let value = self.emit_expr(operand, out, indent);
                    let symbol = match op {
                        UnaryOp::Neg => "-",
                        UnaryOp::Not => "!",
                    };
                    format!("({symbol}{value})")
                }
            }
            ExprKind::Binary { op, left, right } => {
                let left = self.emit_expr(left, out, indent);
                let right = self.emit_expr(right, out, indent);
                format!("({left} {} {right})", op.symbol())
            }
            ExprKind::Call { callee, args } => self
                .emit_call(&callee.name, args, expr.ty, out, indent)
                .unwrap_or_else(|| "0".to_string()),
        }
    }

    fn emit_call(
        &mut self,
        callee: &str,
        args: &[Expr],
        result: Option<Type>,
        out: &mut String,
        indent: usize,
    ) -> Option<String> {
        let pad = "    ".repeat(indent);
        let mut arg_temps = Vec::with_capacity(args.len());
        for arg in args {
            let value = self.emit_expr(arg, out, indent);
            let ty = arg.ty.unwrap_or(Type::I32);
            let temp = format!("apt_{}", self.next_temp);
            self.next_temp += 1;
            let _ = writeln!(out, "{pad}{} {temp} = {value};", c_type(ty, true));
            arg_temps.push(temp);
        }

        let call = format!("{}({})", c_function_name(callee), arg_temps.join(", "));

        match result {
            Some(ty) => {
                let temp = format!("apt_{}", self.next_temp);
                self.next_temp += 1;
                let _ = writeln!(out, "{pad}{} {temp} = {call};", c_type(ty, true));
                Some(temp)
            }
            None => {
                let _ = writeln!(out, "{pad}{call};");
                None
            }
        }
    }
}

fn function_return_type(function: &Function) -> String {
    if function.name.name == "main" {
        "int".to_string()
    } else {
        c_type(function.ret.unwrap_or(Type::I32), function.ret.is_some())
    }
}

fn function_params(function: &Function) -> String {
    if function.params.is_empty() {
        "void".to_string()
    } else {
        function
            .params
            .iter()
            .map(|param| format!("{} {}", c_type(param.ty, true), param_c_name(param)))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

fn c_function_name(name: &str) -> String {
    if name == "main" {
        "main".to_string()
    } else {
        format!("ap_{name}")
    }
}

fn c_type(ty: Type, has_value: bool) -> String {
    if !has_value {
        "void".to_string()
    } else {
        match ty {
            Type::I32 => "int32_t".to_string(),
            Type::Bool => "bool".to_string(),
        }
    }
}

fn param_c_name(param: &Param) -> String {
    local_c_name(&param.name.name, param.binding.unwrap_or(0))
}

fn local_c_name(name: &str, id: usize) -> String {
    format!("apv_{name}_{id}")
}

fn c_string(text: &str) -> String {
    let mut out = String::from("\"");
    for byte in text.as_bytes() {
        match byte {
            b'\\' => out.push_str("\\\\"),
            b'"' => out.push_str("\\\""),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(*byte as char),
            other => {
                let _ = write!(out, "\\{other:03o}");
            }
        }
    }
    out.push('"');
    out
}
