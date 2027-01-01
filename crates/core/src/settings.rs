use crate::project::Project;
use crate::sync::Shared;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub agent: String,
    /// The agent's own default when missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// Preferred agent first, then the fallbacks. An empty list means "not chosen".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Orders {
    pub conversation: Vec<Choice>,
    pub completion: Vec<Choice>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Paths of this computer: never shared.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<PathBuf>,
    /// Folder synchronized with the user's other computers. The other settings then live there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared: Option<PathBuf>,
    /// "fr" or "en"; the system language when missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Agents whose terminal leaves the mouse alone.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mouse_off: Vec<String>,
    pub agents: Orders,
    /// By remote (`host/owner/repo`), or by path for a project without one. An empty list falls back on `agents`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub projects: BTreeMap<String, Orders>,
}

#[derive(Debug, Clone, Copy)]
pub enum Use {
    Conversation,
    Completion,
}

impl Settings {
    pub fn path() -> Result<PathBuf> {
        Ok(dirs::config_dir().context("no config directory")?.join("ghom-projects/settings.toml"))
    }

    /// A missing file means defaults, a broken one is an error: it must not be overwritten silently.
    /// Until the shared folder has settings, those of this computer stay in use.
    pub fn load(path: &Path) -> Result<Self> {
        let mut local: Self = read(path)?.unwrap_or_default();
        if let Some(shared) = local.shared.as_deref().map(Shared::new)
            && let Some(s) = read::<Self>(&shared.settings_file())? {
                (local.language, local.mouse_off, local.agents, local.projects) = (s.language, s.mouse_off, s.agents, s.projects);
            }
        Ok(local)
    }

    /// Order for a project: its own, else the global one, else every `available` agent.
    pub fn order(&self, project: &Project, purpose: Use, available: &[String]) -> Vec<Choice> {
        let pick = |o: &Orders| match purpose {
            Use::Conversation => o.conversation.clone(),
            Use::Completion => o.completion.clone(),
        };
        let keys = [project.remote.clone(), Some(project.path.to_string_lossy().into_owned())];
        let own = keys.iter().flatten().find_map(|k| self.projects.get(k).map(pick).filter(|l| !l.is_empty()));
        let chosen = own.or_else(|| Some(pick(&self.agents)).filter(|l| !l.is_empty()));
        chosen.unwrap_or_else(|| available.iter().map(|a| Choice { agent: a.clone(), model: None }).collect())
    }

    /// The first computer brings its preferences, the next ones take the shared ones, and stopping keeps them here.
    pub fn share(path: &Path, dir: Option<PathBuf>) -> Result<Self> {
        let mut s = Self::load(path)?;
        s.shared = dir;
        if let Some(dir) = &s.shared
            && let Some(t) = read::<Self>(&Shared::new(dir).settings_file())? {
                (s.language, s.mouse_off, s.agents, s.projects) = (t.language, t.mouse_off, t.agents, t.projects);
            }
        s.save(path)?;
        Ok(s)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let Some(shared) = self.shared.as_deref().map(Shared::new) else { return write(path, self) };
        let prefs = Self { workspaces: vec![], shared: None, ..self.clone() };
        write(&shared.settings_file(), &prefs)?;
        write(path, &Self { workspaces: self.workspaces.clone(), shared: self.shared.clone(), ..Self::default() })
    }
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(Some(toml::from_str(&s).with_context(|| format!("invalid settings in {}", path.display()))?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

fn write(path: &Path, settings: &Settings) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("invalid path")?)?;
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, toml::to_string_pretty(settings)?)?;
    Ok(std::fs::rename(tmp, path)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("x/settings.toml");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        let s = Settings { workspaces: vec!["/a".into()], language: Some("fr".into()), ..Default::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);
        std::fs::write(&path, "workspaces = 3").unwrap();
        assert!(Settings::load(&path).is_err());
    }

    #[test]
    fn preferences_go_to_the_shared_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let (one, two, drive) = (tmp.path().join("one.toml"), tmp.path().join("two.toml"), tmp.path().join("drive"));
        Settings { workspaces: vec!["/a".into()], language: Some("fr".into()), ..Default::default() }.save(&one).unwrap();
        // Shared for the first time: this computer's preferences go along.
        Settings::share(&one, Some(drive.clone())).unwrap();
        assert!(!std::fs::read_to_string(&one).unwrap().contains("language"));

        // Another computer keeps its paths and takes the shared preferences.
        Settings { workspaces: vec!["/b".into()], language: Some("en".into()), ..Default::default() }.save(&two).unwrap();
        let got = Settings::share(&two, Some(drive)).unwrap();
        assert_eq!((got.workspaces, got.language.as_deref()), (vec!["/b".into()], Some("fr")));
        // Stopping keeps them.
        Settings::share(&two, None).unwrap();
        assert_eq!(Settings::load(&two).unwrap().language.as_deref(), Some("fr"));
    }

    #[test]
    fn order_falls_back() {
        let choice = |a: &str| Choice { agent: a.into(), model: None };
        let names = |l: Vec<Choice>| l.into_iter().map(|c| c.agent).collect::<Vec<_>>();
        let project = |path: &str, remote: Option<&str>| Project {
            path: path.into(),
            name: String::new(),
            remote: remote.map(Into::into),
            branch: None,
        };
        let mut s = Settings::default();
        let get = |s: &Settings, p: &Project| names(s.order(p, Use::Conversation, &["x".into(), "y".into()]));
        let (p, q, r) = (project("/p", None), project("/q", None), project("/elsewhere", Some("h/me/r")));
        assert_eq!(get(&s, &p), ["x", "y"]);
        s.agents.conversation = vec![choice("y")];
        s.projects.insert("/p".into(), Orders { conversation: vec![choice("z")], completion: vec![] });
        s.projects.insert("h/me/r".into(), Orders { conversation: vec![choice("x")], completion: vec![] });
        assert_eq!((get(&s, &p), get(&s, &q), get(&s, &r)), (vec!["z".to_string()], vec!["y".to_string()], vec!["x".to_string()]));
        let tmp = tempfile::tempdir().unwrap();
        s.save(&tmp.path().join("s.toml")).unwrap();
        assert_eq!(Settings::load(&tmp.path().join("s.toml")).unwrap(), s);
    }
}
