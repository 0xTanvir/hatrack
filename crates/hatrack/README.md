# hatrack

The desktop app for `hat`. One window shows the contexts on this machine and lets you wear one
for the whole machine.

```sh
cargo run -p hatrack
```

## What it does

- **Sidebar.** Every context with its color and Cmd-1 to Cmd-9 key, every `hat-<name>`
  executable on `PATH` with its version, and a card with what `hat doctor` can check without a
  shell: context files that do not parse and tools that are missing.
- **A context's page.** Its file, what it matches, a card per `[tools.<name>]` section with its
  settings and whether the tool is installed, and the variables its `[env]` section sets.
- **Wear and Take off.** Wearing makes a context the focus context: every shell that has no
  pin, no `.hat.toml` and no matching directory uses it from its next prompt. The app writes
  the id to `~/.local/state/hat/focus`; the shell hook reads it.
- **The "No context" page.** Shown when nothing is selected, with a card per context to wear.
- **Edit TOML** hands the context file to your editor.

The app re-reads everything when its window becomes active, and on Cmd-R.

## What it does not do yet

- **No menu bar switcher and no "New context" form.** Both are in the design.
- **No live tool state.** A tool card shows the settings from the context file. What a tool did
  when a shell activated it, and the variables it set there, are known only to that shell.
- **A context's color comes from its id.** Context files have no `color` key.
- **It is not packaged.** There is no `.app` bundle or icon, so it starts from `cargo run`.
- **Started from Finder it would see a shorter `PATH`** than your shell has, and report tools
  as missing. Started from a terminal it sees the same `PATH` as `hat`.
- **macOS only, dark only.** The title bar, key bindings and monospace font are macOS choices.

## How it is built

The app uses [gpui](https://github.com/zed-industries/gpui), the UI framework of the Zed editor.
It is a git dependency pinned to the release tag `v0.3.0` in the root `Cargo.toml`. crates.io
has the `gpui` crate but not `gpui_platform`, the crate that opens windows, and the two must
come from the same source. gpui is not at 1.0 yet, so moving to a newer tag can need code
changes.

Two `gpui_platform` features matter:

- `font-kit` is the text system on macOS. Without it the app builds, runs and draws no text.
- `runtime_shaders` compiles the Metal shaders when the app starts. Without it the build needs
  the `metal` compiler from a full Xcode install; the Command Line Tools do not include it.

| File | Holds |
| --- | --- |
| `src/main.rs` | Starts the app: menu, key bindings and the window |
| `src/model.rs` | Reads contexts through the `hat` library into plain data, and writes the focus; no gpui |
| `src/view.rs` | The window's view and its `render` |
| `src/theme.rs` | The colors |

A tool's settings are shown as flat `key = value` rows, whatever the tool. That is how the app
covers every `hat-<name>` without knowing any of them.
