# Hatrack: Hat Schema and Tool Contract (Draft v0.3)

Dec 10, 2026 · @0xTanvir

## Overview

This spec describes the first build of `hat`: one binary that switches a shell between hats, one for each company or client, plus a small contract that lets separate tools react to the switch. Everything larger is listed under Deferred until needed. The repository is `hatrack`; the binary is `hat`.

Design principles:

- **The hat is the only shared concept.** Tools know nothing about each other, only about the hat they are asked to apply.
- **Tools are standalone executables.** Each can be written in any language, live in its own repository and work without `hat` installed.
- **`hat` holds no tool logic.** It resolves the hat, runs the tools that hat names and merges what they return.
- **Tools return environment changes; only `hat` touches the shell.** That is what makes taking a hat off clean.
- **Config is declarative.** Hat files are TOML and can live in a git repo.
- **Structure is added when a real need forces it.** The Deferred section records what was left out and what would bring it back.

## Concepts

| Term | Meaning |
| --- | --- |
| Hat | A named working environment, usually one company or client, as in wearing a different hat for each job. Defined by one TOML file. |
| `hat` | The core binary and CLI. Resolves which hat applies, runs tools, and merges their results. |
| Tool | An executable named `hat-<name>` that applies one concern, such as git identity, for a hat. |
| Hook | A shell function installed by `hat hook`. It lets `hat` change the current shell's environment. |

Each shell wears at most one hat. Two shells can wear two hats at once.

## Hat schema

One file per hat, at `~/.config/hat/hats/<id>.toml`. `hat` owns every section except `[tools.*]`, which it passes to the named tool unread.

```toml
schema = 1

[hat]
id = "acme"                 # [a-z0-9-], unique; used in paths
name = "Acme Corp"

[match]
# Directories that auto-select this hat. Longest prefix wins.
paths = ["~/work/acme"]

[env]
# Plain variables exported into the shell.
AWS_PROFILE = "acme-dev"
KUBECONFIG = "~/.kube/acme.yaml"
CLAUDE_CONFIG_DIR = "{state_dir}/claude"

[tools.git]
user_name = "Your Name"
user_email = "you@acme.com"
ssh_key = "~/.ssh/acme_ed25519"
```

| Section | Rules |
| --- | --- |
| `schema` | Required integer. `hat` refuses versions it does not know. |
| `[hat]` | `id` and `name` required. |
| `[match]` | `paths` are absolute or `~`-relative. Overlap between hats is resolved by longest prefix. |
| `[env]` | String values. Supports `~` and the placeholder `{state_dir}`. |
| `[tools.<name>]` | Opaque to `hat`. Passed as is to the executable `hat-<name>`. |

Unknown top-level keys are an error, so typos fail loudly. A `[tools.<name>]` section with no `hat-<name>` on `PATH` is a warning, so one set of hat files works across machines.

Hat files hold no secret values in this version. Tokens stay where they already live, such as a per-hat config directory under `{state_dir}`.

## File layout and resolution

Config can live in git; state stays local.

```
~/.config/hat/
  hats/
    acme.toml
    globex.toml
~/.local/state/hat/
  hats/acme/               # {state_dir}: per-hat files, such as isolated config dirs
  focus                    # the id of the focus hat, when one is worn
  colors.json              # the Hatrack app's own file: the color picked for each hat
```

A shell's hat is the first match in this order:

1. `HAT_PIN` in the environment, set by `hat wear <id>`, which pins that shell.
2. A `.hat.toml` file in the current directory or an ancestor, containing only `hat = "<id>"`.
3. The longest `[match].paths` prefix of the current directory.
4. The focus hat: the one hat worn for the whole machine, set in the Hatrack app and stored in `~/.local/state/hat/focus`.
5. No hat; the hook restores the original environment.

The focus is ambient, so it ranks below everything a shell or a directory says about itself. A focus that names a hat that no longer exists is ignored.

The hook resolves the hat on every prompt, which is only a path comparison. Tools run only when the resolved hat changes.

## Command line

`hat` with no arguments prints the current hat; every action is a subcommand.

