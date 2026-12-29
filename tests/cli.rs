use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = env::temp_dir().join(format!(
            "aprico-test-{}-{label}-{count}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create test temp directory");
        Self { path }
    }

    fn write(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.path.join(name);
        fs::write(&path, contents).expect("write test source");
        path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn aprico() -> Command {
    Command::new(env!("CARGO_BIN_EXE_aprico"))
}

fn examples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples")
}

fn find_c_compiler() -> String {
    if let Ok(cc) = env::var("CC")
        && !cc.is_empty()
    {
        return cc;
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
            return (*candidate).to_string();
        }
    }
    panic!("no C compiler available for tests");
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn run_file(path: &Path) -> Output {
    aprico()
        .arg("run")
        .arg(path)
        .output()
        .expect("start aprico")
}

#[test]
fn examples_match_expected_output() {
    let mut names: Vec<String> = fs::read_dir(examples_dir())
        .expect("read examples directory")
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("apc") {
                path.file_stem()
                    .map(|stem| stem.to_string_lossy().into_owned())
            } else {
                None
            }
        })
        .collect();
    names.sort();
    assert!(!names.is_empty(), "examples directory has no .apc files");

    for name in names {
        let source = examples_dir().join(format!("{name}.apc"));
        let output = run_file(&source);
        let stderr = normalize(&String::from_utf8_lossy(&output.stderr));
        assert!(
            output.status.success(),
            "example `{name}` failed:\n{stderr}"
        );
        assert!(
            stderr.is_empty(),
            "example `{name}` wrote to stderr:\n{stderr}"
        );
        let expected_path = examples_dir().join(format!("{name}.out"));
        let expected = fs::read_to_string(&expected_path)
            .unwrap_or_else(|error| panic!("read {}: {error}", expected_path.display()));
        let actual = normalize(&String::from_utf8_lossy(&output.stdout));
        assert_eq!(actual, normalize(&expected), "example `{name}` output");
    }
}

#[test]
fn extra_language_features_run_correctly() {
    let dir = TempDir::new("features");
    let source = r#"// Comments run to the end of the line.
fn main() {
    print(-2147483648);
    print(sign(-5));
    print(sign(0));
    print(sign(9));
    print(true == (1 < 2));
    print(true != false);
    var n = 10;
    print(descending(n));
    let tmp = 5;
    print(tmp);
    print(tmp_1(tmp));
    while (never()) {
        print("unreachable");
    }
    print(print_i32() + print_bool());
    print(add(20, 22));
    print("quote: \" slash: \\ newline:\nnext");
}

fn sign(n: i32) -> i32 {
    if n < 0 {
        return -1;
    } else if n == 0 {
        return 0;
    } else {
        return 1;
    }
}

fn descending(n: i32) -> i32 {
    var total = 0;
    while n > 0 {
        total = total + n;
        n = n - 1;
    }
    return total;
}

fn never() -> bool {
    print("condition");
    return false;
}

fn print_i32() -> i32 {
    return 7;
}

fn print_bool() -> i32 {
    return 8;
}

fn add(int: i32, static: i32) -> i32 {
    return int + static;
}

fn tmp_1(x: i32) -> i32 {
    return x + 100;
}
"#;
    let path = dir.write("features.apc", source);
    let output = run_file(&path);
    let stderr = normalize(&String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "compilation failed:\n{stderr}");
    let expected = "-2147483648\n-1\n0\n1\ntrue\ntrue\n55\n5\n105\ncondition\n15\n42\nquote: \" slash: \\ newline:\nnext\n";
    assert_eq!(
        normalize(&String::from_utf8_lossy(&output.stdout)),
        expected
    );
}

#[test]
fn fizzbuzz_also_works_directly_inside_main() {
    let dir = TempDir::new("inline-fizzbuzz");
    let source = r#"fn main() {
    var i: i32 = 1;
    while i <= 100 {
        if i % 15 == 0 {
            print("FizzBuzz");
        } else if i % 3 == 0 {
            print("Fizz");
        } else if i % 5 == 0 {
            print("Buzz");
        } else {
            print(i);
        }
        i = i + 1;
    }
}
"#;
    let path = dir.write("inline_fizzbuzz.apc", source);
    let output = run_file(&path);
    let stderr = normalize(&String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "compilation failed:\n{stderr}");
    let expected =
        fs::read_to_string(examples_dir().join("fizzbuzz.out")).expect("read fizzbuzz.out");
    assert_eq!(
        normalize(&String::from_utf8_lossy(&output.stdout)),
        normalize(&expected)
    );
}

