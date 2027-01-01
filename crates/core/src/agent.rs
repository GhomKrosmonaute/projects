use crate::process::{RunOptions, run};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const SCHEMA: u32 = 1;

const BUILTIN: &[&str] = &[
    include_str!("../agents/claude.toml"),
    include_str!("../agents/agy.toml"),
    include_str!("../agents/codex.toml"),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentDef {
    pub schema: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub icon: Option<String>,
    /// `#rrggbb`, to recognize the agent at a glance.
    #[serde(default)]
    pub color: Option<String>,
    pub launch: Launch,
    #[serde(default)]
    pub trust: Option<Trust>,
    #[serde(default)]
    pub resume: Option<Resume>,
    #[serde(default)]
    pub discover: Option<Discover>,
    #[serde(default)]
    pub transcript: Option<Transcript>,
    #[serde(default)]
    pub quota: Option<Quota>,
    #[serde(default)]
    pub models: Models,
    #[serde(default)]
    pub headless: Option<Headless>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Launch {
    pub command: Vec<String>,
    pub skip_permissions_args: Vec<String>,
    #[serde(default)]
    pub model_args: Vec<String>,
    #[serde(default)]
    pub prompt_args: Vec<String>,
    /// Lets us choose the session id. Without it, `discover` finds the id afterwards.
    #[serde(default)]
    pub session_args: Vec<String>,
    #[serde(default)]
    pub unset_env: Vec<String>,
    /// Makes the agent react to the mouse in its terminal. The user can turn it off.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub mouse_env: BTreeMap<String, String>,
}

/// "Do you trust this folder?" menu, which agents show even when permissions are skipped.
/// It is answered only for projects the user approved in the app.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trust {
    /// Matches the screen while the menu is open.
    pub pattern: String,
    /// Matches the screen when the accepting choice is highlighted.
    pub selected: String,
    /// Moves to the next choice.
    pub next: String,
    pub accept: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resume {
    pub args: Vec<String>,
}

/// How to learn the session id of an agent that chooses it itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Discover {
    Log(DiscoverLog),
    History(DiscoverHistory),
}

/// A log file of our own for each launch, so parallel sessions cannot be confused.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscoverLog {
    pub log_args: Vec<String>,
    /// Regex with an `id` group. An optional `known` group tells that the session already has a past.
    pub pattern: String,
    /// The last match counts, for as long as the agent runs: it may change session by itself (`/clear`).
    #[serde(default)]
    pub follow: bool,
}

/// JSON-lines files in which a line links a working directory to a session id.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscoverHistory {
    pub glob: String,
    pub cwd: String,
    pub id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transcript {
    pub glob: String,
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleEvent {
    User,
    Assistant,
    TurnEnd,
    Exhausted,
}

/// Every matching rule emits its event, except that `exhausted` stops at itself.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub event: RuleEvent,
    /// JSON pointer -> expected value.
    pub when: BTreeMap<String, serde_json::Value>,
    /// JSON pointers that must be missing, null, false or empty.
    #[serde(default)]
    pub absent: Vec<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub reset: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quota {
    /// Without `windows` or `pattern`, it must print the standard `QuotaStatus` JSON.
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub stdin: Vec<String>,
    /// Keep only the first output line matching this, then stop the process.
    #[serde(default)]
    pub until: Option<String>,
    /// Pointer to the text on which `pattern` runs, if the output is JSON.
    #[serde(default)]
    pub text: Option<String>,
    /// Named groups: `name`, `used`, `reset`.
    #[serde(default)]
    pub pattern: Option<String>,
    /// Pointer to the windows; `*` goes through arrays and objects.
    #[serde(default)]
    pub windows: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub used_percent: Option<String>,
    #[serde(default)]
    pub remaining_fraction: Option<String>,
    #[serde(default)]
    pub reset: Option<String>,
    /// First entry whose `model` matches decides which windows count.
    #[serde(default)]
    pub scopes: Vec<Scope>,
    /// Looked up on the terminal screen.
    #[serde(default)]
    pub exhausted_patterns: Vec<String>,
    #[serde(default)]
    pub reset_pattern: Option<String>,
    #[serde(default = "default_retry")]
    pub retry_after_secs: u64,
}

fn default_retry() -> u64 {
    1800
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub model: String,
    pub window: String,
}

/// The names this agent gives to its models. Everything is optional.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Models {
    /// Equivalent models across agents: a conversation keeps its level when another agent takes over.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub low: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub medium: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub high: Option<String>,
    /// Other models to offer.
    pub others: Vec<String>,
    /// Prints every available model.
    pub list_command: Vec<String>,
    /// Finds them in that output. Named groups: `id` and, optionally, `name`.
    pub list_pattern: Option<String>,
    /// Typed in the running agent to change its model, one key sequence after the other.
    /// When empty, the session is stopped and resumed with the new model.
    pub switch: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Low,
    Medium,
    High,
}

