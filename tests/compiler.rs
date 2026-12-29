use aprico::ast::{BinOp, Type};
use aprico::lexer::{self, TokenKind};
use aprico::{check_source, compile_to_c, parser};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!(
            "aprico-compiler-test-{}-{label}-{count}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create test temp directory");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn check_error(source: &str) -> String {
    check_source(source)
        .expect_err("expected a diagnostic")
        .message
}

fn find_c_compiler() -> Option<OsString> {
    if let Some(cc) = env::var_os("CC")
        && !cc.is_empty()
    {
        return Some(cc);
    }
    let candidates: &[&str] = if cfg!(windows) {
        &["gcc", "clang", "cc"]
    } else {
        &["cc", "gcc", "clang"]
    };
    for candidate in candidates {
        let available = Command::new(candidate)
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success());
        if available {
            return Some(OsString::from(candidate));
        }
    }
    None
}

#[test]
fn lexer_reads_literals_and_comments_with_positions() {
    let tokens = lexer::lex("0xff 0b1010 1_000 /* a\nb */ x // c\ny").expect("lex");
    let kinds: Vec<TokenKind> = tokens.into_iter().map(|token| token.kind).collect();
    assert_eq!(
        kinds,
        vec![
            TokenKind::Int(255),
            TokenKind::Int(10),
            TokenKind::Int(1000),
            TokenKind::Ident("x".to_string()),
            TokenKind::Ident("y".to_string()),
            TokenKind::Eof,
        ]
    );

    let tokens = lexer::lex("// one\n/* two\nthree */\nconst").expect("lex");
    assert_eq!(tokens[0].kind, TokenKind::Const);
    assert_eq!(tokens[0].span.line, 4);
    assert_eq!(tokens[0].span.col, 1);
}

#[test]
fn lexer_rejects_malformed_literals_and_comments() {
    let cases: &[(&str, &str)] = &[
        ("0x", "expected at least one digit after `0x`"),
        ("0b", "expected at least one digit after `0b`"),
        ("0b102", "invalid digit `2` in binary literal"),
        ("0xg", "invalid digit `g` in hexadecimal literal"),
        ("1__0", "`_` must be between digits in an integer literal"),
        ("0b_1", "`_` must be between digits in an integer literal"),
        ("0x1_", "`_` must be between digits in an integer literal"),
        ("/* open", "unterminated block comment"),
        ("0xffffffffffffffffffff", "integer literal is too large"),
    ];
    for (source, needle) in cases {
        let error = lexer::lex(source).expect_err("expected a lexer error");
        assert!(
            error.message.contains(needle),
            "source {source:?}: missing {needle:?} in {:?}",
            error.message
        );
    }
}

#[test]
fn parser_builds_const_declarations_and_precedence() {
    let source = "const LIMIT: i32 = 1 + 2 * 3;\nfn main() {\n    print(LIMIT);\n}\n";
    let tokens = lexer::lex(source).expect("lex");
    let program = parser::parse(tokens).expect("parse");
    assert_eq!(program.consts.len(), 1);
    assert_eq!(program.functions.len(), 1);

    let constant = &program.consts[0];
    assert_eq!(constant.name.name, "LIMIT");
    assert_eq!(constant.ty, Some(Type::I32));
    match &constant.init.kind {
        aprico::ast::ExprKind::Binary {
            op: BinOp::Add,
            left,
            right,
        } => {
            assert!(matches!(left.kind, aprico::ast::ExprKind::Int(1)));
            assert!(matches!(
                right.kind,
                aprico::ast::ExprKind::Binary { op: BinOp::Mul, .. }
            ));
        }
        other => panic!("unexpected initializer: {other:?}"),
    }
}

#[test]
fn checker_resolves_constants_and_reports_const_errors() {
    assert!(
        check_source(
            "const LIMIT = 10;\nfn main() {\n    var LIMIT = 5;\n    LIMIT = LIMIT + 1;\n    print(LIMIT);\n}\n"
        )
        .is_ok()
    );

    let generated = compile_to_c(
        "const ANSWER: i32 = 6 * 7;\nconst READY = ANSWER > 40;\nfn main() {\n    print(ANSWER);\n    print(READY);\n}\n",
    )
    .expect("compile constants");
    assert!(generated.contains("42"));
    assert!(generated.contains("(true)"));
    assert!(!generated.contains("ANSWER"));
    assert!(!generated.contains("READY"));

    let cases: &[(&str, &str)] = &[
        (
            "const X: i32 = true;\nfn main() {}\n",
            "type mismatch: expected `i32`, found `bool`",
        ),
        (
            "const X = 1;\nconst X = 2;\nfn main() {}\n",
            "constant `X` is already defined",
        ),
        (
            "fn value() -> i32 { return 1; }\nconst X = value();\nfn main() {}\n",
            "function calls are not allowed in constant initializers",
        ),
        (
            "const A = B;\nconst B = 1;\nfn main() {}\n",
            "unknown name `B`",
        ),
        (
            "const X = 1;\nfn main() {\n    X = 2;\n}\n",
            "cannot assign to constant `X`",
        ),
        (
            "const X = 1 / 0;\nfn main() {}\n",
            "division by zero in constant expression",
        ),
        (
            "const X = 1 % 0;\nfn main() {}\n",
            "remainder by zero in constant expression",
        ),
        (
            "const main = 1;\nfn main() {}\n",
            "`main` is already defined as a constant",
        ),
        (
            "fn value() -> i32 { return 1; }\nconst value = 1;\nfn main() {}\n",
            "`value` is already defined as a constant",
        ),
    ];
    for (source, expected) in cases {
        let actual = check_error(source);
        assert_eq!(&actual, expected, "source:\n{source}");
    }
}

