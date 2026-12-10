# hat

The `hat` binary and the library behind it. See the [repository README](../../README.md) for
what it does and the [spec](../../docs/spec/context-schema-and-tool-contract.md) for the design.

What `hat` prints calls a context a hat. The code, the context files, `--json` output and the
tool contract keep the word context, so `context.rs` is where hats are read and resolved.

## Source layout

| File | Holds |
| --- | --- |
| `src/main.rs` | Parses arguments, calls `hat::run` and maps the result to an exit code |
| `src/lib.rs` | `run` and the `ExitStatus` codes |
| `src/args.rs` | clap definitions only |
| `src/commands.rs`, `src/commands/` | One file per subcommand; they only wire the modules below to the printer. `export.rs` is the hidden command the hook calls |
| `src/context.rs` | Context file schema, parsing and the resolution order |
| `src/shell.rs` | The hook script, the per-shell state, and the pure `plan` and `render` |
| `src/tools.rs` | Finding and running `hat-<name>`, and merging what tools return |
| `src/printer.rs` | Human and `--json` output |

`context.rs`, `shell.rs` and `tools.rs` do not import clap or each other, so each can become its
own crate later.
