//! Local Finder-style labels follow project addresses and saved threads, never row positions.
use super::{Target, Workspace, session, sidebar::ThreadKey};
use gpui::{prelude::*, *};
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::Path};

const FILE: &str = "color-labels.json";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Label {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Gray,
}

impl Label {
    pub(super) const ALL: [Self; 7] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Purple,
        Self::Gray,
    ];

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Orange => "Orange",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Purple => "Purple",
            Self::Gray => "Gray",
        }
    }

    pub(super) fn ink(self, background: Rgba) -> Rgba {
        // Keep the hue recognisable in bright themes. Outline pale fills instead of
        // darkening yellow and orange until they look like the same brown.
        let bright = crate::theme::luminance(background) > 0.45;
        let (light, dark) = match self {
            Self::Red => (0xff6961, 0xed4245),
            Self::Orange => (0xffa552, 0xf18420),
            Self::Yellow => (0xffdb41, 0xf3c31e),
            Self::Green => (0x58d878, 0x2cb55a),
            Self::Blue => (0x53adff, 0x1788f0),
            Self::Purple => (0xd777f5, 0xb450dc),
            Self::Gray => (0xafaeb4, 0x85858d),
        };
        rgb(if bright { dark } else { light })
    }

    pub(super) fn marker(self, background: Rgba) -> Div {
        let fill = self.ink(background);
        div()
            .size(px(9.))
            .flex_none()
            .rounded_full()
            .bg(linear_gradient(
                180.,
                linear_color_stop(fill.blend(rgb(0xffffff).opacity(0.18)), 0.),
                linear_color_stop(fill, 1.),
            ))
            .border_1()
            .border_color(fill.blend(rgb(0).opacity(0.16)))
    }
}

#[derive(Serialize, Deserialize)]
struct Assignment {
    project: Target,
    thread: Option<ThreadKey>,
    color: Label,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Labels(Vec<Assignment>);

impl Labels {
    fn read(dir: &Path) -> anyhow::Result<Self> {
        match fs::read(dir.join(FILE)) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub(super) fn reload(&mut self, dir: &Path) {
        match Self::read(dir) {
            Ok(saved) => *self = saved,
            Err(err) => eprintln!("Read Flash color labels: {err}"),
        }
    }

    fn color(&self, project: &Target, thread: Option<&ThreadKey>) -> Option<Label> {
        self.0
            .iter()
            .find(|a| &a.project == project && a.thread.as_ref() == thread)
            .map(|a| a.color)
    }

    pub(super) fn retire(
        &mut self,
        dir: &Path,
        from: &Target,
        key: &ThreadKey,
        destination: Option<&Target>,
    ) -> anyhow::Result<()> {
        let mut saved = Self::read(dir)?;
        if let Some(color) = saved.color(from, Some(key)) {
            saved.0.retain(|a| {
                a.thread.as_ref() != Some(key)
                    || (&a.project != from && Some(&a.project) != destination)
            });
            if let Some(to) = destination {
                saved.0.push(Assignment {
                    project: to.clone(),
                    thread: Some(key.clone()),
                    color,
                });
            }
            session::save_json(dir, FILE, &saved)?;
        }
        *self = saved;
        Ok(())
    }

    fn set(
        &mut self,
        dir: &Path,
        project: &Target,
        thread: Option<&ThreadKey>,
        color: Option<Label>,
    ) -> anyhow::Result<()> {
        // Other Flash windows can change their labels between edits.
        let mut saved = Self::read(dir)?;
        saved
            .0
            .retain(|a| &a.project != project || a.thread.as_ref() != thread);
        if let Some(color) = color {
            saved.0.push(Assignment {
                project: project.clone(),
                thread: thread.cloned(),
                color,
            });
        }
        session::save_json(dir, FILE, &saved)?;
        *self = saved;
        Ok(())
    }
}

impl Workspace {
    pub(super) fn project_color(&self, id: usize) -> Option<Label> {
        self.color_for(id, None)
    }

