//! Context files: schema types, parsing and the resolution order.
//!
//! This module is a future `hat_context` crate. It must not import clap, `shell` or `tools`.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hasher};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fmt, fs, io};

// `as _` brings the `.context()` methods into scope without the trait's name, which would
// clash with the `Context` struct below.
use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

/// The only `schema` value this build understands.
pub const SCHEMA_VERSION: i64 = 1;

/// The environment variable that pins a shell to a context.
pub const PIN_VAR: &str = "HAT_CONTEXT";

/// The file a repository uses to name a context.
pub const MARKER_FILE: &str = ".hat.toml";

/// Where `hat` keeps config and state.
///
/// Every function takes these paths as an argument and none reads them from the process, so
/// callers can point `hat` at a temporary directory.
#[derive(Debug, Clone)]
pub struct Dirs {
    pub home: PathBuf,
    /// `~/.config/hat`, or `$XDG_CONFIG_HOME/hat`.
    pub config: PathBuf,
    /// `~/.local/state/hat`, or `$XDG_STATE_HOME/hat`.
    pub state: PathBuf,
}

impl Dirs {
    pub fn from_env() -> Result<Self> {
        let home = env::home_dir().context("could not determine the home directory")?;
        let config = xdg_dir("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        let state = xdg_dir("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local/state"));
        Ok(Self {
            config: config.join("hat"),
            state: state.join("hat"),
            home,
        })
    }

    /// The directory that holds one `<id>.toml` per context.
    pub fn contexts_dir(&self) -> PathBuf {
        self.config.join("contexts")
    }

    /// `{state_dir}` for one context.
    pub fn state_dir(&self, id: &str) -> PathBuf {
        self.state.join("contexts").join(id)
    }

    /// The file that holds the id of the focus context.
    pub fn focus_file(&self) -> PathBuf {
        self.state.join("focus")
    }
}

/// Reads the focus context: the one context worn for the whole machine, set by the desktop app.
/// A missing or unreadable file means none.
pub fn read_focus(dirs: &Dirs) -> Option<String> {
    let text = fs::read_to_string(dirs.focus_file()).ok()?;
    let id = text.trim();
    is_valid_id(id).then(|| id.to_owned())
}

/// Sets the focus context, or clears it with `None`. Shells notice at their next prompt.
pub fn write_focus(dirs: &Dirs, id: Option<&str>) -> Result<()> {
    let file = dirs.focus_file();
    let Some(id) = id else {
        return match fs::remove_file(&file) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => {
                Err(err).with_context(|| format!("failed to remove {}", file.display()))
            }
            _ => Ok(()),
        };
    };

    fs::create_dir_all(&dirs.state)
        .with_context(|| format!("failed to create {}", dirs.state.display()))?;
    // Write then rename, so a shell reading the file at this moment sees the old id or the new
    // one and never half of either.
    let temp = file.with_extension("tmp");
    fs::write(&temp, format!("{id}\n"))
        .with_context(|| format!("failed to write {}", temp.display()))?;
    fs::rename(&temp, &file).with_context(|| format!("failed to replace {}", file.display()))
}