impl Level {
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.name() == s)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Model {
    pub id: String,
    pub name: String,
}

/// One question, one answer on the standard output: completion, commit messages.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Headless {
    /// `{prompt}` and `{model}`, which is the `low` one unless the user chose another.
    pub command: Vec<String>,
    #[serde(default = "default_timeout")]
    pub timeout_secs: u64,
}

fn default_timeout() -> u64 {
    12
}

/// What to start: a new session or a known one, with or without a prompt.
#[derive(Debug, Clone, Default)]
pub struct LaunchRequest {
    pub model: Option<String>,
    pub prompt: Option<String>,
    pub session_id: Option<String>,
    pub resume: bool,
    /// For agents whose session id is read from a log.
    pub log_file: Option<String>,
}

impl AgentDef {
    pub fn parse(source: &str) -> Result<Self> {
        let def: Self = toml::from_str(source)?;
        def.validate()?;
        Ok(def)
    }

    fn validate(&self) -> Result<()> {
        if self.schema != SCHEMA {
            bail!("agent '{}': unsupported schema {}", self.id, self.schema);
        }
        if self.id.is_empty() || !self.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            bail!("invalid agent id '{}'", self.id);
        }
        if let Some(c) = &self.color {
            let digits = c.strip_prefix('#').unwrap_or_default();
            if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
                bail!("agent '{}': color must look like #5865f2", self.id);
            }
        }
        if self.launch.command.first().is_none_or(String::is_empty) {
            bail!("agent '{}': launch.command is empty", self.id);
        }
        if self.launch.skip_permissions_args.iter().all(|a| a.trim().is_empty()) {
            bail!("agent '{}': launch.skip_permissions_args is required", self.id);
        }
        if let Some(t) = &self.trust {
            for p in [&t.pattern, &t.selected] {
                regex::Regex::new(p).with_context(|| format!("agent '{}': bad pattern", self.id))?;
            }
        }
        if let Some(Discover::Log(d)) = &self.discover {
            let re = regex::Regex::new(&d.pattern).with_context(|| format!("agent '{}': bad pattern", self.id))?;
            if re.capture_names().flatten().all(|n| n != "id") {
                bail!("agent '{}': discover.pattern needs an 'id' group", self.id);
            }
        }
        if let Some(p) = &self.models.list_pattern {
            let re = regex::Regex::new(p).with_context(|| format!("agent '{}': bad pattern", self.id))?;
            if re.capture_names().flatten().all(|n| n != "id") {
                bail!("agent '{}': models.list_pattern needs an 'id' group", self.id);
            }
        } else if !self.models.list_command.is_empty() {
            bail!("agent '{}': models.list_command needs models.list_pattern", self.id);
        }
        if let Some(h) = &self.headless {
            if h.command.iter().all(|a| !a.contains("{prompt}")) {
                bail!("agent '{}': headless.command needs {{prompt}}", self.id);
            }
            if self.models.low.is_none() && h.command.iter().any(|a| a.contains("{model}")) {
                bail!("agent '{}': headless.command uses {{model}}, so models.low is needed", self.id);
            }
        }
        if let Some(q) = &self.quota {
            let patterns = q.exhausted_patterns.iter().chain(&q.pattern).chain(&q.until).chain(&q.reset_pattern);
            for p in patterns.chain(q.scopes.iter().flat_map(|s| [&s.model, &s.window])) {
                regex::Regex::new(p).with_context(|| format!("agent '{}': bad pattern", self.id))?;
            }
        }
        Ok(())
    }

    pub fn installed(&self) -> bool {
        which::which(&self.launch.command[0]).is_ok()
    }

    fn level(&self, level: Level) -> Option<&String> {
        match level {
            Level::Low => self.models.low.as_ref(),
            Level::Medium => self.models.medium.as_ref(),
            Level::High => self.models.high.as_ref(),
        }
        .filter(|m| !m.is_empty())
    }

    /// The agent's own name for a model chosen by level or by name. None: whatever the agent uses by itself.
    pub fn model(&self, wanted: Option<&str>) -> Option<String> {
        let wanted = wanted.filter(|w| !w.is_empty())?;
        Level::parse(wanted).map_or_else(|| Some(wanted.into()), |l| self.level(l).cloned())
    }

    /// The level of a choice, so that another agent can offer the same.
    pub fn level_of(&self, wanted: &str) -> Option<Level> {
        Level::parse(wanted).or_else(|| Level::ALL.into_iter().find(|l| self.level(*l).is_some_and(|m| m == wanted)))
    }

    /// Every model the agent can use, asked to the agent itself when it can tell.
    pub fn list_models(&self) -> Result<Vec<Model>> {
        let named = |id: &String| Model { id: id.clone(), name: id.clone() };
        let levels = Level::ALL.into_iter().filter_map(|l| self.level(l));
        let mut found = vec![];
        if let (Some(p), false) = (&self.models.list_pattern, self.models.list_command.is_empty()) {
            let opts = RunOptions { unset_env: &self.launch.unset_env, ..Default::default() };
            let out = run(&self.models.list_command, Duration::from_secs(20), opts)?;
            for c in regex::Regex::new(p)?.captures_iter(&out) {
                let Some(id) = c.name("id").map(|m| m.as_str().to_owned()) else { continue };
                let name = c.name("name").map_or_else(|| id.clone(), |m| m.as_str().to_owned());
                found.push(Model { id, name });
            }
            anyhow::ensure!(!found.is_empty(), "{} listed no model", self.name);
        }
        found.extend(levels.chain(&self.models.others).map(named));
        let mut seen = std::collections::BTreeSet::new();
        found.retain(|m| seen.insert(m.id.clone()));
        Ok(found)
    }

    /// Full argument list. Skip-permissions arguments are always part of it.
    pub fn argv(&self, req: &LaunchRequest) -> Result<Vec<String>> {
        let mut argv = self.launch.command.clone();
        let mut add = |args: &[String], key: &str, value: &str| {
            argv.extend(args.iter().map(|a| a.replace(key, value)));
        };
        if req.resume {
            let resume = self.resume.as_ref().with_context(|| format!("{} cannot resume", self.name))?;
            let id = req.session_id.as_deref().context("resume without a session id")?;
            add(&resume.args, "{session_id}", id);
        } else if let Some(id) = &req.session_id {
            add(&self.launch.session_args, "{session_id}", id);
        }
        add(&self.launch.skip_permissions_args, "", "");
        if let (Some(Discover::Log(d)), Some(log)) = (&self.discover, &req.log_file) {
            add(&d.log_args, "{log_file}", log);
        }
        if let Some(model) = &req.model {
            add(&self.launch.model_args, "{model}", model);
        }
        if let Some(prompt) = &req.prompt {
            if self.launch.prompt_args.is_empty() {
                bail!("{} does not accept an initial prompt", self.name);
            }
            add(&self.launch.prompt_args, "{prompt}", prompt);
        }
        Ok(argv)
    }
}