    pub(super) fn thread_color(&self, id: usize, key: &ThreadKey) -> Option<Label> {
        self.color_for(id, Some(key))
    }

    pub(super) fn color_for(&self, id: usize, key: Option<&ThreadKey>) -> Option<Label> {
        let project = self.projects.iter().find(|p| p.id == id)?;
        self.labels.color(&project.target, key)
    }

    pub(super) fn set_color(
        &mut self,
        id: usize,
        key: Option<&ThreadKey>,
        color: Option<Label>,
    ) -> anyhow::Result<()> {
        if let Some(project) = self.projects.iter().find(|p| p.id == id) {
            self.labels
                .set(self.dir.parent().unwrap(), &project.target, key, color)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{FILE, Label, Labels, Target, ThreadKey, fs};

    #[test]
    fn labels_survive_reopening_and_are_independent_across_windows_targets_and_backends() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let local = Target::Local("/w/roder".into());
        let remote = Target::Ssh("host/w/roder".into());
        let thread = ThreadKey::new("one", "123");
        let other = ThreadKey::new("two", "123");
        let mut first = Labels::read(dir).unwrap();
        let mut second = Labels::read(dir).unwrap();
        first.set(dir, &local, None, Some(Label::Green)).unwrap();
        second.set(dir, &remote, None, Some(Label::Orange)).unwrap();
        second
            .set(dir, &local, Some(&thread), Some(Label::Red))
            .unwrap();
        first
            .set(dir, &local, Some(&other), Some(Label::Gray))
            .unwrap();
        first
            .set(dir, &local, Some(&thread), Some(Label::Blue))
            .unwrap();
        let saved = Labels::read(dir).unwrap();
        assert_eq!(saved.0.len(), 4);
        assert_eq!(saved.color(&local, None), Some(Label::Green));
        assert_eq!(saved.color(&local, Some(&thread)), Some(Label::Blue));
        assert_eq!(saved.color(&remote, Some(&thread)), None);
        second.set(dir, &local, Some(&thread), None).unwrap();
        first.set(dir, &local, None, None).unwrap();
        second.reload(dir);
        assert_eq!(second.color(&local, None), None);
        assert_eq!(second.color(&local, Some(&thread)), None);
        assert_eq!(second.color(&local, Some(&other)), Some(Label::Gray));
        assert_eq!(second.color(&remote, None), Some(Label::Orange));
    }

    #[test]
    fn moving_then_retiring_a_thread_leaves_the_project_label_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let source = Target::Local("/source".into());
        let destination = Target::Local("/destination".into());
        let thread = ThreadKey::new("roder", "one");
        let mut labels = Labels::default();
        labels.set(dir, &source, None, Some(Label::Orange)).unwrap();
        labels
            .set(dir, &source, Some(&thread), Some(Label::Red))
            .unwrap();
        labels
            .retire(dir, &source, &thread, Some(&destination))
            .unwrap();
        let mut saved = Labels::read(dir).unwrap();
        assert_eq!(saved.color(&source, Some(&thread)), None);
        assert_eq!(saved.color(&destination, Some(&thread)), Some(Label::Red));
        saved.retire(dir, &destination, &thread, None).unwrap();
        assert_eq!(saved.color(&source, None), Some(Label::Orange));
        assert_eq!(Labels::read(dir).unwrap().0.len(), 1);
    }

    #[test]
    fn invalid_file_is_not_overwritten_by_a_new_label() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(FILE);
        fs::write(&file, b"bad").unwrap();
        let mut state = Labels::default();
        let local = Target::Local("/place".into());
        assert!(
            state
                .set(dir.path(), &local, None, Some(Label::Red))
                .is_err()
        );
        assert_eq!(fs::read(file).unwrap(), b"bad");
        assert!(state.0.is_empty());
    }
}
