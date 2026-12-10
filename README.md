# hatrack

`hat` switches a shell between company contexts. A context is one TOML file that names the
directories it applies to, the environment variables to export and the tools to run, such as a
tool that sets your git identity. Tools are separate `hat-<name>` executables that follow a
small JSON contract.

The design is in [docs/spec/context-schema-and-tool-contract.md](docs/spec/context-schema-and-tool-contract.md).

## Status

Early, but usable in zsh: the hook switches contexts as you move between directories, exports
`[env]`, runs `hat-<name>` tools and restores the shell when you leave. Bash and fish are not
supported yet, and there are no tests.

## Try it

You need Rust 1.100.1. With rustup, `rust-toolchain.toml` installs it for you.

```sh
cargo install --path crates/hat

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

echo 'eval "$(hat hook zsh)"' >> ~/.zshrc   # then open a new shell
```

In the new shell:

```sh
cd ~/work/acme     # hat: wearing acme (Acme Corp)
hat why            # the rule that picked acme, and which section set each variable
cd ~               # hat: left acme
hat wear acme      # pin this shell to acme, wherever it is
hat off            # remove the pin
hat doctor         # check context files, tool executables and the hook
```

## Desktop app

Hatrack is a desktop app that shows the contexts on this machine and lets you wear one for the
whole machine: shells with no pin, no `.hat.toml` and no matching directory then use it. It
also has a form that writes a new context file. It runs on macOS; Linux and Windows are
planned.

```sh
cargo run -p hatrack
```

The first build takes a few minutes. See [crates/hatrack](crates/hatrack) for what the app does
and does not do yet.

## Develop

```sh
cargo build
cargo fmt --all
cargo clippy --all-targets
```

The workspace has two crates: [crates/hat](crates/hat), the CLI and its library, and
[crates/hatrack](crates/hatrack), the desktop app. The commands above build the CLI only; add
`-p hatrack` or `--workspace` for the app. The root `Cargo.toml` owns dependency versions and
lints.

## License

Apache-2.0. See [LICENSE](LICENSE).
