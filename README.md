# hatrack

`hat` switches a shell between hats, one for each company or client you work for. A hat is one
TOML file that names the directories it applies to, the environment variables to export and the
tools to run, such as a tool that sets your git identity. Tools are separate `hat-<name>`
executables that follow a small JSON contract.

The design is in [docs/spec/hat-schema-and-tool-contract.md](docs/spec/hat-schema-and-tool-contract.md).

## Status

Early, but usable in zsh: the hook switches hats as you move between directories, exports
`[env]`, runs `hat-<name>` tools and restores the shell when you leave. Bash and fish are not
supported yet, and there are no tests.

## Try it

You need Rust 1.100.1. With rustup, `rust-toolchain.toml` installs it for you.

```sh
cargo install --path crates/hat

hat new acme --name "Acme Corp" --path ~/work/acme --env AWS_PROFILE=acme-dev

echo 'eval "$(hat hook zsh)"' >> ~/.zshrc   # then open a new shell
```

`hat new` writes `~/.config/hat/hats/acme.toml`. The file is the hat, and you can edit it by
hand:

```toml
schema = 1

[hat]
id = "acme"
name = "Acme Corp"

[match]
paths = ["~/work/acme"]

[env]
AWS_PROFILE = "acme-dev"
```

A tool does one more thing while a hat is worn. With [hat-git](https://github.com/0xTanvir/hat-git)
on `PATH`, this gives `acme` its own git identity:

```sh
hat tool add acme git user_email=you@acme.com ssh_key=~/.ssh/acme_ed25519
```

`hat tool add` appends a `[tools.git]` section to `acme.toml` and leaves the rest of the file as
it was. `hat tool set` changes a section, `hat tool rm` removes one, and `hat tool ls` lists the
tools on `PATH` and the hats that use them.

In the new shell:

```sh
cd ~/work/acme     # hat: wearing acme (Acme Corp)
hat why            # the rule that picked acme, and which section set each variable
cd ~               # hat: took off acme
hat wear acme      # pin this shell to acme, wherever it is
hat off            # remove the pin
hat doctor         # check hat files, tool executables and the hook
hat rm acme        # delete acme.toml after asking; --purge also deletes its state
```

## Desktop app

Hatrack is a desktop app that shows the hats on this machine and lets you wear one for the
whole machine: shells with no pin, no `.hat.toml` and no matching directory then wear it. It
also makes new hats with a form and removes hats. It runs on macOS; Linux and Windows are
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
