use aprico::{check_source, compile_to_c};
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE: &str = "Usage:
  aprico run [--emit-c] [--cc <compiler>] <file.apc>
  aprico build [--cc <compiler>] <file.apc> [-o <output>]
  aprico check <file.apc>
  aprico --version
";

fn main() {
    process::exit(real_main());
}

fn real_main() -> i32 {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let Some(command) = args.first() else {
        eprint!("{USAGE}");
        return 2;
    };

    match command.to_string_lossy().as_ref() {
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            0
        }
        "-V" | "--version" => {
            println!("aprico {}", env!("CARGO_PKG_VERSION"));
            0
        }
        "run" => command_run_args(&args[1..]),
        "build" => command_build(&args[1..]),
        "check" => command_check_args(&args[1..]),
        other => {
            eprintln!("error: unknown command `{other}`\n\n{USAGE}");
            2
        }
    }
}

fn command_run_args(args: &[OsString]) -> i32 {
    let mut emit_c = false;
    let mut compiler: Option<OsString> = None;
    let mut file: Option<&Path> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "--emit-c" {
            if emit_c {
                eprintln!("error: `--emit-c` was given more than once\n\n{USAGE}");
                return 2;
            }
            emit_c = true;
            index += 1;
        } else if arg == "--cc" {
            let Some(value) = args.get(index + 1) else {
                eprintln!("error: `--cc` requires a compiler path\n\n{USAGE}");
                return 2;
            };
            if compiler.is_some() {
                eprintln!("error: `--cc` was given more than once\n\n{USAGE}");
                return 2;
            }
            if value.is_empty() {
                eprintln!("error: `--cc` requires a non-empty compiler path\n\n{USAGE}");
                return 2;
            }
            compiler = Some(value.clone());
            index += 2;
        } else if is_option(arg) {
            eprintln!(
                "error: unknown option `{}`\n\n{USAGE}",
                arg.to_string_lossy()
            );
            return 2;
        } else if file.is_none() {
            file = Some(Path::new(arg));
            index += 1;
        } else {
            eprintln!("error: `run` takes exactly one source file\n\n{USAGE}");
            return 2;
        }
    }

    let Some(file) = file else {
        eprintln!("error: `run` takes exactly one source file\n\n{USAGE}");
        return 2;
    };
    command_run(file, emit_c, compiler)
}

fn command_run(file: &Path, emit_c: bool, compiler: Option<OsString>) -> i32 {
    let c_source = match load_and_compile(file) {
        Ok(source) => source,
        Err(code) => return code,
    };
    if emit_c {
        let saved = file.with_extension("c");
        if saved == file {
            eprintln!("error: `--emit-c` would overwrite the source file");
            return 1;
        }
        if let Err(error) = fs::write(&saved, &c_source) {
            eprintln!("error: could not write `{}`: {error}", saved.display());
            return 1;
        }
        println!("saved {}", saved.display());
    }
    let compiler = match find_c_compiler(compiler) {
        Ok(compiler) => compiler,
        Err(message) => {
            eprintln!("error: {message}");
            return 1;
        }
    };
    let temp = match TempDir::create() {
        Ok(temp) => temp,
        Err(error) => {
            eprintln!("error: could not create a temporary directory: {error}");
            return 1;
        }
    };
    let c_path = temp.path.join("program.c");
    let exe_path = temp
        .path
        .join(format!("program{}", env::consts::EXE_SUFFIX));
    if let Err(error) = fs::write(&c_path, c_source) {
        eprintln!("error: could not write generated C: {error}");
        return 1;
    }
    if let Err(message) = compile_with_c(&compiler, &c_path, &exe_path) {
        eprintln!("error: {message}");
        return 1;
    }
    match Command::new(&exe_path).status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            eprintln!("error: could not run the compiled program: {error}");
            1
        }
    }
}

