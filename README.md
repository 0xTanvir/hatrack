# hatrack

`hat` switches a shell between company contexts. A context is one TOML file that names the
directories it applies to, the environment variables to export and the tools to run, such as a
tool that sets your git identity. Tools are separate `hat-<name>` executables that follow a
small JSON contract.

The design is in [docs/spec/context-schema-and-tool-contract.md](docs/spec/context-schema-and-tool-contract.md).

## Status

Early. `hat` can read context files and tell you which context applies, but it cannot change
your shell yet.

| Command | State |
| --- | --- |
| `hat`, `hat why`, `hat ls` (each with `--json`) | Works |
| `hat completions <shell>` | Works |
| `hat doctor` | Checks context files and tool executables; the hook check is missing |
| `hat hook`, `hat wear`, `hat off` | Not implemented; they exit with code 1 |

Running tools and exporting variables wait for the shell hook.

## Try it

You need Rust 1.100.1. With rustup, `rust-toolchain.toml` installs it for you.

```sh
mkdir -p ~/.config/hat/contexts
cat > ~/.config/hat/contexts/acme.toml <<'EOF'
schema = 1

[context]
id = "acme"
name = "Acme Corp"

[match]
paths = ["~/work/acme"]

[env]
AWS_PROFILE = "acme-dev"
EOF

cargo run -- ls
cargo run -- doctor
cd ~/work/acme && cargo run --manifest-path /path/to/hatrack/Cargo.toml -- why
```

## Develop

```sh
cargo build
cargo fmt --all
cargo clippy --all-targets
```

The workspace has one crate, [crates/hat](crates/hat). The root `Cargo.toml` owns dependency
versions and lints.

## License

Apache-2.0. See [LICENSE](LICENSE).