#[test]
fn build_creates_a_runnable_binary() {
    let dir = TempDir::new("build");
    let source = examples_dir().join("seven.apc");
    let output = aprico()
        .arg("build")
        .arg(&source)
        .current_dir(&dir.path)
        .output()
        .expect("start aprico build");
    let stderr = normalize(&String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "build failed:\n{stderr}");
    assert!(stderr.is_empty(), "build wrote to stderr:\n{stderr}");

    let exe = dir.path.join(format!("seven{}", env::consts::EXE_SUFFIX));
    assert!(exe.is_file(), "expected binary at {}", exe.display());
    let run = Command::new(&exe).output().expect("run built binary");
    assert!(run.status.success());
    assert_eq!(normalize(&String::from_utf8_lossy(&run.stdout)), "7\n");

    let custom = dir.path.join(format!("custom{}", env::consts::EXE_SUFFIX));
    let output = aprico()
        .arg("build")
        .arg(&source)
        .arg("-o")
        .arg(&custom)
        .output()
        .expect("start aprico build -o");
    assert!(
        output.status.success(),
        "build -o failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(custom.is_file());
}

#[test]
fn run_emit_c_saves_the_generated_c() {
    let dir = TempDir::new("emit-c");
    let source = dir.write("seven.apc", "fn main() {\n    print(7);\n}\n");
    let c_path = dir.path.join("seven.c");

    assert!(run_file(&source).status.success());
    assert!(!c_path.exists(), "plain `run` left {}", c_path.display());

    let output = aprico()
        .arg("run")
        .arg("--emit-c")
        .arg(&source)
        .output()
        .expect("start aprico run --emit-c");
    assert!(
        output.status.success(),
        "run --emit-c failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = normalize(&String::from_utf8_lossy(&output.stdout));
    let (saved, program) = stdout.split_once('\n').expect("a path line");
    assert_eq!(program, "7\n");
    let printed = Path::new(saved.strip_prefix("saved ").expect("a saved path"));
    assert_eq!(printed, c_path);
    let c_source = fs::read_to_string(printed).expect("read the generated C");
    assert!(c_source.contains("int main("), "not C:\n{c_source}");
}

#[test]
fn run_emit_c_does_not_overwrite_the_source() {
    let dir = TempDir::new("emit-c-source");
    let program = "fn main() {\n    print(7);\n}\n";
    let source = dir.write("seven.c", program);
    let output = aprico()
        .arg("run")
        .arg("--emit-c")
        .arg(&source)
        .output()
        .expect("start aprico run --emit-c");
    assert!(!output.status.success());
    assert_eq!(fs::read_to_string(&source).expect("read source"), program);
}

#[test]
fn check_validates_without_running_the_c_compiler() {
    let dir = TempDir::new("check");
    let good = dir.write("good.apc", "fn main() {\n    print(1 + 2);\n}\n");
    let missing_cc = "aprico-missing-c-compiler-for-check";
    let output = aprico()
        .arg("check")
        .arg(&good)
        .env("CC", missing_cc)
        .output()
        .expect("start aprico check");
    assert!(
        output.status.success(),
        "check failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty(), "check wrote to stdout");
    assert!(output.stderr.is_empty(), "check wrote to stderr");
    assert!(!dir.path.join("good.c").exists());

    let bad = dir.write("bad.apc", "fn main() {\n    let x: i32 = false;\n}\n");
    let output = aprico()
        .arg("check")
        .arg(&bad)
        .env("CC", missing_cc)
        .output()
        .expect("start aprico check");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = normalize(&String::from_utf8_lossy(&output.stderr));
    for needle in [
        "error: type mismatch: expected `i32`, found `bool`",
        "bad.apc:2:18",
    ] {
        assert!(stderr.contains(needle), "missing {needle:?} in:\n{stderr}");
    }

    let output = aprico()
        .arg("check")
        .output()
        .expect("start aprico check without a file");
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("`check` needs a source file"));
}

#[test]
fn cc_flag_overrides_the_environment_and_reports_usage_errors() {
    let compiler = find_c_compiler();
    let dir = TempDir::new("cc-flag");
    let source = dir.write("seven.apc", "fn main() {\n    print(7);\n}\n");
    let missing_cc = "aprico-missing-c-compiler-for-cc";

    let output = aprico()
        .arg("run")
        .arg("--cc")
        .arg(&compiler)
        .arg(&source)
        .env("CC", missing_cc)
        .output()
        .expect("start aprico run --cc");
    assert!(
        output.status.success(),
        "run --cc failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(normalize(&String::from_utf8_lossy(&output.stdout)), "7\n");

    let built = dir.path.join(format!("seven{}", env::consts::EXE_SUFFIX));
    let output = aprico()
        .arg("build")
        .arg("--cc")
        .arg(&compiler)
        .arg(&source)
        .arg("-o")
        .arg(&built)
        .env("CC", missing_cc)
        .output()
        .expect("start aprico build --cc");
    assert!(
        output.status.success(),
        "build --cc failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let run = Command::new(&built).output().expect("run built binary");
    assert!(run.status.success());
    assert_eq!(normalize(&String::from_utf8_lossy(&run.stdout)), "7\n");

    for args in [["run", "--cc"], ["build", "--cc"]] {
        let output = aprico()
            .args(args)
            .output()
            .expect("start aprico with missing --cc value");
        assert_eq!(output.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("`--cc` requires a compiler path")
        );
    }

    let output = aprico()
        .arg("run")
        .arg("--cc")
        .arg("aprico-compiler-that-does-not-exist")
        .arg(&source)
        .output()
        .expect("start aprico run with a missing compiler");
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("could not run C compiler"),
        "unexpected stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn constants_literals_and_block_comments_run_correctly() {
    let dir = TempDir::new("modern-syntax");
    let source = r#"/* leading block comment
   spanning lines */
const LIMIT: i32 = 0x10 + 0b1010;
const BIG = 1_000_000;
const ENABLED = LIMIT > 20;
const MIN = -2147483648;
const NEXT = LIMIT * 2 - 1;
// line comment
fn main() {
    print(LIMIT);
    print(BIG);
    print(ENABLED);
    print(MIN);
    print(NEXT);
    print(0b1010_0101);
    print(0x7fff_ffff);
    var x = 1_000;
    x = x + 0b1_0; /* inline block comment */
    print(x);
    let LIMIT = 5;
    print(LIMIT);
}
"#;
    let path = dir.write("modern.apc", source);
    let output = run_file(&path);
    let stderr = normalize(&String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "compilation failed:\n{stderr}");
    assert_eq!(
        normalize(&String::from_utf8_lossy(&output.stdout)),
        "26\n1000000\ntrue\n-2147483648\n51\n165\n2147483647\n1002\n5\n"
    );
}

#[test]
fn version_and_bad_usage_are_handled() {
    let output = aprico().arg("--version").output().expect("start aprico");
    assert!(output.status.success());
    assert_eq!(
        normalize(&String::from_utf8_lossy(&output.stdout)),
        format!("aprico {}\n", env!("CARGO_PKG_VERSION"))
    );

    let output = aprico().arg("unknown").output().expect("start aprico");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown command"));
    assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
}

#[test]
fn missing_semicolon_shows_location_and_line() {
    let dir = TempDir::new("semicolon");
    let path = dir.write("bad.apc", "fn main() {\n    let x = 1\n}\n");
    let output = run_file(&path);
    assert!(!output.status.success());
    let stderr = normalize(&String::from_utf8_lossy(&output.stderr));
    for needle in [
        "error: expected `;`, found `}`",
        "bad.apc:3:1",
        "3 | }",
        "  | ^",
    ] {
        assert!(stderr.contains(needle), "missing {needle:?} in:\n{stderr}");
    }
}

#[test]
fn assignment_to_let_is_rejected() {
    let dir = TempDir::new("let");
    let path = dir.write("bad.apc", "fn main() {\n    let x = 1;\n    x = 2;\n}\n");
    let output = run_file(&path);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = normalize(&String::from_utf8_lossy(&output.stderr));
    for needle in [
        "error: cannot assign to `let` binding `x`",
        "bad.apc:3:5",
        "3 |     x = 2;",
        "  |     ^",
    ] {
        assert!(stderr.contains(needle), "missing {needle:?} in:\n{stderr}");
    }
}

#[test]
fn frontend_rejects_invalid_programs_with_actionable_errors() {
    let cases: &[(&str, &str, &[&str])] = &[
        (
            "misspelled name",
            r#"fn main() {
    print(score);
}
"#,
            &[
                "error: unknown name `score`",
                "bad.apc:2:11",
                "2 |     print(score);",
                "  |           ^^^^^",
            ],
        ),
        (
            "initializer type mismatch",
            r#"fn main() {
    let x: i32 = true;
}
"#,
            &[
                "error: type mismatch: expected `i32`, found `bool`",
                "bad.apc:2:18",
            ],
        ),
        (
            "assignment type mismatch",
            r#"fn main() {
    var x = 1;
    x = false;
}
"#,
            &[
                "error: cannot assign `bool` to `x` of type `i32`",
                "bad.apc:3:9",
            ],
        ),
        (
            "non-bool if condition",
            r#"fn main() {
    if 1 {
        print(1);
    }
}
"#,
            &[
                "error: `if` condition must be `bool`, found `i32`",
                "bad.apc:2:8",
            ],
        ),
        (
            "non-bool while condition",
            r#"fn main() {
    while 1 {
    }
}
"#,
            &[
                "error: `while` condition must be `bool`, found `i32`",
                "bad.apc:2:11",
            ],
        ),
        (
            "unknown function",
            r#"fn main() {
    helper();
}
"#,
            &["error: unknown function `helper`", "bad.apc:2:5"],
        ),
        (
            "wrong argument count",
            r#"fn add(a: i32, b: i32) -> i32 {
    return a + b;
}
fn main() {
    print(add(1));
}
"#,
            &["error: function `add` expects 2 arguments, found 1"],
        ),
        (
            "wrong argument type",
            r#"fn add(a: i32, b: i32) -> i32 {
    return a + b;
}
fn main() {
    print(add(1, false));
}
"#,
            &[
                "error: argument 2 to `add` has type `bool`, expected `i32`",
                "bad.apc:5:18",
            ],
        ),
        (
            "missing return path",
            r#"fn f(n: i32) -> i32 {
    if n > 0 {
        return n;
    }
}
fn main() {
    print(f(1));
}
"#,
            &["error: function `f` must return a value of type `i32` on every path"],
        ),
        (
            "missing return value",
            r#"fn f() -> i32 {
    return;
}
fn main() {
    print(f());
}
"#,
            &["error: expected a value of type `i32` after `return`"],
        ),
        (
            "value returned from void function",
            r#"fn f() {
    return 1;
}
fn main() {
    f();
}
"#,
            &["error: cannot return a value from `f`, which has no return type"],
        ),
        (
            "void call used as value",
            r#"fn f() {
}
fn main() {
    print(f());
}
"#,
            &["error: function `f` does not return a value"],
        ),
        (
            "text literal outside print",
            r#"fn main() {
    let message = "hello";
}
"#,
            &[
                "error: text literals are only allowed inside `print(...)`",
                "bad.apc:2:19",
                "  |                   ^^^^^^^",
            ],
        ),
        (
            "unknown escape sequence",
            r#"fn main() {
    print("bad \q");
}
"#,
            &["error: unknown escape sequence `\\q`", "bad.apc:2:16"],
        ),
        (
            "unterminated string",
            r#"fn main() {
    print("oops);
}
"#,
            &["error: unterminated string literal", "bad.apc:2:11"],
        ),
        (
            "unexpected character",
            "fn main() {\n    @\n}\n",
            &["error: unexpected character `@`", "bad.apc:2:5"],
        ),
        (
            "duplicate local",
            r#"fn main() {
    let x = 1;
    let x = 2;
}
"#,
            &["error: `x` is already defined in this scope", "bad.apc:3:9"],
        ),
        (
            "unknown assignment target",
            r#"fn main() {
    x = 1;
}
"#,
            &["error: unknown name `x`", "bad.apc:2:5"],
        ),
        (
            "non-call expression statement",
            r#"fn main() {
    1 + 2;
}
"#,
            &[
                "error: only function calls can be used as statements",
                "bad.apc:2:5",
            ],
        ),
        (
            "operator type error",
            r#"fn main() {
    print(1 + true);
}
"#,
            &[
                "error: operator `+` expects `i32` operands, found `bool`",
                "bad.apc:2:15",
            ],
        ),
        (
            "comparison type mismatch",
            r#"fn main() {
    print(1 == true);
}
"#,
            &["error: cannot compare `i32` and `bool` with `==`"],
        ),
        (
            "ordering booleans",
            r#"fn main() {
    print(true < false);
}
"#,
            &["error: operator `<` expects `i32` operands, found `bool`"],
        ),
        (
            "constant type mismatch",
            "const LIMIT: i32 = true;\nfn main() {\n}\n",
            &[
                "error: type mismatch: expected `i32`, found `bool`",
                "bad.apc:1:",
            ],
        ),
        (
            "assignment to constant",
            "const X = 1;\nfn main() {\n    X = 2;\n}\n",
            &["error: cannot assign to constant `X`", "bad.apc:3:5"],
        ),
        (
            "function call in constant",
            "fn value() -> i32 {\n    return 1;\n}\nconst X = value();\nfn main() {}\n",
            &[
                "error: function calls are not allowed in constant initializers",
                "bad.apc:4:11",
            ],
        ),
        (
            "constant used before declaration",
            "const A = B;\nconst B = 1;\nfn main() {}\n",
            &["error: unknown name `B`", "bad.apc:1:11"],
        ),
        (
            "duplicate constant",
            "const X = 1;\nconst X = 2;\nfn main() {}\n",
            &["error: constant `X` is already defined"],
        ),
        (
            "malformed hexadecimal literal",
            "fn main() {\n    print(0xg);\n}\n",
            &[
                "error: invalid digit `g` in hexadecimal literal",
                "bad.apc:2:11",
            ],
        ),
        (
            "malformed integer separator",
            "fn main() {\n    print(1__0);\n}\n",
            &[
                "error: `_` must be between digits in an integer literal",
                "bad.apc:2:11",
            ],
        ),
        (
            "unterminated block comment",
            "fn main() {\n    /* never closed\n}\n",
            &["error: unterminated block comment", "bad.apc:2:5"],
        ),
    ];

    for (name, source, needles) in cases {
        let dir = TempDir::new("frontend");
        let path = dir.write("bad.apc", source);
        let output = run_file(&path);
        assert!(
            !output.status.success(),
            "case `{name}` unexpectedly succeeded"
        );
        assert!(output.stdout.is_empty(), "case `{name}` wrote to stdout");
        let stderr = normalize(&String::from_utf8_lossy(&output.stderr));
        assert!(
            !stderr.contains("panicked"),
            "case `{name}` panicked:\n{stderr}"
        );
        for needle in *needles {
            assert!(
                stderr.contains(needle),
                "case `{name}`: missing {needle:?} in:\n{stderr}"
            );
        }
        assert!(
            stderr.contains(" | "),
            "case `{name}` did not show the source line:\n{stderr}"
        );
    }
}

