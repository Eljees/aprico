# Changelog

All notable changes to Aprico are documented in this file.

## [0.3.0] - 2026-12-29

### Added

- `aprico check <file.apc>` to run the lexer, parser, and type checker without invoking a C compiler.
- `--cc <path>` for `aprico run` and `aprico build`, overriding the `CC` environment variable.
- Top-level `const` declarations with optional type annotations, compile-time evaluation, and support for earlier constants, unary operators, and binary operators.
- Hexadecimal (`0xff`) and binary (`0b1010`) integer literals, plus `_` digit separators (`1_000_000`).
- Block comments (`/* ... */`) that may span lines and do not nest.
- Lexer, parser, checker, and codegen tests, golden fixtures for generated C and diagnostics, warning-clean C compilation checks, and deterministic random-input no-panic coverage.
- CI on Linux, macOS, and Windows running formatting, Clippy, and tests.
- A release workflow that builds and attaches binaries when a `v*` tag is pushed.

### Changed

- Generated C avoids unused-parameter and unused-variable warnings and no longer marks user functions `static`.
- CLI option handling reports unknown options and missing or duplicate option values consistently for `run` and `build`.

## [0.2.0] - 2026-12-29

### Added

- `aprico run --emit-c <file.apc>` to save generated C next to the source before running it.

## [0.1.0] - 2026-12-28

### Added

- Initial compiler pipeline from Aprico source through C to a native executable.
- `i32` and `bool` types, functions, `let` and `var` bindings, assignments, `if` / `else`, `while`, and `print`.
- `aprico run`, `aprico build`, diagnostics with source locations, examples, and `//` line comments.
