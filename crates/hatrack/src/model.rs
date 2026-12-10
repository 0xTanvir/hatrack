//! What the app shows, as plain data, and what it can change: the focus hat, a new hat
//! file, the color of a hat, and removing a hat.
//!
//! This module reads and writes through the `hat` library and knows nothing about gpui, so the
//! views only lay out values that are already strings.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use hat::hats::{self, Dirs, Draft, Hat};
use hat::shell::{self, Assignment};
use hat::tools;

/// The colors hats are told apart by. A hat file has no color key: the app keeps the
/// color picked for a hat in its own file, and a hat without one gets a color from
/// its id.
pub const PALETTE: [u32; 8] = [
    0x00FF_7A59,
    0x005B_9BF0,
    0x00C0_84FC,
    0x004C_C38A,
    0x00E8_B339,
    0x00F4_72B6,
    0x002D_D4BF,
    0x00A3_E635,
];

/// Every hat on this machine and the state around them.
#[derive(Debug, Clone, Default)]
pub struct Rack {
    pub hats: Vec<HatCard>,
    /// The id of the focus hat: the one worn for the whole machine.
    pub worn: Option<String>,
    /// Every `hat-<name>` executable on `PATH`.
    pub installed: Vec<InstalledTool>,
    /// Problems for the doctor card, one short line each.
    pub warnings: Vec<String>,
    /// Where hat files live, with `~` for the home directory.
    pub hats_dir: String,
}

impl Rack {
    /// The first palette color no hat has, for a new hat to start with.
    pub fn free_color(&self) -> u32 {
        PALETTE
            .into_iter()
            .find(|color| self.hats.iter().all(|hat| hat.color != *color))
            .unwrap_or(PALETTE[0])
    }
}

#[derive(Debug, Clone)]
pub struct HatCard {
    pub id: String,
    pub name: String,
    /// `0xRRGGBB`.
    pub color: u32,
    /// The real path, for opening the file.
    pub file: PathBuf,
    /// `<id>.toml`.
    pub file_name: String,
    /// The first characters of the file's fingerprint.
    pub fingerprint: String,
    /// `[match].paths` for showing, with `~`.
    pub paths: Vec<String>,
    /// The same paths in full, for comparing.
    pub match_paths: Vec<PathBuf>,
    pub env: Vec<(String, String)>,
    pub tools: Vec<ToolCard>,
}

