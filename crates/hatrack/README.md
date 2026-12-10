# hatrack

The desktop app for `hat`. One window shows the hats on this machine, lets you wear one for the
whole machine, makes new ones and removes them.

```sh
cargo run -p hatrack
```

## What it does

- **Sidebar.** Every hat with its color and Cmd-1 to Cmd-9 key, every `hat-<name>`
  executable on `PATH` with its version, and a card with what `hat doctor` can check without a
  shell: hat files that do not parse and tools that are missing.
- **A hat's page.** Its file, what it matches, a card per `[tools.<name>]` section with its
  settings and whether the tool is installed, and the variables its `[env]` section sets. A
  hat without tools says how to add one.
- **Wear and Take off.** Wearing a hat here wears it for the whole machine: every shell that
  has no pin, no `.hat.toml` and no matching directory wears it from its next prompt. The app
  writes the id to `~/.local/state/hat/focus`, and the shell hook reads it there.
- **The "No hat" page.** Shown when nothing is selected, with a card per hat to wear.
- **Edit TOML** hands the hat's file to your editor.
- **New hat.** A form for a new hat, opened from the sidebar or with Cmd-N. See below.
- **Remove.** Deletes a hat after asking, from its page or with Cmd-Delete. See below.

The app re-reads everything when its window becomes active, and on Cmd-R.

## New hat

The form asks for what `hat` itself knows about a hat, and shows the file it will write as you
type:

| Field | Goes to | Notes |
| --- | --- | --- |
| Name | `[hat].name` | |
| ID | `[hat].id` and the file name | Follows the name until you edit it. |
| Color | `~/.local/state/hat/colors.json` | The app's own file. Hat files have no `color` key. |
| Match | `[match].paths` | Type a path or pick a folder. Empty rows are left out. |
| Environment | `[env]` | Empty rows are left out. |

It has no tool settings. A `[tools.<name>]` section belongs to the tool that reads it, so it is
added to the file once the hat exists, with Edit TOML on the hat's page.

The form refuses what `hat` would refuse, and says so next to the field:

- an id that is not `a-z`, `0-9` and `-`, or that already has a file
- a path that is not absolute and does not start with `~`
- a path another hat already has, which `hat` could not decide between
- a variable name that is not valid, is set twice, or starts with `HAT_` or `__HAT_`

A path inside another hat's path is allowed, with a note that the longer path wins. Before
saving, the text is read by the parser that reads hat files, and a file that exists is never
replaced.

| Key | Does |
| --- | --- |
| Tab, Shift-Tab | Next field, previous field |
| Enter | Create |
| Cmd-Enter | Create and wear |
| Escape | Cancel |

**Create** shows the new hat's page. **Create and wear** also wears it for the whole machine.

From a terminal, `hat new <id> --name … --path … --env NAME=VALUE` makes the same file with the
same checks. It sets no color: the hat gets one from its id, as a hand-written one does.

## Remove a hat

**Remove…** on a hat's page, Cmd-Delete, or Hatrack › Remove Hat… asks first, in a dialog that
lists each path and whether it is deleted or kept. It removes the hat the way `hat rm` does,
through the same code in the `hat` library:

- The hat file is deleted.
- The state folder, `~/.local/state/hat/hats/<id>`, is kept unless **Also delete the state
  folder** is ticked. Tools keep files there, such as a login, and a new hat with the same id
  picks them up. The box is only there when the folder exists.
- A hat worn for the whole machine is taken off.
- The color the app kept for the hat is forgotten.

Shells that wear the hat take it off at their next prompt. A pin or a `.hat.toml` that names it
fails until it is changed; the dialog says so.

| Key | Does |
| --- | --- |
| Enter | Remove |
| Escape | Cancel |

The hat below the removed one is shown next, or the one above when it was the last. If part of
the removal fails, such as a state folder that cannot be deleted, the doctor card says what.

## What it does not do yet

- **No menu bar switcher.** It is in the design.
- **No editing in the app.** A hat that exists is changed in its file. That includes its
  tools and its color.
- **A hat file that does not parse cannot be removed here.** It is not in the list, only in
  the doctor card. `hat rm <id>` removes it.
- **No "Copy from" in the form.** The design starts a new hat from an existing one; the form
  starts blank.
- **No live tool state.** A tool card shows the settings from the hat's file. What a tool did
  when a shell activated it, and the variables it set there, are known only to that shell.
- **A hat made outside the app gets its color from its id.** Only the form sets a color.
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
| `src/model.rs` | Reads hats through the `hat` library into plain data, checks the form, writes the focus, a new hat and its color, and removes a hat; no gpui |
| `src/view.rs` | The window's view and its `render` |
| `src/new_hat.rs` | The "New hat" form |
| `src/remove_hat.rs` | The "Remove hat" dialog |
| `src/text_input.rs` | A one-line text field |
| `src/theme.rs` | The colors |

The form's file is written by `hat::hats::Draft` and `hat::hats::create` in the `hat`
library, next to the parser, and `hat new` writes through the same two. The form's path notes
come from `hat::hats::overlaps`, which `hat new` uses too, and `create` refuses a path another
hat has whatever the form said, in case a hat was made meanwhile. Removing goes through
`hat::hats::Removal`, which `hat rm` uses too.

A tool's settings are shown as flat `key = value` rows, whatever the tool. That is how the app
covers every `hat-<name>` without knowing any of them.
