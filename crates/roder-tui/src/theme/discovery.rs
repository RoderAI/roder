//! Theme file discovery.
//!
//! Scans configured directories for `*.css`, deduplicating by basename so a
//! project-local override wins over a user-global file. The active theme is
//! selected by the `RODER_THEME` environment variable (handy for
//! development), the picker's persisted state, or `[tui.theme] active` in
//! `~/.roder/config.toml`.

use std::fs;
use std::path::{Path, PathBuf};

fn roder_data_dir() -> Option<PathBuf> {
    std::env::var_os("RODER_DATA_DIR")
        .or_else(|| std::env::var_os("RODER_CONFIG_DIR"))
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".roder")))
}

use super::overrides::ThemeOverrides;

#[derive(Debug, Clone)]
pub struct ThemeEntry {
    pub id: String,
    pub display_name: String,
    pub path: PathBuf,
}

/// Default directory list, expanded with `~`.
///
/// Package-provided theme directories (roadmap phase 93) come first so that
/// user, project, and bundled themes shadow package themes on basename
/// collisions — `discover_themes` lets later directories win.
pub fn default_directories() -> Vec<PathBuf> {
    directories_for(Some(Path::new("")))
}

pub(crate) fn directories_for(project: Option<&Path>) -> Vec<PathBuf> {
    use roder_config::packages::{PackagePaths, package_theme_dirs};
    let mut out = package_theme_dirs(&PackagePaths::standard(project));
    if let Some(dir) = roder_data_dir() {
        out.push(dir.join("themes"));
    }
    if let Some(root) = project {
        out.push(root.join(".roder/themes"));
        out.push(root.join("themes"));
    }
    out
}

/// Flash ships fallback themes for local and SSH projects. Package, user and
/// project stylesheets with the same name take precedence.
pub fn flash_directories(project: Option<&Path>) -> Vec<PathBuf> {
    let mut directories = directories_for(project);
    if let Ok(executable) = std::env::current_exe()
        && let Some(themes) = flash_theme_dir(&executable)
    {
        directories.insert(0, themes);
    }
    directories
}

fn flash_theme_dir(executable: &Path) -> Option<PathBuf> {
    let directory = executable.parent()?;
    if directory.ends_with("Contents/MacOS") {
        return Some(directory.parent()?.join("Resources/themes"));
    }
    #[cfg(any(target_os = "linux", windows))]
    if directory.ends_with("bin") {
        let themes = directory.parent()?.join("Resources/themes");
        if themes.is_dir() {
            return Some(themes);
        }
    }
    // An unbundled development binary can run from any workspace.
    if cfg!(debug_assertions) {
        return Some(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()?
                .parent()?
                .join("themes"),
        );
    }
    None
}

pub fn discover_themes(directories: &[PathBuf]) -> Vec<ThemeEntry> {
    let mut entries: Vec<ThemeEntry> = Vec::new();
    for dir in directories {
        let Ok(read) = fs::read_dir(dir) else {
            continue;
        };
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("css") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let id = stem.to_string();
            if let Some(existing) = entries.iter_mut().find(|e| e.id == id) {
                // Later directory wins.
                existing.path = path.clone();
            } else {
                entries.push(ThemeEntry {
                    id: id.clone(),
                    display_name: id,
                    path,
                });
            }
        }
    }
    entries.sort_by(|a, b| a.id.cmp(&b.id));
    entries
}

/// Theme pinned by environment: `RODER_THEME`, or the legacy misspelled
/// `ROADER_THEME` that earlier releases documented.
pub fn env_theme() -> Option<String> {
    ["RODER_THEME", "ROADER_THEME"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .map(|value| value.trim().to_string())
        .find(|value| !value.is_empty())
}

/// `[tui.theme] active` from `~/.roder/config.toml` (or `$RODER_CONFIG_DIR`).
pub fn configured_active_theme() -> Option<String> {
    let dir = std::env::var_os("RODER_CONFIG_DIR")
        .or_else(|| std::env::var_os("RODER_DATA_DIR"))
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".roder")))?;
    let contents = fs::read_to_string(dir.join("config.toml")).ok()?;
    configured_active_theme_from(&contents)
}

fn configured_active_theme_from(contents: &str) -> Option<String> {
    let value = toml::from_str::<toml::Value>(contents).ok()?;
    let active = value.get("tui")?.get("theme")?.get("active")?.as_str()?;
    let active = active.trim();
    (!active.is_empty()).then(|| active.to_string())
}

/// Resolve the active theme. Order:
/// 1. `RODER_THEME` (or legacy `ROADER_THEME`) env var (basename, no extension).
/// 2. The persisted `~/.roder/state.toml` `[tui].active_theme` value.
/// 3. The `config_active` argument (typically read from config).
/// 4. `"default"` if discoverable, else `None`.
pub fn active_theme<'a>(
    entries: &'a [ThemeEntry],
    config_active: Option<&str>,
) -> Option<&'a ThemeEntry> {
    let preferred = env_theme();
    let persisted = super::state::read_active_theme();
    let want = preferred
        .as_deref()
        .or(persisted.as_deref())
        .or(config_active)
        .unwrap_or("default");
    entries
        .iter()
        .find(|e| e.id == want)
        .or_else(|| entries.iter().find(|e| e.id == "default"))
}

