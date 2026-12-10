//! Hat files: schema types, parsing, writing them, and the resolution order.
//!
//! This module is a future `hat_hats` crate. It must not import clap, `shell` or `tools`.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hasher};
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::{env, fmt, fs, io};

use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item, Table};

/// The only `schema` value this build understands.
pub const SCHEMA_VERSION: i64 = 1;

/// The environment variable that pins a shell to a hat.
pub const PIN_VAR: &str = "HAT_PIN";

/// The file a repository uses to name a hat.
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

    /// `hats/`, the directory that holds one `<id>.toml` per hat.
    pub fn hats_dir(&self) -> PathBuf {
        self.config.join("hats")
    }

    /// `{state_dir}` for one hat: `hats/<id>` in the state directory.
    pub fn state_dir(&self, id: &str) -> PathBuf {
        self.state.join("hats").join(id)
    }

    /// The file that holds the id of the focus hat.
    pub fn focus_file(&self) -> PathBuf {
        self.state.join("focus")
    }
}

/// Reads the focus hat: the one hat worn for the whole machine, set by the desktop app.
/// A missing or unreadable file means none.
pub fn read_focus(dirs: &Dirs) -> Option<String> {
    let text = fs::read_to_string(dirs.focus_file()).ok()?;
    let id = text.trim();
    is_valid_id(id).then(|| id.to_owned())
}

/// Sets the focus hat, or clears it with `None`. Shells notice at their next prompt.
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

/// One hat, loaded from `hats/<id>.toml` and validated.
#[derive(Debug, Clone)]
pub struct Hat {
    pub id: String,
    pub name: String,
    /// `[match].paths` as absolute paths.
    pub paths: Vec<PathBuf>,
    /// `[env]` with `~` and `{state_dir}` expanded.
    pub env: BTreeMap<String, String>,
    /// The `[tools.<name>]` sections in file order, which is the order the tools run in.
    pub tools: Vec<ToolSection>,
    /// The file this hat was loaded from.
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

// The structs below are the TOML shape of a hat file. `deny_unknown_fields` makes a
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
    hat: RawMeta,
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

impl Hat {
    /// Reads and validates one hat file.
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
        let RawMeta { id, name } = raw.hat;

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

/// Whether `id` can be a hat id: `a-z`, `0-9` and `-`, and not empty.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub fn is_valid_tool_name(name: &str) -> bool {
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

/// Writes a path the way a hat file keeps it, for `[match].paths` and a tool's path settings.
///
/// A path in the home directory starts with `~`, so the file also works on a machine whose
/// home is elsewhere: the shell has expanded the `~` that was typed. A relative path is taken
/// from `cwd`, with `.` and `..` worked out here, since the path need not exist yet.
pub fn path_for_file(typed: &str, cwd: &Path, home: &Path) -> String {
    // A `~` that reaches here was quoted, or came after `=`. The parser expands it.
    if typed.starts_with('~') {
        return typed.to_owned();
    }

    let mut path = PathBuf::new();
    // `join` keeps an absolute `typed` as it is.
    for component in cwd.join(typed).components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                path.pop();
            }
            other => path.push(other),
        }
    }

    // With `/` as home, every path would start with `~`.
    match path.strip_prefix(home) {
        Ok(rest) if home.parent().is_some() => {
            if rest.as_os_str().is_empty() {
                "~".to_owned()
            } else {
                format!("~/{}", rest.display())
            }
        }
        _ => path.display().to_string(),
    }
}

/// A hat that is not a file yet. The Hatrack app fills one in from its "New hat" form, and
/// `hat new` from its arguments.
///
/// A draft has no `[tools.*]` sections: a tool's settings are added to the file afterwards,
/// with [`HatEdit`].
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
    /// The text of the hat file. A section with nothing in it is left out.
    pub fn to_toml(&self) -> String {
        let mut lines = vec![
            format!("schema = {SCHEMA_VERSION}"),
            String::new(),
            "[hat]".to_owned(),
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
        dirs.hats_dir().join(format!("{}.toml", self.id))
    }

    /// Reads the draft's text with the parser that reads hat files, so a draft passes
    /// exactly when its file would load.
    pub fn check(&self, dirs: &Dirs) -> Result<Hat> {
        Hat::parse(&self.to_toml(), &self.file(dirs), dirs)
    }
}

