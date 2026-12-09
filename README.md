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