| Command | What it does |
| --- | --- |
| `hat` | Shows the current hat and, in one line, why it applies. |
| `hat wear <id>` | Pins a hat to this shell. |
| `hat off` | Removes the pin. The shell returns to directory-based resolution. |
| `hat why` | Explains which resolution rule picked the hat and which tool set each variable. |
| `hat ls` | Lists hats and marks the current one. |
| `hat new <id>` | Writes a new hat file from `--name`, `--path` and `--env`, after the checks below. `--dry-run` prints it instead. |
| `hat rm <id>` | Deletes the hat's file after asking. `--purge` also deletes its `{state_dir}`; `--yes` skips the question. |
| `hat doctor` | Checks that the hook is installed, hat files parse, and each `[tools.*]` section has its executable. |
| `hat hook <shell>` | Prints the shell integration, loaded with `eval "$(hat hook zsh)"`. |
| `hat completions <shell>` | Prints a completion script. |

Rules:

- **`hat wear` and `hat off` work through the hook.** A child process cannot change its parent shell's environment, so the hook defines a `hat` shell function that evaluates what the binary prints. Without the hook, both commands print how to install it.
- **`hat`, `hat why` and `hat ls` take `--json`.** Scripts and any later GUI parse that output, never the human-readable one.
- **Exit codes are stable.** 0 is success, 1 is failure and 2 is a usage error.
- **`hat new` refuses what would not work.** An id that is taken or not `a-z`, `0-9` and `-`; a path another hat already has, which resolution could not decide between; a variable name the hook would refuse. A path inside or around another hat's path is allowed, with a note on which one wins. It never replaces a file, and sets no tools: a `[tools.<name>]` section is added to the file afterwards. The Hatrack form applies the same checks, through the same code.
- **`hat new` writes paths the way a file keeps them.** A relative `--path` is taken from the current directory, and one in the home directory is written with `~`, so the file works for the same layout on another machine.
- **`hat rm` keeps `{state_dir}` unless given `--purge`.** Tools keep files there, such as a login, and a hat made again with the same id picks them up. `--purge` also works once the file is gone. Removing the focus hat clears the focus. Shells that wear the hat take it off at their next prompt; a pin or `.hat.toml` that names it fails until it is changed. The Hatrack app removes a hat the same way.
- **`hat rm` asks only on a terminal.** Without one, it refuses unless given `--yes`, so a script never deletes a hat by accident and never hangs on a question.

## Shell hook

`hat hook zsh` prints a `hat` shell function and a hook function. Both evaluate what one hidden command prints: `hat export <shell> [wear <id> | off]`. The hook function runs it with no action before every prompt and after every `cd`; the `hat` function runs it for `wear` and `off` and passes every other subcommand to the binary.

Everything `hat` remembers about a shell is in that shell's environment, in `__HAT_STATE`, as JSON:

```json
{
  "v": 1,
  "hat": {"id": "acme", "fingerprint": "f590abcb7317d6ca"},
  "tools": [{"name": "git", "input": {"version": 1, "hat": {"id": "acme", "name": "Acme Corp"}, "config": {}, "state_dir": "…", "cwd": "…"}}],
  "vars": {
    "AWS_PROFILE": {"by": "env", "set": "acme-dev", "prev": null},
    "GIT_CONFIG_GLOBAL": {"by": "tools.git", "set": "/…/gitconfig", "prev": "/old/value"}
  }
}
```

| Field | Meaning |
| --- | --- |
| `hat` | The hat this shell wears and a hash of its file when it was applied. Absent when there is no hat. |
| `error` | Why applying `hat` failed. When present, nothing from the hat is applied. |
| `reported` | A hash of the problems the hook last printed. |
| `tools` | The tools that were activated, with the input each got, so `deactivate` gets the same JSON. |
| `vars` | Every variable `hat` changed. `by` is the hat file section that asked, `set` is the value `hat` wrote and `prev` is the value before. `null` means unset. |

Rules:

- **Stdout of `hat export` is only shell code.** Messages go to stderr, including clap's help. The code is written once, at the end, so a failure before that leaves the shell as it was.
- **The prompt hook is lazy.** If the resolved hat and its fingerprint match the state, it prints nothing and runs no tools.
- **`hat wear` and `hat off` always re-apply.** That is how to retry a hat after fixing a tool.
- **Taking a hat off restores `prev` only where the variable still equals `set`.** A variable changed by hand is left alone, with a warning.
- **Switching hats is one diff.** A variable both hats set keeps the `prev` from before either.
- **The shell follows the hat files.** A hat that cannot be applied, an unknown pin and an unknown `.hat.toml` id all leave the shell with no hat variables and a message.
- **Problems are reported once.** The hook prints an invalid hat file or a failed resolution when it first sees it, and again only if it changes. One invalid file does not stop the others from working.
- **`[env]` and tools merge as equals.** Two sources may ask for the same value. Different values fail the hat, and the tools already activated are deactivated.
- **`hat` does all quoting.** Variable names from `[env]` and from tools are validated, and names starting with `HAT_` or `__HAT_` are refused.
- **A missing or failing tool is skipped with a warning.** The rest of the hat is applied.
- **The pin stays in `HAT_PIN`,** apart from the state.

## Tool contract

A tool is any executable named `hat-<name>` on `PATH`. `hat` runs it only when the hat being applied has a `[tools.<name>]` section. There is no manifest, no registration and no long-lived process.

| Call | When | Input and output |
| --- | --- | --- |
| `hat-<name> activate` | A hat with that section is applied. | JSON on stdin; an environment delta as JSON on stdout. |
| `hat-<name> deactivate` | The shell takes that hat off. | The same JSON on stdin; no output required. |

Input on stdin:

```json
{
  "version": 1,
  "hat": {"id": "acme", "name": "Acme Corp"},
  "config": {
    "user_name": "Your Name",
    "user_email": "you@acme.com",
    "ssh_key": "/home/you/.ssh/acme_ed25519"
  },
  "state_dir": "/home/you/.local/state/hat/hats/acme",
  "cwd": "/home/you/work/acme/api"
}
```

Output on stdout from `activate`:

```json
{
  "env": {
    "set": {"GIT_CONFIG_GLOBAL": "/home/you/.local/state/hat/hats/acme/gitconfig"},
    "unset": []
  },
  "summary": "git identity you@acme.com"
}
```

Rules:

- **Return environment changes, never apply them.** `hat` exports them through the hook and reverts them when the shell takes the hat off.
- **Exit 0 means success.** On any other exit code `hat` shows the tool's stderr, applies the remaining tools and reports which one failed.
- **Activation is idempotent.** Activating the same hat twice leaves the same state.
- **`deactivate` undoes side effects only.** A tool with none, such as one that only sets variables, can do nothing and exit 0.
- **Paths in `config` arrive expanded.** `hat` resolves `~` and `{state_dir}` first.
- **Unknown fields are ignored on both sides.** `version` changes only for a breaking change.
- **Tools run in the order their sections appear** in the hat file, each with a 5-second limit.
- **Conflicts fail loudly.** If two tools set the same variable to different values, `hat` stops and names both.
- **Every other subcommand belongs to the tool.** `hat-git check-remote` is run directly, not through `hat`.

## Example: hat-git

`hat-git` lives in its own repository and never edits `~/.gitconfig`. It writes a per-hat git config file and tells `hat` to point git at it.

1. You run `hat wear acme`, or `cd` into `~/work/acme`.
2. `hat` finds `[tools.git]` in `acme.toml` and runs `hat-git activate` with that section as `config`.
3. `hat-git` writes `{state_dir}/gitconfig` with `user.name`, `user.email` and `core.sshCommand` for the Acme key. The file starts by including your normal `~/.gitconfig`, so aliases and other settings still apply.
4. `hat-git` prints an environment delta that sets `GIT_CONFIG_GLOBAL` to that file.
5. `hat` exports the variable through the hook. Every git command in that shell now uses the Acme identity.
6. On `hat off`, or a switch to another hat, `hat` unsets the variable. `hat-git deactivate` has nothing to undo.

Without `hat`, the same binary still works: pipe it the JSON by hand, or use its own subcommands.

## Security model

