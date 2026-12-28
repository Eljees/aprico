# Ideas for v0.2 and beyond

These are deliberately left out of v0.1.

## Language

- Pointers and explicit `unsafe` blocks for raw memory access.
- Arrays, string variables, and a string type that can be passed around.
- Structs and enums.
- `for` loops and loop `break` / `continue`.
- Logical operators `&&` and `||` with short-circuit evaluation.
- Global constants and variables.
- Type casts between `i32` and `bool`.
- Multiple return values or tuple types.
- Modules and imports.

## Tooling

- Report several diagnostics in one run instead of stopping at the first error.
- `aprico check` to type-check without invoking a C compiler.
- `aprico emit-c` to print the generated C.
- A formatter and a language server.
- Colored diagnostics with labeled spans.
- Better C compiler discovery and a `--cc` flag.

## Runtime and safety

- Checked division and remainder, including `i32::MIN / -1`.
- Optional overflow checks with a clear runtime error.
- Bounds checks once arrays exist.
- A small runtime folder once there is runtime code to share.

## Long term

- Inline assembly.
- Self-hosting the compiler in Aprico.
