use super::{Choice, Target, Workspace};
use crate::theme::{GROUND, color};
use gpui::{Rgba, div, prelude::*, px, rgb};
use roder_tui::theme::{self, discovery};
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub(super) struct Theme {
    pub id: String,
    pub current: bool,
    name: String,
    colors: [Rgba; 3],
}

pub(super) struct Themes {
    directories: Vec<PathBuf>,
    items: Vec<Theme>,
}

impl Workspace {
    pub(super) fn themes(&self) -> Themes {
        let project = self
            .projects
            .iter()
            .find(|p| p.id == self.active_project_id());
        let root = project.and_then(|p| match &p.target {
            Target::Local(path) => Some(path.as_path()),
            Target::Ssh(_) => None,
        });
        let active = self
            .tabs
            .iter()
            .find(|t| t.id == self.active)
            .and_then(|t| t.frame.as_ref()?.theme_id.as_deref());
        Themes::new(
            discovery::flash_directories(root),
            active.unwrap_or("default"),
        )
    }
}

impl Themes {
    fn new(directories: Vec<PathBuf>, active: &str) -> Self {
        // Read the stylesheets once when opening this page. Filtering and
        // painting the swatches must not access the filesystem on every key.
        let items = theme::discover_themes(&directories)
            .into_iter()
            .filter_map(|entry| {
                let css = discovery::load_overrides(&entry.path)?;
                let token = |value: Option<ratatui::style::Color>, fallback| {
                    rgb(value.map_or(fallback, |c| color(c, fallback)))
                };
                let colors = [
                    token(css.background, GROUND),
                    token(css.color("accent"), 0xf38ace),
                    token(css.color("text"), 0xefeeeb),
                ];
                let label = match entry.id.as_str() {
                    "dracula" => "Dracula Dark",
                    "tokyo-night" => "Tokyo Night Dark",
                    _ => &entry.display_name,
                };
                let name = label
                    .split(['-', '_'])
                    .filter_map(|s| {
                        match s {
                            "github" => return Some("GitHub".into()),
                            "synthwave" => return Some("SynthWave".into()),
                            _ => {}
                        }
                        let mut chars = s.chars();
                        Some(format!(
                            "{}{}",
                            chars.next()?.to_uppercase(),
                            chars.as_str()
                        ))
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                Some(Theme {
                    current: entry.id == active,
                    id: entry.id,
                    name,
                    colors,
                })
            })
            .collect();
        Self { directories, items }
    }

    pub fn selected(&self) -> usize {
        self.items.iter().position(|item| item.current).unwrap_or(0)
    }

    pub fn choices(&self, query: &str) -> Vec<(Choice, String, String)> {
        self.items
            .iter()
            .filter(|item| {
                item.name.to_lowercase().contains(query) || item.id.to_lowercase().contains(query)
            })
            .map(|item| {
                (
                    Choice::Theme(item.clone()),
                    item.name.clone(),
                    String::new(),
                )
            })
            .collect()
    }

    pub fn save(&self, id: &str, path: &Path) -> Result<(), theme::ApplyThemeError> {
        theme::apply_theme(&self.directories, path, id).map(|_| ())
    }
}

impl Theme {
    pub fn swatches(&self, border: Rgba) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap_1()
            .children(self.colors.map(|color| {
                div()
                    .size(px(13.))
                    .rounded_full()
                    .border_1()
                    .border_color(border)
                    .bg(color)
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Page, Switcher};
    use super::*;

    #[test]
    fn bundled_light_themes_have_searchable_dark_counterparts() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes");
        let picker = Themes::new(vec![dir], "tokyo-night");
        assert_eq!(picker.items[picker.selected()].name, "Tokyo Night Dark");
        let lights = picker.choices(" light");
        assert_eq!(lights.len(), 19);
        for (choice, name, _) in lights {
            let Choice::Theme(light) = choice else {
                panic!()
            };
            let family = name.strip_suffix(" Light").unwrap();
            let dark = picker.choices(&format!("{} dark", family.to_lowercase()));
            assert_eq!(dark.len(), 1, "{family}");
            let Choice::Theme(dark) = &dark[0].0 else {
                panic!()
            };
            assert!(crate::theme::luminance(light.colors[0]) > 0.5, "{family}");
            assert!(crate::theme::luminance(dark.colors[0]) < 0.2, "{family}");
        }
    }

    #[test]
    fn theme_command_precedes_matching_threads_and_leaves_explicit_ssh_alone() {
        let mut switcher = Switcher::default();
        for query in ["them", "theme", "themes", "change theme", "appearance"] {
            switcher.replace(Some(0..switcher.query.len()), query);
            let mut rows = vec![(Choice::Tab(1), "Theme thread".into(), String::new())];
            switcher.add_actions(query, &mut rows, None);
            assert!(matches!(rows[0].0, Choice::Themes));
            assert_eq!(rows[0].1, "Change theme");
            assert!(!rows.iter().any(|r| matches!(r.0, Choice::Ssh(_))));
        }
        switcher.open(Page::Ssh);
        switcher.replace(None, "them");
        let mut rows = Vec::new();
        switcher.add_actions("them", &mut rows, None);
        assert_eq!(rows.len(), 1);
        assert!(matches!(&rows[0].0, Choice::Ssh(host) if host == "them"));
    }

    #[test]
    fn theme_choices_filter_by_name_and_save_only_on_confirmation() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state.toml");
        for id in ["evening-light", "midnight"] {
            std::fs::write(
                dir.path().join(format!("{id}.css")),
                ":root { --accent: #cc5566; }",
            )
            .unwrap();
        }
        let picker = Themes::new(vec![dir.path().to_owned()], "midnight");
        assert_eq!(picker.selected(), 1);
        let mut switcher = Switcher::default();
        switcher.replace(None, "them");
        switcher.open(Page::Themes(picker));
        assert!(switcher.query.is_empty());
        assert_eq!(switcher.selected, 1);
        switcher.replace(None, "evening light");
        assert_eq!(switcher.selected, 0);
        let Page::Themes(picker) = &switcher.page else {
            panic!()
        };
        let choices = picker.choices(&switcher.query);
        assert_eq!(choices.len(), 1);
        let Choice::Theme(theme) = &choices[0].0 else {
            panic!()
        };
        assert_eq!(theme.colors[1], rgb(0xcc5566));
        assert!(!theme.current);
        assert!(picker.choices("unavailable").is_empty());
        assert!(!state.exists());
        picker.save(&theme.id, &state).unwrap();
        assert_eq!(
            theme::state::read_active_theme_from(&state).as_deref(),
            Some("evening-light")
        );
        assert!(picker.save("missing", &state).is_err());
        assert_eq!(
            theme::state::read_active_theme_from(&state).as_deref(),
            Some("evening-light")
        );
    }
}