/// How a path relates to a path another hat has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlap {
    /// The same directory. Resolution cannot pick between two hats there, so [`create`]
    /// refuses it.
    Same,
    /// Inside the other path. The longer path wins, so in here the new path's hat does.
    Inside,
    /// Around the other path, which keeps its own hat.
    Contains,
}

/// A path of another hat that a path overlaps.
#[derive(Debug, Clone, Copy)]
pub struct Clash<'a> {
    pub hat: &'a Hat,
    /// The other hat's path, in full.
    pub path: &'a Path,
    pub overlap: Overlap,
}

/// Every path of `hats` that `path` is, lies inside or contains.
///
/// `path` must be absolute and without a trailing slash, the way [`Hat::paths`] keeps paths.
/// The "New hat" form and `hat new` both report overlaps from this list.
pub fn overlaps<'a>(path: &Path, hats: &'a [Hat]) -> Vec<Clash<'a>> {
    let mut clashes = Vec::new();
    for hat in hats {
        for theirs in &hat.paths {
            let overlap = if theirs == path {
                Overlap::Same
            } else if path.starts_with(theirs) {
                Overlap::Inside
            } else if theirs.starts_with(path) {
                Overlap::Contains
            } else {
                continue;
            };
            clashes.push(Clash {
                hat,
                path: theirs,
                overlap,
            });
        }
    }
    clashes
}

/// Checks a draft the way [`create`] does, without writing anything: its text loads, its id
/// has no file yet, and none of its paths is one that another hat already has. It reads the
/// hat files to know the other hats.
pub fn check_new(dirs: &Dirs, draft: &Draft) -> Result<Hat> {
    let hat = draft
        .check(dirs)
        .with_context(|| format!("hat `{}` is not valid", draft.id))?;

    // Asked before the paths: making a hat a second time should say that, and not that its
    // paths are taken by itself.
    if fs::symlink_metadata(&hat.file).is_ok() {
        bail!("hat `{}` already exists: {}", hat.id, hat.file.display());
    }

    // A file that does not load is left out, because its paths are not known.
    let others = load_all(dirs)?.hats;
    for path in &hat.paths {
        if let Some(clash) = overlaps(path, &others)
            .into_iter()
            .find(|clash| clash.overlap == Overlap::Same)
        {
            bail!(
                "hat `{}` already has the path {}; hat could not decide between two hats there",
                clash.hat.id,
                path.display()
            );
        }
    }
    Ok(hat)
}

/// Writes a draft as a new hat file and returns the hat it holds. It never replaces a
/// file: an id that is taken is an error, and so is a path another hat already has.
pub fn create(dirs: &Dirs, draft: &Draft) -> Result<Hat> {
    // Checked before anything is written, so a draft that would not load, or that would make
    // a directory ambiguous, leaves no file behind.
    let hat = check_new(dirs, draft)?;

    let dir = dirs.hats_dir();
    fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;

    // `create_new` makes "does not exist yet" and "create it" one step. A check followed by a
    // write would leave a moment in which another program could create the file.
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&hat.file)
        .map_err(|err| match err.kind() {
            io::ErrorKind::AlreadyExists => {
                anyhow!("hat `{}` already exists: {}", hat.id, hat.file.display())
            }
            _ => anyhow!(err).context(format!("failed to create {}", hat.file.display())),
        })?;
    file.write_all(draft.to_toml().as_bytes())
        .with_context(|| format!("failed to write {}", hat.file.display()))?;
    Ok(hat)
}

/// The values `hat` can write into a tool's section. A path is a `String` here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingValue {
    String(String),
    Bool(bool),
    Integer(i64),
    List(Vec<String>),
}

