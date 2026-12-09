//! What the app shows, as plain data, and the one thing it can change: the focus context.
//!
//! This module reads context files through the `hat` library and knows nothing about gpui, so
//! the view only lays out values that are already strings.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use hat::context::{self, Context, Dirs};
use hat::tools;

/// The colors contexts are told apart by. A context file has no color of its own yet, so each
/// context gets one from its id.
const PALETTE: [u32; 8] = [
    0x00FF_7A59,
    0x005B_9BF0,
    0x00C0_84FC,
    0x004C_C38A,
    0x00E8_B339,
    0x00F4_72B6,
    0x002D_D4BF,
    0x00A3_E635,
];

/// Every context on this machine and the state around them.
#[derive(Debug, Clone, Default)]
pub struct Rack {
    pub contexts: Vec<ContextCard>,
    /// The id of the focus context: the one worn for the whole machine.
    pub worn: Option<String>,
    /// Every `hat-<name>` executable on `PATH`.
    pub installed: Vec<InstalledTool>,
    /// Problems for the doctor card, one short line each.
    pub warnings: Vec<String>,
    /// Where context files live, with `~` for the home directory.
    pub contexts_dir: String,
}

#[derive(Debug, Clone)]
pub struct ContextCard {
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
    pub paths: Vec<String>,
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
    let contexts_dir = shorten(&dirs.contexts_dir(), &dirs.home);

    let loaded = match context::load_all(&dirs) {
        Ok(loaded) => loaded,
        Err(err) => {
            return Rack {
                warnings: vec![format!("{err:#}")],
                contexts_dir,
                ..Rack::default()
            };
        }
    };

    let mut contexts: Vec<ContextCard> = Vec::with_capacity(loaded.contexts.len());
    for context in &loaded.contexts {
        let taken: Vec<u32> = contexts.iter().map(|card| card.color).collect();
        contexts.push(card(context, color_for(&context.id, &taken), &dirs.home));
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
    for context in &contexts {
        for tool in context.tools.iter().filter(|tool| tool.location.is_none()) {
            warnings.push(format!(
                "{} is not on PATH, for {}",
                tool.executable, context.name
            ));
        }
    }

    // Only a tool that some context names is run, even for its version. That is the rule the
    // CLI follows: a context file you wrote is what makes `hat-<name>` trusted.
    let named: BTreeSet<&str> = loaded
        .contexts
        .iter()
        .flat_map(|context| context.tools.iter().map(|tool| tool.name.as_str()))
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

    // A focus that names a context that is gone counts as none, as it does for the shell.
    let worn = context::read_focus(&dirs).filter(|id| contexts.iter().any(|card| &card.id == id));

    Rack {
        contexts,
        worn,
        installed,
        warnings,
        contexts_dir,
    }
}

/// Wears a context for the whole machine, or takes it off with `None`.
pub fn wear(id: Option<&str>) -> Result<(), String> {
    let dirs = Dirs::from_env().map_err(|err| format!("{err:#}"))?;
    context::write_focus(&dirs, id).map_err(|err| format!("{err:#}"))
}

fn card(context: &Context, color: u32, home: &Path) -> ContextCard {
    let tools = context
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

    ContextCard {
        id: context.id.clone(),
        name: context.name.clone(),
        color,
        file: context.file.clone(),
        file_name: format!("{}.toml", context.id),
        fingerprint: context.fingerprint.chars().take(8).collect(),
        paths: context
            .paths
            .iter()
            .map(|path| shorten(path, home))
            .collect(),
        env: context
            .env
            .iter()
            .map(|(name, value)| (name.clone(), shorten_text(value, home)))
            .collect(),
        tools,
    }
}

/// Picks a palette color for a context. It starts from a position worked out from the id, so
/// a context tends to keep its color, and moves on while the color is `taken` by another one.
fn color_for(id: &str, taken: &[u32]) -> u32 {
    let start = id.bytes().fold(0usize, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(byte.into())
    });
    (0..PALETTE.len())
        .map(|step| PALETTE[(start + step) % PALETTE.len()])
        .find(|color| !taken.contains(color))
        // More contexts than colors: sharing one is all that is left.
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

/// Shows a path with `~` for the home directory, as the user writes it in a context file.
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
