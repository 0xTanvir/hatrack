# hatrack

The desktop app for `hat`. One window shows the contexts on this machine, lets you wear one for
the whole machine and makes new ones.

```sh
cargo run -p hatrack
```

## What it does

- **Sidebar.** Every context with its color and Cmd-1 to Cmd-9 key, every `hat-<name>`
  executable on `PATH` with its version, and a card with what `hat doctor` can check without a
  shell: context files that do not parse and tools that are missing.
- **A context's page.** Its file, what it matches, a card per `[tools.<name>]` section with its
  settings and whether the tool is installed, and the variables its `[env]` section sets. A
  context without tools says how to add one.
- **Wear and Take off.** Wearing makes a context the focus context: every shell that has no
  pin, no `.hat.toml` and no matching directory uses it from its next prompt. The app writes
  the id to `~/.local/state/hat/focus`; the shell hook reads it.
- **The "No context" page.** Shown when nothing is selected, with a card per context to wear.
- **Edit TOML** hands the context file to your editor.
- **New context.** A form for a new context file, opened from the sidebar or with Cmd-N. See
  below.

The app re-reads everything when its window becomes active, and on Cmd-R.

## New context

The form asks for what `hat` itself knows about a context, and shows the file it will write as
you type:

| Field | Goes to | Notes |
| --- | --- | --- |
| Name | `[context].name` | |
| ID | `[context].id` and the file name | Follows the name until you edit it. |
| Color | `~/.local/state/hat/colors.json` | The app's own file. Context files have no `color` key. |
| Match | `[match].paths` | Type a path or pick a folder. Empty rows are left out. |
| Environment | `[env]` | Empty rows are left out. |

It has no tool settings. A `[tools.<name>]` section belongs to the tool that reads it, so it is
added to the file once the context exists, with Edit TOML on the context's page.

The form refuses what `hat` would refuse, and says so next to the field:

- an id that is not `a-z`, `0-9` and `-`, or that already has a file
- a path that is not absolute and does not start with `~`
- a path another context already has, which `hat` could not decide between
- a variable name that is not valid, is set twice, or starts with `HAT_` or `__HAT_`

A path inside another context's path is allowed, with a note that the longer path wins. Before
saving, the text is read by the parser that reads context files, and a file that exists is
never replaced.

| Key | Does |
| --- | --- |
| Tab, Shift-Tab | Next field, previous field |
| Enter | Create |
| Cmd-Enter | Create and wear |
| Escape | Cancel |

**Create** shows the new context's page. **Create and wear** also makes it the focus context.

## What it does not do yet

- **No menu bar switcher.** It is in the design.
- **No editing in the app.** A context that exists is changed in its file. That includes its
  tools, its color and deleting it.
- **No "Copy from" in the form.** The design starts a new context from an existing one; the
  form starts blank.
- **No live tool state.** A tool card shows the settings from the context file. What a tool did
  when a shell activated it, and the variables it set there, are known only to that shell.
- **A context made outside the app gets its color from its id.** Only the form sets a color.
- **The text fields are the app's own.** gpui has none. They have the usual macOS keys for
  moving, selecting, deleting and the clipboard. They have no undo and no right-click menu,
  and typing with an input method, as for Japanese, is written but not tried.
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
| `src/model.rs` | Reads contexts through the `hat` library into plain data, checks the form, and writes the focus, a new context and its color; no gpui |
| `src/view.rs` | The window's view and its `render` |
| `src/new_context.rs` | The "New context" form |
| `src/text_input.rs` | A one-line text field |
| `src/theme.rs` | The colors |

The form's file is written by `hat::context::Draft` and `hat::context::create` in the `hat`
library, next to the parser, so a later `hat new` command can use the same code.

A tool's settings are shown as flat `key = value` rows, whatever the tool. That is how the app
covers every `hat-<name>` without knowing any of them.