impl SettingValue {
    fn to_toml(&self) -> toml_edit::Value {
        match self {
            Self::String(text) => text.as_str().into(),
            Self::Bool(flag) => (*flag).into(),
            Self::Integer(number) => (*number).into(),
            Self::List(items) => {
                toml_edit::Value::Array(items.iter().map(String::as_str).collect())
            }
        }
    }
}

/// Changes a hat file's `[tools.<name>]` sections and keeps the rest as written, comments
/// included.
#[derive(Debug, Clone)]
pub struct HatEdit {
    hat: Hat,
    doc: DocumentMut,
}

impl HatEdit {
    /// Refuses a file that does not load: checking the result could not tell an old mistake
    /// from a new one.
    pub fn open(dirs: &Dirs, id: &str) -> Result<Self> {
        if !is_valid_id(id) {
            bail!("`{id}` is not a hat id; an id only contains a-z, 0-9 and `-`");
        }
        let file = dirs.hats_dir().join(format!("{id}.toml"));
        let text = match fs::read_to_string(&file) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                bail!("unknown hat `{id}`; `hat ls` lists the hats");
            }
            Err(err) => {
                return Err(err).with_context(|| format!("failed to read {}", file.display()));
            }
        };
        let hat = Hat::parse(&text, &file, dirs)
            .with_context(|| format!("invalid hat file {}", file.display()))?;
        let doc = text
            .parse::<DocumentMut>()
            .with_context(|| format!("invalid hat file {}", file.display()))?;
        Ok(Self { hat, doc })
    }

    pub fn hat(&self) -> &Hat {
        &self.hat
    }

    pub fn has_tool(&self, tool: &str) -> bool {
        self.doc
            .get("tools")
            .and_then(Item::as_table_like)
            .is_some_and(|tools| tools.contains_key(tool))
    }

    /// Appends the section at the end of the file, so its tool runs last.
    pub fn add_tool(&mut self, tool: &str, settings: &[(String, SettingValue)]) -> Result<()> {
        if !is_valid_tool_name(tool) {
            bail!("tool name `{tool}` may only contain a-z, 0-9, `-` and `_`");
        }
        if self.has_tool(tool) {
            bail!("hat `{}` already has [tools.{tool}]", self.hat.id);
        }

        // Without a position, toml_edit puts a new table next to its parent, which is not
        // always last, as with `tools.git.x = ...` above `[hat]`.
        let last = last_position(self.doc.as_table());
        if !self.doc.contains_key("tools") {
            // Implicit: no `[tools]` header line.
            let mut tools = Table::new();
            tools.set_implicit(true);
            self.doc.insert("tools", Item::Table(tools));
        }
        let Some(tools) = self.doc["tools"].as_table_mut() else {
            bail!(
                "`tools` is written inline in {}; add [tools.{tool}] to the file by hand",
                self.hat.file.display()
            );
        };

        let mut section = Table::new();
        section.set_position(Some(last + 1));
        for (key, value) in settings {
            section.insert(key, Item::Value(value.to_toml()));
        }
        tools.insert(tool, Item::Table(section));
        Ok(())
    }

    /// Refuses to replace a table, which would drop every setting inside it.
    pub fn set_tool(
        &mut self,
        tool: &str,
        settings: &[(String, SettingValue)],
        unset: &[String],
    ) -> Result<()> {
        let id = &self.hat.id;
        let file = &self.hat.file;
        let section = self
            .doc
            .get_mut("tools")
            .and_then(Item::as_table_like_mut)
            .and_then(|tools| tools.get_mut(tool))
            .and_then(Item::as_table_like_mut)
            .with_context(|| format!("hat `{id}` has no [tools.{tool}]"))?;

        // Validate first, so a failure leaves the section whole.
        if let Some(key) = unset.iter().find(|key| !section.contains_key(key)) {
            bail!("[tools.{tool}] in hat `{id}` has no `{key}`");
        }
        for (key, _) in settings {
            let is_table = section
                .get(key)
                .is_some_and(|item| item.is_table_like() || item.is_array_of_tables());
            if is_table {
                bail!(
                    "`{key}` in [tools.{tool}] is a table; edit it in {}",
                    file.display()
                );
            }
        }

        for key in unset {
            section.remove(key);
        }
        for (key, value) in settings {
            let mut new = value.to_toml();
            match section.get_mut(key) {
                // Keeps a trailing `# comment` on the line.
                Some(Item::Value(old)) => {
                    *new.decor_mut() = old.decor().clone();
                    *old = new;
                }
                _ => {
                    section.insert(key, Item::Value(new));
                }
            }
        }
        Ok(())
    }

    pub fn remove_tool(&mut self, tool: &str) -> Result<()> {
        let removed = self
            .doc
            .get_mut("tools")
            .and_then(Item::as_table_like_mut)
            .and_then(|tools| tools.remove(tool));
        if removed.is_none() {
            bail!("hat `{}` has no [tools.{tool}]", self.hat.id);
        }
        Ok(())
    }

    pub fn to_toml(&self) -> String {
        self.doc.to_string()
    }

    pub fn check(&self, dirs: &Dirs) -> Result<Hat> {
        Hat::parse(&self.to_toml(), &self.hat.file, dirs)
            .with_context(|| format!("the change would make {} invalid", self.hat.file.display()))
    }

    /// Refuses if the file changed since [`HatEdit::open`]: writing would undo that change.
    pub fn save(self, dirs: &Dirs) -> Result<Hat> {
        let hat = self.check(dirs)?;
        let text = self.to_toml();
        let file = &self.hat.file;

        let current = fs::read_to_string(file)
            .with_context(|| format!("failed to read {}", file.display()))?;
        if fingerprint(&current) != self.hat.fingerprint {
            bail!(
                "{} changed since it was read; nothing was written",
                file.display()
            );
        }

        // Write through a symlink, as from a dotfiles repo, instead of replacing it.
        let target = fs::canonicalize(file)
            .with_context(|| format!("failed to resolve {}", file.display()))?;
        let mut temp_name = target.file_name().unwrap_or_default().to_os_string();
        temp_name.push(".tmp");
        let temp = target.with_file_name(temp_name);

        // Not `.toml`, so `hat_files` never reads it as a hat.
        let written = fs::write(&temp, &text)
            .and_then(|()| fs::metadata(&target))
            .and_then(|meta| fs::set_permissions(&temp, meta.permissions()))
            .and_then(|()| fs::rename(&temp, &target));
        if let Err(err) = written {
            let _ = fs::remove_file(&temp);
            return Err(err).with_context(|| format!("failed to write {}", target.display()));
        }
        Ok(hat)
    }
}