#[derive(Debug, Default)]
pub struct Registry {
    pub agents: BTreeMap<String, AgentDef>,
    /// Broken user files: reported, never fatal.
    pub errors: Vec<(PathBuf, String)>,
}

impl Registry {
    pub fn builtin() -> Self {
        let agents = BUILTIN
            .iter()
            .map(|s| AgentDef::parse(s).expect("built-in agent definition"))
            .map(|d| (d.id.clone(), d))
            .collect();
        Self { agents, errors: vec![] }
    }

    /// Built-ins, then user files, which replace a built-in having the same id.
    pub fn load(user_dir: &Path) -> Self {
        let mut reg = Self::builtin();
        let Ok(entries) = std::fs::read_dir(user_dir) else { return reg };
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths.into_iter().filter(|p| p.extension().is_some_and(|e| e == "toml")) {
            match std::fs::read_to_string(&path).map_err(Into::into).and_then(|s| AgentDef::parse(&s)) {
                Ok(def) => {
                    reg.agents.insert(def.id.clone(), def);
                }
                Err(e) => reg.errors.push((path, format!("{e:#}"))),
            }
        }
        reg
    }

    /// Agents whose command exists on this computer.
    pub fn installed(&self) -> Vec<String> {
        self.agents.values().filter(|d| d.installed()).map(|d| d.id.clone()).collect()
    }