Tools run as trusted code with your full privileges; the contract is an agreement, not a sandbox.

- **Only tools you named are run.** `hat` executes `hat-<name>` only when a hat file you wrote has a `[tools.<name>]` section.
- **Repository files are untrusted.** A `.hat.toml` in a cloned repo may only name an existing hat id. It cannot define variables, commands or tools.
- **Hat files hold no secrets.** That keeps them safe to commit and share between machines.
- **Isolation is by environment and config directory.** A process that ignores those variables can still read another hat's files. Strict separation needs a container, VM or separate OS user.

## Repository layout

The `hatrack` repository is a Cargo workspace. `crates/hat` is the CLI and its library; it keeps ruff's conventions for a CLI crate and leaves the multi-crate split for later. `crates/hatrack` is the desktop app, built with gpui on top of that library.

```
hatrack/
  crates/
    hat/
      resources/test/fixtures/ # sample hat files and fake tools for tests
      src/
        commands/              # one file per subcommand
          wear.rs
          off.rs
          why.rs
          ls.rs
          doctor.rs
          hook.rs
        args.rs                # clap definitions only
        commands.rs            # declares the commands/ submodules
        hats.rs                # schema types, parsing, resolution order
        lib.rs                 # pub fn run(args) -> Result<ExitStatus>
        main.rs                # parse args, call hat::run, map to an exit code
        printer.rs             # human and --json output
        shell.rs               # hook scripts and export rendering per shell
        tools.rs               # finds and runs hat-<name>, merges env deltas
      tests/
        cli/                   # one test binary, split into modules
          snapshots/
          main.rs
          wear.rs
          why.rs
      Cargo.toml
      README.md
  docs/spec/                   # this document, versioned with the code
  Cargo.toml                   # [workspace] members = ["crates/*"]
  rust-toolchain.toml          # pinned toolchain
  rustfmt.toml
```

Rules:

- **`main.rs` stays thin.** It parses arguments, calls `hat::run` and maps the result to an exit code, so integration tests call the library directly.
- **One concept per file.** Arguments go in `args.rs` and each subcommand in `commands/<name>.rs`.
- **Command modules only wire things together.** Logic lives in `hats.rs`, `shell.rs` and `tools.rs`, and none of those imports clap.
- **Those three modules are future crates.** Keeping them independent of each other's internals makes the later move to `hat_hats`, `hat_shell` and `hat_runner` mechanical.
- **Modules use `foo.rs` plus `foo/`, not `foo/mod.rs`.**
- **The workspace owns shared settings.** Dependency versions and lints live in the root `Cargo.toml` even with one crate.
- **Tests follow one pattern.** Unit tests sit at the bottom of the file they test, insta snapshots sit next to the file that makes them, fixtures go in `resources/test/fixtures/`, and CLI tests form one binary.
- **Tools live in their own repositories,** in whatever language suits them.

## Deferred until needed

Each item was in the earlier draft and is left out of the first build. The right column says what would bring it back.

| Deferred | Add it when |
| --- | --- |
| Split into `hat_*` crates | A second binary needs one of the modules, or compile times hurt. |
| `hat_protocol` crate and a JSON Schema for the contract | A second Rust tool wants to share the input and output types. |
| JSON-RPC with long-lived tool processes | A tool needs progress reporting, status polling or to call back into `hat`. |
| Tool manifest, `hat tool add`, binary hash pinning | People other than you install tools. |
| A `hat focus` command, and tools that act on the focus hat alone | The timer or Docker tool needs one machine-wide hat while shells differ. |
| Secret references such as keychain and 1Password | A hat needs a token that cannot live in a per-hat config directory. |
| `extends` between hat files | Two hats share enough settings that copying hurts. |
| Tool ordering, required tools, a degraded exit code | Two tools depend on each other. |
| Per-tool `status` and `doctor` | A prompt segment or GUI wants to show tool state. |
| `hat exec`, `hat edit`, `hat migrate` | Scripts need one-off runs, or `schema = 2` exists. |
| Cache of the merged environment | Measured prompt delay from the hook exceeds 10 ms. |
| TUI, MCP server, Windows support | The CLI is in daily use. |