fn last_position(table: &Table) -> isize {
    let mut last = table.position().unwrap_or(0);
    for (_, item) in table {
        match item {
            Item::Table(inner) => last = last.max(last_position(inner)),
            Item::ArrayOfTables(array) => {
                for inner in array {
                    last = last.max(last_position(inner));
                }
            }
            _ => {}
        }
    }
    last
}

/// A hat to remove, and what goes with it.
///
/// [`Removal::find`] only looks, so a caller can show what will happen and ask first.
/// [`Removal::remove`] deletes.
#[derive(Debug, Clone)]
pub struct Removal {
    pub id: String,
    /// `hats/<id>.toml`. `None` when the file is gone and only the state directory is left.
    pub file: Option<PathBuf>,
    /// `[hat].name`, when the file parses. A file that does not parse is removed all the same:
    /// it is the kind of file one most often wants gone.
    pub name: Option<String>,
    /// `{state_dir}`, when it exists. Tools keep files there, such as a login, so it is only
    /// deleted when asked for.
    pub state_dir: Option<PathBuf>,
    /// Whether the hat is the focus hat. Removing the hat clears the focus.
    pub focused: bool,
}

impl Removal {
    /// Looks up what removing hat `id` would delete. It is an error when there is nothing:
    /// no hat file and no state directory.
    pub fn find(dirs: &Dirs, id: &str) -> Result<Self> {
        // The id becomes part of two paths that get deleted, so `..` or `/` must not get
        // through.
        if !is_valid_id(id) {
            bail!("`{id}` is not a hat id; an id only contains a-z, 0-9 and `-`");
        }

        // `symlink_metadata` looks at the entry itself, so a link whose target is gone still
        // counts and can be removed.
        let exists = |path: &Path| fs::symlink_metadata(path).is_ok();
        let file = dirs.hats_dir().join(format!("{id}.toml"));
        let file = exists(&file).then_some(file);
        let state_dir = dirs.state_dir(id);
        let state_dir = exists(&state_dir).then_some(state_dir);

        if file.is_none() && state_dir.is_none() {
            bail!(
                "unknown hat `{id}`; there is no {}",
                dirs.hats_dir().join(format!("{id}.toml")).display()
            );
        }

        let name = file
            .as_ref()
            .and_then(|file| Hat::load(file, dirs).ok())
            .map(|hat| hat.name);
        Ok(Self {
            id: id.to_owned(),
            file,
            name,
            state_dir,
            focused: read_focus(dirs).as_deref() == Some(id),
        })
    }