pub fn load_overrides(path: &Path) -> Option<ThemeOverrides> {
    let css = fs::read_to_string(path).ok()?;
    ThemeOverrides::from_css(&css).ok()
}

/// End-to-end: discover, pick active, parse. Returns `None` if anything fails;
/// callers should fall back to the compiled-in defaults.
pub fn load_active_theme(
    directories: &[PathBuf],
    config_active: Option<&str>,
) -> Option<ThemeOverrides> {
    let entries = discover_themes(directories);
    let entry = active_theme(&entries, config_active)?;
    load_overrides(&entry.path)
}

/// Look up a theme by id across the configured directories and parse it. This
/// is the entry point the command palette uses for a live switch — it bypasses
/// env-var/state-file resolution and loads exactly what the user picked.
pub fn load_theme_by_id(directories: &[PathBuf], id: &str) -> Option<ThemeOverrides> {
    let entries = discover_themes(directories);
    let entry = entries.iter().find(|e| e.id == id)?;
    load_overrides(&entry.path)
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "roder-theme-discovery-{label}-{}-{nanos}",
            std::process::id()
        ))
    }

    #[test]
    fn flash_bundle_resolves_themes_relative_to_its_executable() {
        let contents = Path::new("/Applications/Roder Flash.app/Contents");
        assert_eq!(
            flash_theme_dir(&contents.join("MacOS/roder-gpui")),
            Some(contents.join("Resources/themes"))
        );
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn portable_flash_discovers_extracted_themes() {
        let root = unique_temp_dir("portable-flash");
        let themes = root.join("Resources/themes");
        std::fs::create_dir_all(&themes).unwrap();
        assert_eq!(flash_theme_dir(&root.join("bin/roder-gpui")), Some(themes));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[cfg(debug_assertions)]
    fn flash_development_themes_precede_the_local_and_ssh_search_paths() {
        let root = unique_temp_dir("flash");
        for project in [Some(root.as_path()), None] {
            let directories = flash_directories(project);
            assert_eq!(directories[1..], directories_for(project));
            assert!(directories[0].join("default.css").is_file());
            assert!(directories[0].join("light.css").is_file());
        }
    }

    #[test]
    fn user_theme_shadows_package_theme_with_same_basename() {
        // Mirrors the default_directories() ordering: package dirs first,
        // user dir later, so the user copy wins on basename collisions while
        // package-only themes still surface.
        let package_dir = unique_temp_dir("package");
        let user_dir = unique_temp_dir("user");
        fs::create_dir_all(&package_dir).unwrap();
        fs::create_dir_all(&user_dir).unwrap();
        fs::write(
            package_dir.join("aurora.css"),
            ":root { --accent: #ff0000; }",
        )
        .unwrap();
        fs::write(
            package_dir.join("pkg-only.css"),
            ":root { --accent: #00ff00; }",
        )
        .unwrap();
        fs::write(user_dir.join("aurora.css"), ":root { --accent: #0000ff; }").unwrap();

        let entries = discover_themes(&[package_dir.clone(), user_dir.clone()]);

        let aurora = entries
            .iter()
            .find(|entry| entry.id == "aurora")
            .expect("colliding theme discovered");
        assert_eq!(aurora.path, user_dir.join("aurora.css"));
        let pkg_only = entries
            .iter()
            .find(|entry| entry.id == "pkg-only")
            .expect("package-only theme discovered");
        assert_eq!(pkg_only.path, package_dir.join("pkg-only.css"));

        let _ = fs::remove_dir_all(&package_dir);
        let _ = fs::remove_dir_all(&user_dir);
    }

    #[test]
    fn default_directories_keep_user_project_and_bundled_dirs_last() {
        // Must not panic with no packages installed. Package dirs (possibly
        // none) are prepended, so the shadowing tail keeps its order:
        // data-dir themes, then .roder/themes, then the repo themes/.
        let dirs = default_directories();
        assert!(dirs.len() >= 2);
        assert_eq!(dirs.last(), Some(&PathBuf::from("themes")));
        let project = PathBuf::from(".roder/themes");
        let project_pos = dirs
            .iter()
            .position(|dir| dir == &project)
            .expect(".roder/themes present");
        assert_eq!(project_pos, dirs.len() - 2);
    }
}

#[cfg(test)]
mod config_theme_tests {
    use super::configured_active_theme_from;

    #[test]
    fn reads_tui_theme_active_from_config() {
        let toml = "[tui.theme]\nactive = \"midnight\"\n";
        assert_eq!(
            configured_active_theme_from(toml).as_deref(),
            Some("midnight")
        );
    }

    #[test]
    fn ignores_missing_or_blank_theme() {
        assert_eq!(
            configured_active_theme_from("[tui]\nspinner = \"dots\"\n"),
            None
        );
        assert_eq!(
            configured_active_theme_from("[tui.theme]\nactive = \" \"\n"),
            None
        );
        assert_eq!(configured_active_theme_from("not toml ["), None);
    }
}