/// One `[tools.<name>]` section.
#[derive(Debug, Clone)]
pub struct ToolCard {
    pub name: String,
    /// `hat-<name>`.
    pub executable: String,
    /// Where the executable was found on `PATH`, with `~`.
    pub location: Option<String>,
    /// The section's settings, flattened to `key = value` rows. The app does not know what any
    /// tool's settings mean, so it shows them all the same way.
    pub settings: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct InstalledTool {
    pub executable: String,
    pub version: Option<String>,
}

/// Reads everything. It does not fail: an error becomes a warning to show.
pub fn load() -> Rack {
    let dirs = match Dirs::from_env() {
        Ok(dirs) => dirs,
        Err(err) => {
            return Rack {
                warnings: vec![format!("{err:#}")],
                ..Rack::default()
            };
        }
    };
    let hats_dir = shorten(&dirs.hats_dir(), &dirs.home);

    let loaded = match hats::load_all(&dirs) {
        Ok(loaded) => loaded,
        Err(err) => {
            return Rack {
                warnings: vec![format!("{err:#}")],
                hats_dir,
                ..Rack::default()
            };
        }
    };

    // Picked colors are counted as taken first, so a hat without one does not get the
    // color another hat was given by hand.
    let picked = read_colors(&dirs);
    let mut taken: Vec<u32> = loaded
        .hats
        .iter()
        .filter_map(|hat| picked.get(&hat.id).copied())
        .collect();
    let mut hats: Vec<HatCard> = Vec::with_capacity(loaded.hats.len());
    for hat in &loaded.hats {
        let color = picked.get(&hat.id).copied().unwrap_or_else(|| {
            let color = color_for(&hat.id, &taken);
            taken.push(color);
            color
        });
        hats.push(card(hat, color, &dirs.home));
    }

    // An error is several lines with a TOML excerpt; the card has room for the first.
    let mut warnings: Vec<String> = loaded
        .errors
        .iter()
        .map(|err| {
            shorten_text(
                format!("{err:#}").lines().next().unwrap_or_default(),
                &dirs.home,
            )
        })
        .collect();
    for hat in &hats {
        for tool in hat.tools.iter().filter(|tool| tool.location.is_none()) {
            warnings.push(format!(
                "{} is not on PATH, for {}",
                tool.executable, hat.name
            ));
        }
    }

    // Only a tool that some hat names is run, even for its version. That is the rule the
    // CLI follows: a hat file you wrote is what makes `hat-<name>` trusted.
    let named: BTreeSet<&str> = loaded
        .hats
        .iter()
        .flat_map(|hat| hat.tools.iter().map(|tool| tool.name.as_str()))
        .collect();
    let installed = tools::installed()
        .into_iter()
        .map(|(name, path)| InstalledTool {
            executable: tools::executable_name(&name),
            version: if named.contains(name.as_str()) {
                version(&path)
            } else {
                None
            },
        })
        .collect();

    // A focus that names a hat that is gone counts as none, as it does for the shell.
    let worn = hats::read_focus(&dirs).filter(|id| hats.iter().any(|card| &card.id == id));

    Rack {
        hats,
        worn,
        installed,
        warnings,
        hats_dir,
    }
}

/// Wears a hat for the whole machine, or takes it off with `None`.
pub fn wear(id: Option<&str>) -> Result<(), String> {
    let dirs = Dirs::from_env().map_err(|err| format!("{err:#}"))?;
    hats::write_focus(&dirs, id).map_err(|err| format!("{err:#}"))
}

/// What the "New hat" form holds, as typed.
#[derive(Debug, Clone, Default)]
pub struct Form {
    pub name: String,
    pub id: String,
    pub paths: Vec<String>,
    pub env: Vec<(String, String)>,
}

/// What a [`Form`] comes to: the file it would write and what is wrong with it.
#[derive(Debug, Clone, Default)]
pub struct Review {
    /// The form without its empty rows. This is what gets saved.
    pub draft: Draft,
    /// The text of the file, for the preview.
    pub toml: String,
    /// Where the file would go, with `~`. Empty while there is no id.
    pub file: String,
    /// What is wrong with the id.
    pub id: Option<String>,
    /// What is wrong with each path row. The two lists are as long as the form's.
    pub paths: Vec<Option<String>>,
    pub env: Vec<Option<String>>,
    /// A problem that belongs to no field: what the hat file parser said.
    pub other: Option<String>,
    /// Paths that lie inside another hat's path or around it. That is allowed, and the
    /// longest path decides, so these are notes.
    pub nested: Vec<String>,
    /// Whether the name and the id are filled in.
    pub complete: bool,
}

impl Review {
    pub fn problems(&self) -> usize {
        let rows = self.paths.iter().chain(&self.env).flatten().count();
        rows + usize::from(self.id.is_some()) + usize::from(self.other.is_some())
    }