    pub fn is_builtin(id: &str) -> bool {
        Self::builtin().agents.contains_key(id)
    }

    /// Files of `user_dir` that define `id`; their name is free.
    fn files_of(user_dir: &Path, id: &str) -> Vec<PathBuf> {
        let entries = std::fs::read_dir(user_dir).into_iter().flatten().flatten().map(|e| e.path());
        let defines = |p: &PathBuf| {
            p.extension().is_some_and(|e| e == "toml")
                && std::fs::read_to_string(p).ok().and_then(|s| AgentDef::parse(&s).ok()).is_some_and(|d| d.id == id)
        };
        entries.filter(defines).collect()
    }

    pub fn is_custom(user_dir: &Path, id: &str) -> bool {
        !Self::files_of(user_dir, id).is_empty()
    }

    /// Text of the definition in use, comments included.
    pub fn source(user_dir: &Path, id: &str) -> Result<String> {
        // `load` reads in name order and the last one wins.
        if let Some(path) = Self::files_of(user_dir, id).into_iter().max() {
            return Ok(std::fs::read_to_string(path)?);
        }
        let own = |s: &&&str| AgentDef::parse(s).is_ok_and(|d| d.id == id);
        Ok(BUILTIN.iter().find(own).with_context(|| format!("unknown agent '{id}'"))?.to_string())
    }

