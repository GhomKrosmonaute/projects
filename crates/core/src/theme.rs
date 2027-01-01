//! What the interface looks like. In a file of its own, in the shared folder when there is one:
//! the other computers follow. The interface gives a meaning to the values and has the defaults.

use crate::settings::Settings;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::ErrorKind::NotFound;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    /// One of the themes of the interface, its first one when missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_font: Option<String>,
    /// In pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_size: Option<f32>,
    /// These three multiply the size of everything, the spacings and the rounding of corners.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounding: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<Wallpaper>,
    /// By theme, then by role: going back to a theme finds its colors again.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub colors: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wallpaper {
    /// Name of the copy kept next to the theme: a path would mean nothing on another computer.
    pub file: String,
    /// From 0, hidden, to 1.
    pub opacity: f32,
    /// In pixels.
    pub blur: f32,
}

const MAX_BYTES: u64 = 25 << 20;

fn file(dir: &Path) -> PathBuf {
    dir.join("theme.toml")
}

fn image(dir: &Path, name: &str) -> Result<PathBuf> {
    let plain = !name.is_empty() && !name.contains("..") && name.chars().all(|c| c.is_ascii_alphanumeric() || "-.".contains(c));
    ensure!(plain, "invalid wallpaper name");
    Ok(dir.join("wallpapers").join(name))
}

/// Only what every web view can show, whatever the file is called.
fn extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("webp"),
        _ => None,
    }
}

fn read(dir: &Path) -> Result<Option<Theme>> {
    let path = file(dir);
    match std::fs::read_to_string(&path) {
        Ok(s) => Ok(Some(toml::from_str(&s).with_context(|| format!("invalid theme in {}", path.display()))?)),
        Err(e) if e.kind() == NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(path.parent().context("invalid path")?)?;
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).with_context(|| format!("cannot write {}", tmp.display()))?;
    Ok(std::fs::rename(tmp, path)?)
}

/// Where the theme is: the shared folder, else next to the settings.
pub fn dir(settings_file: &Path) -> Result<PathBuf> {
    let shared = Settings::load(settings_file)?.shared;
    Ok(shared.unwrap_or(settings_file.parent().context("invalid path")?.into()))
}

pub fn load(dir: &Path) -> Result<Theme> {
    Ok(read(dir)?.unwrap_or_default())
}

pub fn save(dir: &Path, theme: &Theme) -> Result<()> {
    let before = read(dir).ok().flatten().and_then(|t| t.wallpaper).map(|w| w.file);
    write(&file(dir), toml::to_string_pretty(theme)?.as_bytes())?;
    // Our own copy, that nothing shows any more.
    if let Some(old) = before.filter(|b| theme.wallpaper.as_ref().is_none_or(|w| w.file != *b)) {
        let _ = std::fs::remove_file(image(dir, &old)?);
    }
    Ok(())
}

/// Copies an image next to the theme. Gives the name to put in it.
pub fn add_wallpaper(dir: &Path, source: &Path) -> Result<String> {
    let size = std::fs::metadata(source).with_context(|| format!("cannot read {}", source.display()))?.len();
    ensure!(size <= MAX_BYTES, "this image is too big: {} MB, {} at most", size >> 20, MAX_BYTES >> 20);
    let bytes = std::fs::read(source)?;
    let ext = extension(&bytes).context("this file is not a PNG, JPEG, WebP or GIF image")?;
    let name = format!("{}.{ext}", uuid::Uuid::new_v4());
    write(&image(dir, &name)?, &bytes)?;
    Ok(name)
}

pub fn wallpaper(dir: &Path, name: &str) -> Result<Vec<u8>> {
    std::fs::read(image(dir, name)?).context("the wallpaper has not reached this computer yet")
}

/// Changes when the theme does, or when its image arrives after it.
pub fn version(dir: &Path) -> Option<(String, bool)> {
    let text = std::fs::read_to_string(file(dir)).ok()?;
    let image = toml::from_str::<Theme>(&text).ok()?.wallpaper.and_then(|w| image(dir, &w.file).ok());
    Some((text, image.is_some_and(|i| i.is_file())))
}

/// Brings the theme along when sharing starts or stops. One already in the shared folder wins, as for the settings.
pub fn follow(from: &Path, to: &Path, to_shared: bool) -> Result<()> {
    let Some(theme) = read(from)?.filter(|_| from != to) else { return Ok(()) };
    if to_shared && file(to).exists() {
        return Ok(());
    }
    if let Some(w) = &theme.wallpaper
        && let Ok(bytes) = wallpaper(from, &w.file) {
            write(&image(to, &w.file)?, &bytes)?;
        }
    save(to, &theme)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wallpaper_travels_with_the_theme() {
        let tmp = tempfile::tempdir().unwrap();
        let (one, two, drive) = (tmp.path().join("one"), tmp.path().join("two"), tmp.path().join("drive"));
        assert_eq!(load(&one).unwrap(), Theme::default());
        let picture = tmp.path().join("holiday.jpeg");
        std::fs::write(&picture, b"not an image").unwrap();
        assert!(add_wallpaper(&one, &picture).is_err());
        std::fs::write(&picture, b"\x89PNG....").unwrap();

        let with = |file: String| Theme {
            base: Some("paper".into()),
            zoom: Some(1.1),
            wallpaper: Some(Wallpaper { file, opacity: 0.3, blur: 0.0 }),
            colors: [("paper".into(), [("accent".into(), "#ff0000".into())].into())].into(),
            ..Theme::default()
        };
        let first = with(add_wallpaper(&one, &picture).unwrap());
        save(&one, &first).unwrap();
        follow(&one, &drive, true).unwrap();
        assert_eq!(load(&drive).unwrap(), first);
        assert_eq!(wallpaper(&drive, &first.wallpaper.as_ref().unwrap().file).unwrap(), b"\x89PNG....");

        // The second computer takes the shared one, and keeps it when it stops.
        save(&two, &Theme { base: Some("forest".into()), ..Theme::default() }).unwrap();
        follow(&two, &drive, true).unwrap();
        assert_eq!(load(&drive).unwrap(), first);
        follow(&drive, &two, false).unwrap();
        assert_eq!(load(&two).unwrap(), first);

        // A new image replaces the copy of the previous one, never the original.
        let before = version(&drive);
        save(&drive, &with(add_wallpaper(&drive, &picture).unwrap())).unwrap();
        assert_ne!(version(&drive), before);
        assert_eq!(std::fs::read_dir(drive.join("wallpapers")).unwrap().count(), 1);
        assert!(picture.exists());
        assert!(wallpaper(&drive, "../theme.toml").is_err());
    }
}