    /// Deletes the hat file, clears the focus if it names this hat, and with `purge` deletes
    /// the state directory too.
    ///
    /// The file goes first: once it is gone the hat is gone, and a later step that fails
    /// leaves a leftover, never half a hat. Shells that wear the hat take it off at their
    /// next prompt, with the tool input they kept, so no tool needs the file to deactivate.
    pub fn remove(&self, dirs: &Dirs, purge: bool) -> Result<()> {
        if let Some(file) = &self.file {
            match fs::remove_file(file) {
                // Another program removed it first. The rest still applies.
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                result => {
                    result.with_context(|| format!("failed to delete {}", file.display()))?;
                }
            }
        }

        // Read again rather than trusting `focused`: the app may have changed the focus since
        // `find`. A focus left naming a removed hat would be ignored, but a new hat with the
        // same id would then be worn for the whole machine the moment it is made.
        if read_focus(dirs).as_deref() == Some(self.id.as_str()) {
            write_focus(dirs, None)
                .with_context(|| format!("removed hat `{}` but not the focus", self.id))?;
        }

        if purge && let Some(state_dir) = &self.state_dir {
            // `remove_dir_all` does not follow symbolic links, so only what is inside the
            // state directory goes.
            match fs::remove_dir_all(state_dir) {
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                result => result.with_context(|| {
                    format!(
                        "removed hat `{}` but failed to delete {}",
                        self.id,
                        state_dir.display()
                    )
                })?,
            }
        }
        Ok(())
    }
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

/// Lists the hat files in `hats/`, sorted by name. A missing directory is an empty list.
pub fn hat_files(dirs: &Dirs) -> Result<Vec<PathBuf>> {
    let dir = dirs.hats_dir();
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

/// The result of [`load_all`]: the hats that are valid and the files that are not.
#[derive(Debug, Default)]
pub struct Loaded {
    /// Sorted by id.
    pub hats: Vec<Hat>,
    /// One error per file that could not be loaded.
    pub errors: Vec<anyhow::Error>,
}

/// Loads every hat file. One invalid file does not hide the others: the hook runs on every
/// prompt and has to keep working while a file is being edited.
pub fn load_all(dirs: &Dirs) -> Result<Loaded> {
    let mut loaded = Loaded::default();
    for file in hat_files(dirs)? {
        match Hat::load(&file, dirs) {
            Ok(hat) => loaded.hats.push(hat),
            Err(err) => loaded.errors.push(err),
        }
    }
    Ok(loaded)
}

/// Which resolution rule picked a hat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum Source {
    /// `HAT_PIN` is set in the shell.
    Pin,
    /// A `.hat.toml` in the current directory or an ancestor names the hat.
    Marker { file: PathBuf },
    /// A `[match].paths` entry is the longest prefix of the current directory.
    Path { prefix: PathBuf },
    /// Nothing more specific applies and this is the focus hat, worn for the whole machine.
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

/// A hat and the rule that picked it. It borrows the hat from the loaded list.
#[derive(Debug)]
pub struct Resolution<'a> {
    pub hat: &'a Hat,
    pub source: Source,
}

/// Picks the hat for a shell: the pin, then a `.hat.toml`, then the longest path prefix,
/// then the focus hat.
///
/// `pinned` is the value of `HAT_PIN` and `focus` is what [`read_focus`] returned.
/// `Ok(None)` means no hat applies.
pub fn resolve<'a>(
    hats: &'a [Hat],
    cwd: &Path,
    pinned: Option<&str>,
    focus: Option<&str>,
) -> Result<Option<Resolution<'a>>> {
    if let Some(id) = pinned {
        // A pin outlives the hat it names when the hat is removed, so the error says how
        // to drop it.
        let hat = find(hats, id).with_context(|| {
            format!("{PIN_VAR} names unknown hat `{id}`; `hat off` removes the pin")
        })?;
        return Ok(Some(Resolution {
            hat,
            source: Source::Pin,
        }));
    }

    if let Some(file) = find_marker(cwd) {
        let id = read_marker(&file)?;
        let hat = find(hats, &id)
            .with_context(|| format!("{} names unknown hat `{id}`", file.display()))?;
        return Ok(Some(Resolution {
            hat,
            source: Source::Marker { file },
        }));
    }

    if let Some(resolution) = longest_prefix(hats, cwd)? {
        return Ok(Some(resolution));
    }

    // The focus is ambient: it was set once, for every shell. A focus that names a hat that
    // no longer exists is ignored, where a stale pin or marker is an error.
    Ok(focus.and_then(|id| find(hats, id)).map(|hat| Resolution {
        hat,
        source: Source::Focus,
    }))
}