    pub fn can_save(&self) -> bool {
        self.complete && self.problems() == 0
    }
}

/// Checks a form against the rules `hat` has for a hat file and against the hats that
/// exist. It runs on every key press, so it reads no hat files; `rack` has them.
pub fn review(form: &Form, rack: &Rack) -> Review {
    let dirs = match Dirs::from_env() {
        Ok(dirs) => dirs,
        Err(err) => {
            return Review {
                other: Some(format!("{err:#}")),
                ..Review::default()
            };
        }
    };

    let mut review = Review {
        paths: vec![None; form.paths.len()],
        env: vec![None; form.env.len()],
        ..Review::default()
    };
    let draft = &mut review.draft;
    form.name.trim().clone_into(&mut draft.name);
    form.id.trim().clone_into(&mut draft.id);

    if !draft.id.is_empty() {
        let file = draft.file(&dirs);
        if !hats::is_valid_id(&draft.id) {
            review.id = Some("An id may only contain a-z, 0-9 and dashes.".to_owned());
        } else if file.exists() {
            // The file is asked for, not the list of hats: a file that does not parse is
            // not in the list and still has the name.
            review.id = Some(format!(
                "{}.toml already exists in {}.",
                draft.id, rack.hats_dir
            ));
        }
        review.file = shorten(&file, &dirs.home);
    }

    for (row, typed) in form.paths.iter().enumerate() {
        let typed = typed.trim();
        if typed.is_empty() {
            continue;
        }
        draft.paths.push(typed.to_owned());

        let path = PathBuf::from(hats::expand_tilde(typed, &dirs.home));
        if !path.is_absolute() {
            review.paths[row] = Some(format!("{typed} must be absolute or start with ~."));
            continue;
        }
        // The same rebuild the parser does, which drops a trailing slash.
        let path: PathBuf = path.components().collect();
        for other in &rack.hats {
            for theirs in &other.match_paths {
                if *theirs == path {
                    // Two hats with one path is the case `hat` cannot decide.
                    review.paths[row] = Some(format!("{typed} already selects {}.", other.name));
                } else if theirs.starts_with(&path) {
                    review.nested.push(format!(
                        "{typed} contains {}, which selects {}. The longer path wins there.",
                        shorten(theirs, &dirs.home),
                        other.name
                    ));
                } else if path.starts_with(theirs) {
                    review.nested.push(format!(
                        "{typed} is inside {}, which selects {}. The longer path wins here.",
                        shorten(theirs, &dirs.home),
                        other.name
                    ));
                }
            }
        }
    }

    let mut names = BTreeSet::new();
    for (row, (name, value)) in form.env.iter().enumerate() {
        let name = name.trim();
        if name.is_empty() {
            if !value.is_empty() {
                review.env[row] = Some(format!("The value {value} has no variable name."));
            }
            continue;
        }
        draft.env.push((name.to_owned(), value.clone()));

        // The check the hook runs before it exports a variable, so the message is the same.
        let assignment = Assignment {
            name: name.to_owned(),
            value: Some(value.clone()),
            by: "env".to_owned(),
        };
        if let Err(err) = shell::validate(&[assignment]) {
            review.env[row] = Some(format!("{err:#}."));
        } else if !names.insert(name) {
            review.env[row] = Some(format!("{name} is set twice."));
        }
    }

    review.toml = draft.to_toml();
    review.complete = !draft.name.is_empty() && !draft.id.is_empty();
    // The fields are fine as far as the form can tell. The parser has the last word, so that
    // the form never writes a file `hat` would refuse.
    if review.can_save()
        && let Err(err) = review.draft.check(&dirs)
    {
        review.other = Some(shorten_text(
            format!("{err:#}").lines().next().unwrap_or_default(),
            &dirs.home,
        ));
    }
    review
}

/// Makes an id out of a name: `Acme Corp` becomes `acme-corp`.
pub fn slug(name: &str) -> String {
    let mut id = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            id.push(ch.to_ascii_lowercase());
        } else if !id.is_empty() && !id.ends_with('-') {
            // A run of other characters becomes one dash, and none at the start.
            id.push('-');
        }
    }
    id.trim_end_matches('-').to_owned()
}

/// Writes a new hat file. It does not replace a file that exists.
pub fn create(draft: &Draft) -> Result<(), String> {
    let dirs = Dirs::from_env().map_err(|err| format!("{err:#}"))?;
    hats::create(&dirs, draft)
        .map(|_| ())
        .map_err(|err| shorten_text(&format!("{err:#}"), &dirs.home))
}