    pub fn save(user_dir: &Path, source: &str) -> Result<AgentDef> {
        let def = AgentDef::parse(source)?;
        std::fs::create_dir_all(user_dir)?;
        let path = Self::files_of(user_dir, &def.id).into_iter().max();
        let path = path.unwrap_or_else(|| user_dir.join(format!("{}.toml", def.id)));
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, source)?;
        std::fs::rename(tmp, path)?;
        Ok(def)
    }

    /// A built-in agent goes back to its original definition.
    pub fn delete(user_dir: &Path, id: &str) -> Result<()> {
        Self::files_of(user_dir, id).into_iter().try_for_each(|p| Ok(std::fs::remove_file(p)?))
    }

    /// In the shared folder once there is one, so that every computer has the same agents.
    pub fn user_dir() -> Option<PathBuf> {
        let settings = crate::settings::Settings::path().and_then(|p| crate::settings::Settings::load(&p));
        match settings.ok().and_then(|s| s.shared) {
            Some(dir) => Some(crate::sync::Shared::new(dir).agents_dir()),
            None => Self::local_dir(),
        }
    }

    pub fn local_dir() -> Option<PathBuf> {
        Some(dirs::config_dir()?.join("ghom-projects").join("agents"))
    }

    pub fn get(&self, id: &str) -> Result<&AgentDef> {
        self.agents.get(id).with_context(|| format!("unknown agent '{id}'"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_are_edited_as_text() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("agents");
        for def in Registry::builtin().agents.values() {
            // What a form writes back is a valid definition.
            AgentDef::parse(&toml::to_string_pretty(def).unwrap()).unwrap();
        }
        let source = Registry::source(&dir, "claude").unwrap();
        assert!(source.contains("# "), "comments are kept");
        Registry::save(&dir, &source.replace("Claude Code\"", "Mine\"")).unwrap();
        assert_eq!(Registry::load(&dir).agents["claude"].name, "Mine");
        assert!(Registry::save(&dir, "id = 'x'").is_err());
        Registry::delete(&dir, "claude").unwrap();
        assert_eq!(Registry::load(&dir).agents["claude"].name, "Claude Code");
    }

    #[test]
    fn claude_hook_is_valid_json() {
        let def = &Registry::builtin().agents["claude"];
        let req = LaunchRequest { log_file: Some("/tmp/a b.log".into()), ..Default::default() };
        let argv = def.argv(&req).unwrap();
        let at = argv.iter().position(|a| a == "--settings").unwrap();
        let settings: serde_json::Value = serde_json::from_str(&argv[at + 1]).unwrap();
        assert_eq!(settings["hooks"]["SessionStart"][0]["hooks"][0]["command"], "cat >> \"/tmp/a b.log\"");
    }

    #[test]
    fn skip_permissions_is_always_there() {
        for def in Registry::builtin().agents.values() {
            for resume in [false, true] {
                let req = LaunchRequest { session_id: Some("s".into()), resume, ..Default::default() };
                let argv = def.argv(&req).unwrap();
                for arg in &def.launch.skip_permissions_args {
                    assert!(argv.contains(arg), "{}: {argv:?}", def.id);
                }
            }
        }
    }

    #[test]
    fn rejects_missing_skip_permissions() {
        let base = "schema=1\nid='x'\nname='X'\n[launch]\ncommand=['x']\n";
        assert!(AgentDef::parse(base).is_err());
        assert!(AgentDef::parse(&format!("{base}skip_permissions_args=[]")).is_err());
        assert!(AgentDef::parse(&format!("{base}skip_permissions_args=['--yes']")).is_ok());
    }

    #[test]
    fn prompt_stays_one_argument() {
        let reg = Registry::builtin();
        let prompt = "a; rm -rf \"$HOME\" {model}";
        let req = LaunchRequest { prompt: Some(prompt.into()), model: Some("m".into()), ..Default::default() };
        assert_eq!(reg.get("claude").unwrap().argv(&req).unwrap().last().unwrap(), prompt);
    }

    #[test]
    fn user_files_override_and_errors_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let ok = "schema=1\nid='agy'\nname='Mine'\n[launch]\ncommand=['x']\nskip_permissions_args=['-y']";
        std::fs::write(dir.path().join("a.toml"), ok).unwrap();
        std::fs::write(dir.path().join("b.toml"), "nope").unwrap();
        let reg = Registry::load(dir.path());
        assert_eq!(reg.get("agy").unwrap().name, "Mine");
        assert_eq!(reg.errors.len(), 1);
    }

    #[test]
    fn levels_have_a_name_for_every_builtin() {
        for def in Registry::builtin().agents.values() {
            for l in Level::ALL {
                let name = def.model(Some(l.name())).unwrap();
                assert_eq!(def.level_of(&name), Some(l), "{}", def.id);
            }
            assert_eq!(def.model(Some("exact")).as_deref(), Some("exact"));
            assert_eq!(def.model(None), None);
            assert_eq!(def.level_of("exact"), None);
        }
    }

    #[test]
    fn lists_models() {
        let base = "schema=1\nid='x'\nname='X'\n[launch]\ncommand=['x']\nskip_permissions_args=['-y']\n[models]\n";
        let def = AgentDef::parse(&format!("{base}low='a'\nothers=['b','a']")).unwrap();
        assert_eq!(def.list_models().unwrap().iter().map(|m| &*m.id).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(def.model(Some("high")), None, "an unknown level leaves the agent's default");
        let asks = format!("{base}list_command=['git','--version']\nlist_pattern='(?P<id>git) (?P<name>version)'");
        let found = AgentDef::parse(&asks).unwrap().list_models().unwrap();
        assert_eq!(found, [Model { id: "git".into(), name: "version".into() }]);
        assert!(AgentDef::parse(&format!("{base}list_command=['git']")).is_err());
        let headless = "[headless]\ncommand=['x','{prompt}','{model}']";
        assert!(AgentDef::parse(&format!("{base}{headless}")).is_err());
        assert!(AgentDef::parse(&format!("{base}low='a'\n{headless}")).is_ok());
    }

    #[test]
    fn colors_are_checked() {
        let base = "schema=1\nid='x'\nname='X'\n[launch]\ncommand=['x']\nskip_permissions_args=['-y']\n";
        assert!(AgentDef::parse(&format!("color='#5865f2'\n{base}")).is_ok());
        assert!(AgentDef::parse(&format!("color='red'\n{base}")).is_err());
    }
}
