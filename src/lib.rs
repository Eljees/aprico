pub mod ast;
pub mod checker;
pub mod codegen;
pub mod diagnostics;
pub mod lexer;
pub mod parser;

use diagnostics::Diagnostic;

pub fn check_source(source: &str) -> Result<(), Diagnostic> {
    let tokens = lexer::lex(source)?;
    let mut program = parser::parse(tokens)?;
    checker::check(&mut program)
}

pub fn compile_to_c(source: &str) -> Result<String, Diagnostic> {
    let tokens = lexer::lex(source)?;
    let mut program = parser::parse(tokens)?;
    checker::check(&mut program)?;
    Ok(codegen::generate(&program))
}