/// What removing a hat deletes and what it keeps, for the dialog to show before it asks.
#[derive(Debug, Clone)]
pub struct Removal {
    pub id: String,
    pub name: String,
    pub color: u32,
    /// The hat file, with `~`.
    pub file: String,
    /// The hat's state folder, with `~`, when it exists. Removing keeps it unless asked.
    pub state_dir: Option<String>,
    /// Whether the hat is worn for the whole machine. Removing it takes it off.
    pub worn: bool,
}

/// Looks up what removing a hat would delete. Nothing is deleted.
pub fn removal(hat: &HatCard) -> Result<Removal, String> {
    let dirs = Dirs::from_env().map_err(|err| format!("{err:#}"))?;
    let found = hats::Removal::find(&dirs, &hat.id)
        .map_err(|err| shorten_text(&format!("{err:#}"), &dirs.home))?;
    Ok(Removal {
        id: hat.id.clone(),
        name: hat.name.clone(),
        color: hat.color,
        file: shorten(&hat.file, &dirs.home),
        state_dir: found.state_dir.map(|dir| shorten(&dir, &dirs.home)),
        worn: found.focused,
    })
}

/// Removes a hat the way `hat rm` does: its file, the focus if it is worn, and with `purge`
/// its state folder. The color the app kept for it goes too, so a later hat with the same id
/// starts like any new one.
pub fn remove(id: &str, purge: bool) -> Result<(), String> {
    let dirs = Dirs::from_env().map_err(|err| format!("{err:#}"))?;
    let removed = hats::Removal::find(&dirs, id)
        .and_then(|removal| removal.remove(&dirs, purge))
        .map_err(|err| shorten_text(&format!("{err:#}"), &dirs.home));

    // The color goes with the file, also when a later step, such as deleting the state
    // folder, failed. A hat whose file could not be deleted keeps it.
    let gone = fs::symlink_metadata(dirs.hats_dir().join(format!("{id}.toml"))).is_err();
    let mut colors = read_colors(&dirs);
    let forgotten = if gone && colors.remove(id).is_some() {
        write_colors(&dirs, &colors)
    } else {
        Ok(())
    };
    // The removal's own error says more, so it is the one reported when both failed.
    removed.and(forgotten)
}

/// Remembers the color picked for a hat.
pub fn set_color(id: &str, color: u32) -> Result<(), String> {
    let dirs = Dirs::from_env().map_err(|err| format!("{err:#}"))?;
    let mut colors = read_colors(&dirs);
    colors.insert(id.to_owned(), color);
    write_colors(&dirs, &colors)
}

fn write_colors(dirs: &Dirs, colors: &BTreeMap<String, u32>) -> Result<(), String> {
    let colors: BTreeMap<&String, String> = colors
        .iter()
        .map(|(id, color)| (id, format!("#{color:06X}")))
        .collect();

    let file = colors_file(dirs);
    let failed = |err: std::io::Error| format!("failed to write {}: {err}", file.display());
    fs::create_dir_all(&dirs.state).map_err(failed)?;
    // Written to the side and renamed, as the focus file is, so a reader never sees half.
    let temp = file.with_extension("tmp");
    let text = serde_json::to_string_pretty(&colors).map_err(|err| err.to_string())?;
    fs::write(&temp, text + "\n").map_err(failed)?;
    fs::rename(&temp, &file).map_err(failed)
}

/// Shows a path the way it is written in a hat file, with `~` for the home directory.
pub fn tilde(path: &Path) -> String {
    match Dirs::from_env() {
        Ok(dirs) => shorten(path, &dirs.home),
        Err(_) => path.display().to_string(),
    }
}

/// The app's own file: the color picked for each hat, as `{"<id>": "#RRGGBB"}`. It is
/// state, next to the focus file, because it is about this machine's app and not about `hat`.
fn colors_file(dirs: &Dirs) -> PathBuf {
    dirs.state.join("colors.json")
}