/// The XDG spec says to ignore a relative path in these variables.
fn xdg_dir(var: &str) -> Option<PathBuf> {
    env::var_os(var)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// One context, loaded from `contexts/<id>.toml` and validated.
#[derive(Debug, Clone)]
pub struct Context {
    pub id: String,
    pub name: String,
    /// `[match].paths` as absolute paths.
    pub paths: Vec<PathBuf>,
    /// `[env]` with `~` and `{state_dir}` expanded.
    pub env: BTreeMap<String, String>,
    /// The `[tools.<name>]` sections in file order, which is the order the tools run in.
    pub tools: Vec<ToolSection>,
    /// The file this context was loaded from.
    pub file: PathBuf,
    pub state_dir: PathBuf,
    /// Changes whenever the file's text changes. The hook uses it to notice an edit.
    pub fingerprint: String,
}

/// One `[tools.<name>]` section. `hat` does not interpret `config`; it only expands `~` and
/// `{state_dir}` in its strings and hands it to `hat-<name>` as JSON.
#[derive(Debug, Clone)]
pub struct ToolSection {
    pub name: String,
    pub config: serde_json::Value,
}

// The structs below are the TOML shape of a context file. `deny_unknown_fields` makes a
// misspelled key an error.

#[derive(Deserialize)]
struct SchemaProbe {
    schema: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    #[serde(rename = "schema")]
    _schema: i64,
    context: RawMeta,
    #[serde(default, rename = "match")]
    matching: RawMatch,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    tools: toml::Table,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMeta {
    id: String,
    name: String,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMatch {
    #[serde(default)]
    paths: Vec<String>,
}

impl Context {
    /// Reads and validates one context file.
    pub fn load(file: &Path, dirs: &Dirs) -> Result<Self> {
        let text = fs::read_to_string(file)
            .with_context(|| format!("failed to read {}", file.display()))?;
        Self::parse(&text, file, dirs)
            .with_context(|| format!("invalid hat file {}", file.display()))
    }

    fn parse(text: &str, file: &Path, dirs: &Dirs) -> Result<Self> {
        // The version is checked before the rest of the file, so a file written for a later
        // schema is reported as that and not as a list of unknown keys.
        let probe: SchemaProbe = toml::from_str(text)?;
        match probe.schema {
            Some(SCHEMA_VERSION) => {}
            Some(other) => {
                bail!(
                    "unsupported schema {other}; this version of hat understands schema {SCHEMA_VERSION}"
                )
            }
            None => bail!("missing required key `schema`"),
        }

        let raw: RawFile = toml::from_str(text)?;
        let RawMeta { id, name } = raw.context;

        if !is_valid_id(&id) {
            bail!("hat id `{id}` may only contain a-z, 0-9 and `-`");
        }
        // The file name is the id. That keeps ids unique without a second check.
        if file.file_stem().and_then(|stem| stem.to_str()) != Some(id.as_str()) {
            bail!("hat id `{id}` does not match the file name; the file must be `{id}.toml`");
        }

        let state_dir = dirs.state_dir(&id);

        let mut paths = Vec::with_capacity(raw.matching.paths.len());
        for path in &raw.matching.paths {
            let expanded = PathBuf::from(expand_tilde(path, &dirs.home));
            if !expanded.is_absolute() {
                bail!("`[match].paths` entry `{path}` must be absolute or start with `~`");
            }
            // Rebuilding the path from its components drops a trailing slash.
            paths.push(expanded.components().collect());
        }

        let env = raw
            .env
            .into_iter()
            .map(|(key, value)| (key, expand(&value, &dirs.home, &state_dir)))
            .collect();

        let mut tools = Vec::with_capacity(raw.tools.len());
        for (name, section) in raw.tools {
            if !is_valid_tool_name(&name) {
                bail!(
                    "tool name `{name}` in `[tools.{name}]` may only contain a-z, 0-9, `-` and `_`"
                );
            }
            if !section.is_table() {
                bail!("`tools.{name}` must be a table, written as `[tools.{name}]`");
            }
            let config = to_json(section, &dirs.home, &state_dir);
            tools.push(ToolSection { name, config });
        }

        Ok(Self {
            id,
            name,
            paths,
            env,
            tools,
            file: file.to_path_buf(),
            state_dir,
            fingerprint: fingerprint(text),
        })
    }
}

/// Whether `id` can be a context id: `a-z`, `0-9` and `-`, and not empty.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn is_valid_tool_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// A short hash of `text`. It only has to differ when the text differs, so the standard
/// library's hasher is enough. Its algorithm may change between Rust releases; the cost of that
/// is one extra re-apply after an upgrade.
pub fn fingerprint(text: &str) -> String {
    let mut hasher = DefaultHasher::new();
    hasher.write(text.as_bytes());
    format!("{:016x}", hasher.finish())
}

/// Converts a TOML value to JSON and expands `~` and `{state_dir}` in every string.
fn to_json(value: toml::Value, home: &Path, state_dir: &Path) -> serde_json::Value {
    use serde_json::Value as Json;
    match value {
        toml::Value::String(text) => Json::String(expand(&text, home, state_dir)),
        toml::Value::Integer(number) => Json::from(number),
        // JSON has no NaN or infinity; `from` turns those into null.
        toml::Value::Float(number) => Json::from(number),
        toml::Value::Boolean(flag) => Json::Bool(flag),
        // JSON has no date type either, so a date travels as its TOML text.
        toml::Value::Datetime(date) => Json::String(date.to_string()),
        toml::Value::Array(items) => Json::Array(
            items
                .into_iter()
                .map(|item| to_json(item, home, state_dir))
                .collect(),
        ),
        toml::Value::Table(table) => Json::Object(
            table
                .into_iter()
                .map(|(key, item)| (key, to_json(item, home, state_dir)))
                .collect(),
        ),
    }
}

/// Expands a leading `~` and every `{state_dir}` placeholder.
pub fn expand(value: &str, home: &Path, state_dir: &Path) -> String {
    expand_tilde(value, home).replace("{state_dir}", &state_dir.to_string_lossy())
}

/// Expands `~` and `~/...`. A `~user` prefix is left alone.
pub fn expand_tilde(value: &str, home: &Path) -> String {
    if value == "~" {
        home.to_string_lossy().into_owned()
    } else if let Some(rest) = value.strip_prefix("~/") {
        home.join(rest).to_string_lossy().into_owned()
    } else {
        value.to_owned()
    }
}

/// A context that is not a file yet. The Hatrack app fills one in from its "New hat" form.
///
/// A draft has no `[tools.*]` sections: a tool's settings are added to the file afterwards.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub id: String,
    pub name: String,
    /// `[match].paths` as they go into the file: absolute, or starting with `~`.
    pub paths: Vec<String>,
    /// `[env]`, in the order the file lists it.
    pub env: Vec<(String, String)>,
}

impl Draft {
    /// The text of the context file. A section with nothing in it is left out.
    pub fn to_toml(&self) -> String {
        let mut lines = vec![
            format!("schema = {SCHEMA_VERSION}"),
            String::new(),
            "[context]".to_owned(),
            format!("id = {}", toml_string(&self.id)),
            format!("name = {}", toml_string(&self.name)),
        ];
        if !self.paths.is_empty() {
            let paths: Vec<String> = self.paths.iter().map(|path| toml_string(path)).collect();
            lines.push(String::new());
            lines.push("[match]".to_owned());
            lines.push(format!("paths = [{}]", paths.join(", ")));
        }
        if !self.env.is_empty() {
            lines.push(String::new());
            lines.push("[env]".to_owned());
            for (name, value) in &self.env {
                lines.push(format!("{} = {}", toml_key(name), toml_string(value)));
            }
        }
        lines.join("\n") + "\n"
    }

    /// The file [`create`] writes.
    pub fn file(&self, dirs: &Dirs) -> PathBuf {
        dirs.contexts_dir().join(format!("{}.toml", self.id))
    }

    /// Reads the draft's text with the parser that reads context files, so a draft passes
    /// exactly when its file would load.
    pub fn check(&self, dirs: &Dirs) -> Result<Context> {
        Context::parse(&self.to_toml(), &self.file(dirs), dirs)
    }
}

/// Writes a draft as a new context file and returns the context it holds. It never replaces a
/// file: an id that is taken is an error.
pub fn create(dirs: &Dirs, draft: &Draft) -> Result<Context> {
    // Checked before anything is written, so a draft that would not load leaves no file behind.
    let context = draft
        .check(dirs)
        .with_context(|| format!("hat `{}` is not valid", draft.id))?;

    let dir = dirs.contexts_dir();
    fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;

    // `create_new` makes "does not exist yet" and "create it" one step. A check followed by a
    // write would leave a moment in which another program could create the file.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&context.file)
        .map_err(|err| match err.kind() {
            io::ErrorKind::AlreadyExists => anyhow!("{} already exists", context.file.display()),
            _ => anyhow!(err).context(format!("failed to create {}", context.file.display())),
        })?;
    file.write_all(draft.to_toml().as_bytes())
        .with_context(|| format!("failed to write {}", context.file.display()))?;
    Ok(context)
}

/// Writes `text` as a TOML string, with its quotes and escapes.
fn toml_string(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

/// Writes a TOML key. Only letters, digits, `_` and `-` may go unquoted.
fn toml_key(key: &str) -> String {
    let bare = !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    if bare {
        key.to_owned()
    } else {
        toml_string(key)
    }
}

/// Lists the context files in `contexts/`, sorted by name. A missing directory is an empty list.
pub fn context_files(dirs: &Dirs) -> Result<Vec<PathBuf>> {
    let dir = dirs.contexts_dir();
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err).with_context(|| format!("failed to read {}", dir.display())),
    };

    let mut files = Vec::new();
    for entry in entries {
        let path = entry
            .with_context(|| format!("failed to read {}", dir.display()))?
            .path();
        if path.extension().is_some_and(|ext| ext == "toml") && path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// The result of [`load_all`]: the contexts that are valid and the files that are not.
#[derive(Debug, Default)]
pub struct Loaded {
    /// Sorted by id.
    pub contexts: Vec<Context>,
    /// One error per file that could not be loaded.
    pub errors: Vec<anyhow::Error>,
}

/// Loads every context file. One invalid file does not hide the others: the hook runs on every
/// prompt and has to keep working while a file is being edited.
pub fn load_all(dirs: &Dirs) -> Result<Loaded> {
    let mut loaded = Loaded::default();
    for file in context_files(dirs)? {
        match Context::load(&file, dirs) {
            Ok(context) => loaded.contexts.push(context),
            Err(err) => loaded.errors.push(err),
        }
    }
    Ok(loaded)
}

/// Which resolution rule picked a context.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum Source {
    /// `HAT_CONTEXT` is set in the shell.
    Pin,
    /// A `.hat.toml` in the current directory or an ancestor names the context.
    Marker { file: PathBuf },
    /// A `[match].paths` entry is the longest prefix of the current directory.
    Path { prefix: PathBuf },
    /// Nothing more specific applies and this is the focus context, worn for the whole machine.
    Focus,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Source::Pin => write!(f, "pinned by {PIN_VAR}"),
            Source::Marker { file } => write!(f, "named by {}", file.display()),
            Source::Path { prefix } => write!(f, "matched path {}", prefix.display()),
            Source::Focus => write!(f, "worn in Hatrack for the whole machine"),
        }
    }
}

