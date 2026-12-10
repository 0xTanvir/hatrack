# hat

The `hat` binary and the library behind it. See the [repository README](../../README.md) for
what it does and the [spec](../../docs/spec/hat-schema-and-tool-contract.md) for the design.

## Source layout

| File | Holds |
| --- | --- |
| `src/main.rs` | Parses arguments, calls `hat::run` and maps the result to an exit code |
| `src/lib.rs` | `run` and the `ExitStatus` codes |
| `src/args.rs` | clap definitions only |
| `src/commands.rs`, `src/commands/` | One file per subcommand; they only wire the modules below to the printer. `export.rs` is the hidden command the hook calls |
| `src/hats.rs` | Hat file schema, parsing, writing hat files and the resolution order |
| `src/shell.rs` | The hook script, the per-shell state, and the pure `plan` and `render` |
| `src/tools.rs` | Finding and running `hat-<name>`, reading its description, and merging what tools return |
| `src/printer.rs` | Human and `--json` output |

`hats.rs`, `shell.rs` and `tools.rs` do not import clap or each other, so each can become its
own crate later.