/// A missing or unreadable file means no colors were picked. So does an entry that is not a
/// color.
fn read_colors(dirs: &Dirs) -> BTreeMap<String, u32> {
    let Ok(text) = fs::read_to_string(colors_file(dirs)) else {
        return BTreeMap::new();
    };
    let entries: BTreeMap<String, String> = serde_json::from_str(&text).unwrap_or_default();
    entries
        .into_iter()
        .filter_map(|(id, hex)| {
            let color = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
            (color <= 0x00FF_FFFF).then_some((id, color))
        })
        .collect()
}

fn card(hat: &Hat, color: u32, home: &Path) -> HatCard {
    let tools = hat
        .tools
        .iter()
        .map(|section| {
            let mut settings = Vec::new();
            flatten("", &section.config, home, &mut settings);
            ToolCard {
                name: section.name.clone(),
                executable: tools::executable_name(&section.name),
                location: tools::find_executable(&section.name).map(|path| shorten(&path, home)),
                settings,
            }
        })
        .collect();

    HatCard {
        id: hat.id.clone(),
        name: hat.name.clone(),
        color,
        file: hat.file.clone(),
        file_name: format!("{}.toml", hat.id),
        fingerprint: hat.fingerprint.chars().take(8).collect(),
        paths: hat.paths.iter().map(|path| shorten(path, home)).collect(),
        match_paths: hat.paths.clone(),
        env: hat
            .env
            .iter()
            .map(|(name, value)| (name.clone(), shorten_text(value, home)))
            .collect(),
        tools,
    }
}

/// Picks a palette color for a hat. It starts from a position worked out from the id, so
/// a hat tends to keep its color, and moves on while the color is `taken` by another one.
fn color_for(id: &str, taken: &[u32]) -> u32 {
    let start = id.bytes().fold(0usize, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(byte.into())
    });
    (0..PALETTE.len())
        .map(|step| PALETTE[(start + step) % PALETTE.len()])
        .find(|color| !taken.contains(color))
        // More hats than colors: sharing one is all that is left.
        .unwrap_or(PALETTE[start % PALETTE.len()])
}

/// Asks a tool for its version with `--version` and takes the last word of the first line, as
/// in `hat-git 0.1.0`. A tool that does not answer within a second has no version.
fn version(exe: &Path) -> Option<String> {
    let child = Command::new(exe)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    // `wait_with_output` blocks, so it runs on its own thread and this one waits with a limit.
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(child.wait_with_output());
    });
    let output = receiver.recv_timeout(Duration::from_secs(1)).ok()?.ok()?;

    let text = String::from_utf8_lossy(&output.stdout);
    let word = text.lines().next()?.split_whitespace().last()?;
    word.starts_with(|c: char| c.is_ascii_digit())
        .then(|| word.to_owned())
}

/// Turns nested tables into dotted rows: `{"config": {"commit": {"gpgsign": true}}}` becomes
/// `config.commit.gpgsign = true`.
fn flatten(prefix: &str, value: &serde_json::Value, home: &Path, rows: &mut Vec<(String, String)>) {
    match value {
        serde_json::Value::Object(table) => {
            for (key, value) in table {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(&path, value, home, rows);
            }
        }
        serde_json::Value::String(text) => rows.push((prefix.to_owned(), shorten_text(text, home))),
        // Numbers, booleans and lists are shown the way JSON writes them.
        other => rows.push((prefix.to_owned(), other.to_string())),
    }
}

/// Shows a path with `~` for the home directory, as the user writes it in a hat file.
fn shorten(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// The same for text that may contain the home directory anywhere in it.
fn shorten_text(text: &str, home: &Path) -> String {
    let home = home.to_string_lossy();
    if home.len() > 1 {
        text.replace(home.as_ref(), "~")
    } else {
        text.to_owned()
    }
}