/// Looks a hat up by id.
pub fn find<'a>(hats: &'a [Hat], id: &str) -> Option<&'a Hat> {
    hats.iter().find(|hat| hat.id == id)
}

/// Returns the nearest `.hat.toml`, looking in `cwd` and then in each ancestor.
fn find_marker(cwd: &Path) -> Option<PathBuf> {
    cwd.ancestors()
        .map(|dir| dir.join(MARKER_FILE))
        .find(|file| file.is_file())
}

/// Reads the hat id from a `.hat.toml`.
///
/// The file comes from a repository, so it is untrusted: any key other than `hat` is an
/// error.
fn read_marker(file: &Path) -> Result<String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Marker {
        hat: String,
    }

    let text =
        fs::read_to_string(file).with_context(|| format!("failed to read {}", file.display()))?;
    let marker: Marker =
        toml::from_str(&text).with_context(|| format!("invalid {}", file.display()))?;
    Ok(marker.hat)
}

fn longest_prefix<'a>(hats: &'a [Hat], cwd: &Path) -> Result<Option<Resolution<'a>>> {
    let matches: Vec<(&Hat, &PathBuf)> = hats
        .iter()
        .flat_map(|hat| hat.paths.iter().map(move |path| (hat, path)))
        .filter(|(_, path)| cwd.starts_with(path))
        .collect();

    // Every match is a prefix of `cwd`, so the one with the most components is the longest and
    // two matches of the same length are the same path.
    let Some(&(hat, prefix)) = matches
        .iter()
        .max_by_key(|(_, path)| path.components().count())
    else {
        return Ok(None);
    };

    if let Some((other, _)) = matches
        .iter()
        .find(|(other, path)| *path == prefix && other.id != hat.id)
    {
        bail!(
            "hats `{}` and `{}` both match {}; remove the path from one of them",
            hat.id,
            other.id,
            prefix.display()
        );
    }

    Ok(Some(Resolution {
        hat,
        source: Source::Path {
            prefix: prefix.clone(),
        },
    }))
}
