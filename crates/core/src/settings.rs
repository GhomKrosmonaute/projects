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
    pub workspaces: Vec<PathBuf>,
    /// "fr" or "en"; the system language when missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    pub agents: Orders,
    /// By project path. An empty list falls back on `agents`.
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
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(s) => toml::from_str(&s).with_context(|| format!("invalid settings in {}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    /// Order for a project: its own, else the global one, else every `available` agent.
    pub fn order(&self, project: &Path, purpose: Use, available: &[String]) -> Vec<Choice> {
        let pick = |o: &Orders| match purpose {
            Use::Conversation => o.conversation.clone(),
            Use::Completion => o.completion.clone(),
        };
        let own = self.projects.get(&*project.to_string_lossy()).map(pick).filter(|l| !l.is_empty());
        let chosen = own.or_else(|| Some(pick(&self.agents)).filter(|l| !l.is_empty()));
        chosen.unwrap_or_else(|| available.iter().map(|a| Choice { agent: a.clone(), model: None }).collect())
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        std::fs::create_dir_all(path.parent().context("invalid path")?)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, toml::to_string_pretty(self)?)?;
        Ok(std::fs::rename(tmp, path)?)
    }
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
    fn order_falls_back() {
        let choice = |a: &str| Choice { agent: a.into(), model: None };
        let names = |l: Vec<Choice>| l.into_iter().map(|c| c.agent).collect::<Vec<_>>();
        let mut s = Settings::default();
        let get = |s: &Settings, p: &str| names(s.order(Path::new(p), Use::Conversation, &["x".into(), "y".into()]));
        assert_eq!(get(&s, "/p"), ["x", "y"]);
        s.agents.conversation = vec![choice("y")];
        s.projects.insert("/p".into(), Orders { conversation: vec![choice("z")], completion: vec![] });
        assert_eq!((get(&s, "/p"), get(&s, "/q")), (vec!["z".to_string()], vec!["y".to_string()]));
        let tmp = tempfile::tempdir().unwrap();
        s.save(&tmp.path().join("s.toml")).unwrap();
        assert_eq!(Settings::load(&tmp.path().join("s.toml")).unwrap(), s);
    }
}