/// A context and the rule that picked it. It borrows the context from the loaded list.
#[derive(Debug)]
pub struct Resolution<'a> {
    pub context: &'a Context,
    pub source: Source,
}

/// Picks the context for a shell: the pin, then a `.hat.toml`, then the longest path prefix,
/// then the focus context.
///
/// `pinned` is the value of `HAT_CONTEXT` and `focus` is what [`read_focus`] returned.
/// `Ok(None)` means no context applies.
pub fn resolve<'a>(
    contexts: &'a [Context],
    cwd: &Path,
    pinned: Option<&str>,
    focus: Option<&str>,
) -> Result<Option<Resolution<'a>>> {
    if let Some(id) = pinned {
        let context =
            find(contexts, id).with_context(|| format!("{PIN_VAR} names unknown hat `{id}`"))?;
        return Ok(Some(Resolution {
            context,
            source: Source::Pin,
        }));
    }

    if let Some(file) = find_marker(cwd) {
        let id = read_marker(&file)?;
        let context = find(contexts, &id)
            .with_context(|| format!("{} names unknown hat `{id}`", file.display()))?;
        return Ok(Some(Resolution {
            context,
            source: Source::Marker { file },
        }));
    }

    if let Some(resolution) = longest_prefix(contexts, cwd)? {
        return Ok(Some(resolution));
    }

    // The focus is ambient: it was set once, for every shell. A focus that names a context that
    // no longer exists is ignored, where a stale pin or marker is an error.
    Ok(focus
        .and_then(|id| find(contexts, id))
        .map(|context| Resolution {
            context,
            source: Source::Focus,
        }))
}