#[test]
fn codegen_matches_the_golden_c_file() {
    let source = include_str!("golden/example.apc");
    let generated = compile_to_c(source).expect("compile golden example");
    let expected = include_str!("golden/example.c");
    assert_eq!(normalize(&generated), normalize(expected));
}

#[test]
fn diagnostics_match_the_golden_text() {
    let source = include_str!("golden/type_mismatch.apc");
    let diagnostic = compile_to_c(source).expect_err("expected a type error");
    let rendered = diagnostic.render("bad.apc", source);
    let expected = include_str!("golden/type_mismatch.txt");
    assert_eq!(normalize(&rendered), normalize(expected));
}

#[test]
fn generated_c_compiles_with_warnings_as_errors() {
    let Some(compiler) = find_c_compiler() else {
        panic!("no C compiler found for warning checks");
    };
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let mut sources: Vec<(String, String)> = fs::read_dir(&examples)
        .expect("read examples")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("apc"))
        .map(|path| {
            let name = path
                .file_name()
                .expect("example file name")
                .to_string_lossy()
                .into_owned();
            let source = fs::read_to_string(&path).expect("read example");
            (name, source)
        })
        .collect();
    sources.sort_by(|left, right| left.0.cmp(&right.0));
    sources.push((
        "strict_features".to_string(),
        r#"/* header comment */
const BASE = 0x10;
const FLAG = 0b1010 > 0;
const MIN = -2147483648;

fn unused(x: i32) -> i32 {
    let y = 1_000;
    return x;
}

fn main() {
    print(BASE);
    print(FLAG);
    print(MIN);
    print(-2147483648);
    print(0x7fff_ffff);
    print(0b1010_0101);
    let unused = 1;
    if false {
        unused_param();
    }
}

fn unused_param() {
    let z = 2;
}
"#
        .to_string(),
    ));

    for (name, source) in sources {
        let c_source = compile_to_c(&source).unwrap_or_else(|diagnostic| {
            panic!("{name} failed to compile: {}", diagnostic.message)
        });
        let temp = TempDir::new("warnings");
        let c_path = temp.path.join("program.c");
        let object_name = if cfg!(windows) {
            "program.obj"
        } else {
            "program.o"
        };
        let object_path = temp.path.join(object_name);
        fs::write(&c_path, c_source).expect("write generated C");
        let output = Command::new(&compiler)
            .arg("-std=c11")
            .arg("-O2")
            .arg("-fwrapv")
            .arg("-Wall")
            .arg("-Wextra")
            .arg("-Werror")
            .arg("-c")
            .arg(&c_path)
            .arg("-o")
            .arg(&object_path)
            .output()
            .expect("run C compiler");
        assert!(
            output.status.success(),
            "{name} generated C did not compile cleanly:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn random_and_truncated_input_never_panics() {
    let fragments = [
        "fn ", "const ", "let ", "var ", "if ", "else ", "while ", "return ", "print", "i32",
        "bool", "true", "false", "main", "x", "0", "1", "9", "0x", "0b", "_", "1_0", "+", "-", "*",
        "/", "%", "!", "=", "==", "!=", "<", "<=", ">", ">=", "->", "(", ")", "{", "}", ",", ":",
        ";", "\"", "\\", "/*", "*/", "//", "\n", "\r", " ", "\t",
    ];
    let mut state = 0x1234_5678_9abc_def0u64;
    for case in 0..300 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let count = (state % 40) as usize;
        let mut input = String::new();
        for _ in 0..count {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let index = ((state >> 33) as usize) % fragments.len();
            input.push_str(fragments[index]);
        }
        let result = std::panic::catch_unwind(|| compile_to_c(&input));
        assert!(
            result.is_ok(),
            "compiler panicked on case {case}: {input:?}"
        );
    }

    let valid = "const ANSWER = 0x2a;\n/* comment */\nfn main() {\n    print(ANSWER);\n}\n";
    for end in 0..=valid.len() {
        if valid.is_char_boundary(end) {
            let _ = compile_to_c(&valid[..end]);
        }
    }
}
