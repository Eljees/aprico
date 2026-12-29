use aprico::compile_to_c;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{self, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const USAGE: &str = "Usage:
  aprico run [--emit-c] <file.apc>
  aprico build <file.apc> [-o <output>]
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
        "run" => {
            let (flags, files): (Vec<_>, Vec<_>) =
                args[1..].iter().partition(|arg| *arg == "--emit-c");
            let [file] = files[..] else {
                eprintln!("error: `run` takes exactly one source file\n\n{USAGE}");
                return 2;
            };
            command_run(Path::new(file), !flags.is_empty())
        }
        "build" => command_build(&args[1..]),
        other => {
            eprintln!("error: unknown command `{other}`\n\n{USAGE}");
            2
        }
    }
}

fn command_run(file: &Path, emit_c: bool) -> i32 {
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
    let compiler = match find_c_compiler() {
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
        } else if arg.to_string_lossy().starts_with('-') {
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
    let compiler = match find_c_compiler() {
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

fn load_and_compile(file: &Path) -> Result<String, i32> {
    let source = fs::read_to_string(file).map_err(|error| {
        eprintln!("error: could not read `{}`: {error}", file.display());
        1
    })?;
    compile_to_c(&source).map_err(|diagnostic| {
        eprint!(
            "{}",
            diagnostic.render(&file.display().to_string(), &source)
        );
        1
    })
}

fn find_c_compiler() -> Result<OsString, String> {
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
        "could not find a C compiler; install gcc or clang, or set the CC environment variable"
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