/// Looks a context up by id.
pub fn find<'a>(contexts: &'a [Context], id: &str) -> Option<&'a Context> {
    contexts.iter().find(|context| context.id == id)
}

/// Returns the nearest `.hat.toml`, looking in `cwd` and then in each ancestor.
fn find_marker(cwd: &Path) -> Option<PathBuf> {
    cwd.ancestors()
        .map(|dir| dir.join(MARKER_FILE))
        .find(|file| file.is_file())
}

/// Reads the context id from a `.hat.toml`.
///
/// The file comes from a repository, so it is untrusted: any key other than `context` is an
/// error.
fn read_marker(file: &Path) -> Result<String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Marker {
        context: String,
    }

    let text =
        fs::read_to_string(file).with_context(|| format!("failed to read {}", file.display()))?;
    let marker: Marker =
        toml::from_str(&text).with_context(|| format!("invalid {}", file.display()))?;
    Ok(marker.context)
}

fn longest_prefix<'a>(contexts: &'a [Context], cwd: &Path) -> Result<Option<Resolution<'a>>> {
    let matches: Vec<(&Context, &PathBuf)> = contexts
        .iter()
        .flat_map(|context| context.paths.iter().map(move |path| (context, path)))
        .filter(|(_, path)| cwd.starts_with(path))
        .collect();

    // Every match is a prefix of `cwd`, so the one with the most components is the longest and
    // two matches of the same length are the same path.
    let Some(&(context, prefix)) = matches
        .iter()
        .max_by_key(|(_, path)| path.components().count())
    else {
        return Ok(None);
    };

    if let Some((other, _)) = matches
        .iter()
        .find(|(other, path)| *path == prefix && other.id != context.id)
    {
        bail!(
            "hats `{}` and `{}` both match {}; remove the path from one of them",
            context.id,
            other.id,
            prefix.display()
        );
    }

    Ok(Some(Resolution {
        context,
        source: Source::Path {
            prefix: prefix.clone(),
        },
    }))
}