fn command_build(args: &[OsString]) -> i32 {
    let mut file: Option<PathBuf> = None;
    let mut output: Option<PathBuf> = None;
    let mut compiler: Option<OsString> = None;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        if arg == "-o" {
            let Some(value) = args.get(index + 1) else {
                eprintln!("error: `-o` requires an output path\n\n{USAGE}");
                return 2;
            };
            if output.is_some() {
                eprintln!("error: `-o` was given more than once\n\n{USAGE}");
                return 2;
            }
            output = Some(PathBuf::from(value));
            index += 2;
        } else if arg == "--cc" {
            let Some(value) = args.get(index + 1) else {
                eprintln!("error: `--cc` requires a compiler path\n\n{USAGE}");
                return 2;
            };
            if compiler.is_some() {
                eprintln!("error: `--cc` was given more than once\n\n{USAGE}");
                return 2;
            }
            if value.is_empty() {
                eprintln!("error: `--cc` requires a non-empty compiler path\n\n{USAGE}");
                return 2;
            }
            compiler = Some(value.clone());
            index += 2;
        } else if is_option(arg) {
            eprintln!(
                "error: unknown option `{}`\n\n{USAGE}",
                arg.to_string_lossy()
            );
            return 2;
        } else if file.is_none() {
            file = Some(PathBuf::from(arg));
            index += 1;
        } else {
            eprintln!(
                "error: unexpected argument `{}`\n\n{USAGE}",
                arg.to_string_lossy()
            );
            return 2;
        }
    }

    let Some(file) = file else {
        eprintln!("error: `build` needs a source file\n\n{USAGE}");
        return 2;
    };
    let output = match output {
        Some(path) => path,
        None => {
            let stem = file
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| "program".to_string());
            PathBuf::from(format!("{stem}{}", env::consts::EXE_SUFFIX))
        }
    };

    let c_source = match load_and_compile(&file) {
        Ok(source) => source,
        Err(code) => return code,
    };
    let compiler = match find_c_compiler(compiler) {
        Ok(compiler) => compiler,
        Err(message) => {
            eprintln!("error: {message}");
            return 1;
        }
    };
    let temp = match TempDir::create() {
        Ok(temp) => temp,
        Err(error) => {
            eprintln!("error: could not create a temporary directory: {error}");
            return 1;
        }
    };
    let c_path = temp.path.join("program.c");
    if let Err(error) = fs::write(&c_path, c_source) {
        eprintln!("error: could not write generated C: {error}");
        return 1;
    }
    if let Err(message) = compile_with_c(&compiler, &c_path, &output) {
        eprintln!("error: {message}");
        return 1;
    }
    println!("built {}", output.display());
    0
}

fn command_check_args(args: &[OsString]) -> i32 {
    let mut file: Option<&Path> = None;
    for arg in args {
        if is_option(arg) {
            eprintln!(
                "error: unknown option `{}`\n\n{USAGE}",
                arg.to_string_lossy()
            );
            return 2;
        }
        if file.is_some() {
            eprintln!("error: `check` takes exactly one source file\n\n{USAGE}");
            return 2;
        }
        file = Some(Path::new(arg));
    }

    let Some(file) = file else {
        eprintln!("error: `check` needs a source file\n\n{USAGE}");
        return 2;
    };
    let source = match read_source(file) {
        Ok(source) => source,
        Err(code) => return code,
    };
    match check_source(&source) {
        Ok(()) => 0,
        Err(diagnostic) => {
            eprint!(
                "{}",
                diagnostic.render(&file.display().to_string(), &source)
            );
            1
        }
    }
}

fn is_option(arg: &OsStr) -> bool {
    arg.to_string_lossy().starts_with('-')
}

fn read_source(file: &Path) -> Result<String, i32> {
    fs::read_to_string(file).map_err(|error| {
        eprintln!("error: could not read `{}`: {error}", file.display());
        1
    })
}

fn load_and_compile(file: &Path) -> Result<String, i32> {
    let source = read_source(file)?;
    compile_to_c(&source).map_err(|diagnostic| {
        eprint!(
            "{}",
            diagnostic.render(&file.display().to_string(), &source)
        );
        1
    })
}

fn find_c_compiler(explicit: Option<OsString>) -> Result<OsString, String> {
    if let Some(cc) = explicit {
        return Ok(cc);
    }
    if let Some(cc) = env::var_os("CC")
        && !cc.is_empty()
    {
        return Ok(cc);
    }

    let candidates: &[&str] = if cfg!(windows) {
        &["gcc", "clang", "cc"]
    } else {
        &["cc", "gcc", "clang"]
    };
    for candidate in candidates {
        let available = Command::new(candidate)
            .arg("--version")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if available {
            return Ok(OsString::from(candidate));
        }
    }
    Err(
        "could not find a C compiler; use `--cc <compiler>`, install gcc or clang, or set the CC environment variable"
            .to_string(),
    )
}

fn compile_with_c(compiler: &OsStr, c_path: &Path, output: &Path) -> Result<(), String> {
    let result = Command::new(compiler)
        .arg("-std=c11")
        .arg("-O2")
        .arg("-fwrapv")
        .arg("-o")
        .arg(output)
        .arg(c_path)
        .output()
        .map_err(|error| {
            format!(
                "could not run C compiler `{}`: {error}",
                compiler.to_string_lossy()
            )
        })?;
    if result.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&result.stderr);
        Err(format!("C compiler failed:\n{}", stderr.trim_end()))
    }
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn create() -> io::Result<Self> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let base = env::temp_dir();
        let pid = process::id();
        for _ in 0..100 {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let count = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = base.join(format!("aprico-{pid}-{nanos}-{count}"));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not allocate a unique temporary directory",
        ))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