#[test]
fn invalid_function_declarations_are_rejected() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "missing main",
            "fn helper() {}\n",
            "error: program must define `fn main()`",
        ),
        (
            "duplicate function",
            "fn f() {}\nfn f() {}\nfn main() {}\n",
            "error: function `f` is already defined",
        ),
        (
            "main parameters",
            "fn main(x: i32) {}\n",
            "error: `main` must not take parameters",
        ),
        (
            "main return type",
            "fn main() -> i32 { return 1; }\n",
            "error: `main` must not return a value",
        ),
        (
            "duplicate parameter",
            "fn f(x: i32, x: i32) {}\nfn main() {}\n",
            "error: parameter `x` is already defined",
        ),
        (
            "integer literal out of range",
            "fn main() {\n    print(2147483648);\n}\n",
            "error: integer literal `2147483648` is out of range for `i32`",
        ),
        (
            "constant and function share a name",
            "const f = 1;\nfn f() {}\nfn main() {}\n",
            "error: `f` is already defined as a constant",
        ),
        (
            "constant division by zero",
            "const X = 1 / 0;\nfn main() {}\n",
            "error: division by zero in constant expression",
        ),
    ];

    for (name, source, needle) in cases {
        let dir = TempDir::new("declarations");
        let path = dir.write("bad.apc", source);
        let output = run_file(&path);
        assert!(
            !output.status.success(),
            "case `{name}` unexpectedly succeeded"
        );
        let stderr = normalize(&String::from_utf8_lossy(&output.stderr));
        assert!(
            stderr.contains(needle),
            "case `{name}`: missing {needle:?} in:\n{stderr}"
        );
        assert!(
            !stderr.contains("panicked"),
            "case `{name}` panicked:\n{stderr}"
        );
    }
}

#[test]
fn deeply_nested_input_reports_an_error_instead_of_crashing() {
    let dir = TempDir::new("deep");
    let depth = 400;
    let mut source = String::from("fn main() {\n    print(");
    source.push_str(&"(".repeat(depth));
    source.push('1');
    source.push_str(&")".repeat(depth));
    source.push_str(");\n}\n");
    let path = dir.write("deep.apc", &source);
    let output = run_file(&path);
    assert!(!output.status.success());
    let stderr = normalize(&String::from_utf8_lossy(&output.stderr));
    assert!(
        stderr.contains("error: program is nested too deeply"),
        "unexpected stderr:\n{stderr}"
    );
    assert!(!stderr.contains("panicked"));
}
