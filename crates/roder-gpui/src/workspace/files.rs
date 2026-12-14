//! Folder and attachment dialogs. Keep a pending attachment tied to the
//! requesting thread even if focus moves to another pane.
use super::*;

impl Workspace {
    pub(super) fn pick_paths(
        &self,
        purpose: crate::path_picker::Purpose,
        cx: &mut App,
    ) -> Task<Option<Vec<PathBuf>>> {
        let base = self
            .projects
            .iter()
            .find(|p| p.id == self.active_project_id())
            .and_then(|project| match &project.target {
                Target::Local(path) if purpose == crate::path_picker::Purpose::Projects => {
                    path.parent().map(ToOwned::to_owned)
                }
                Target::Local(path) => Some(path.clone()),
                Target::Ssh(_) => None,
            });
        let frame = self
            .tabs
            .iter()
            .find(|t| t.id == self.active)
            .and_then(|t| t.frame.as_deref());
        crate::path_picker::prompt(purpose, base, crate::theme::ChromeColors::new(frame), cx)
    }

    pub(crate) fn attach_files(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self
            .tabs
            .iter()
            .find(|t| t.id == self.active)
            .and_then(Tab::input)
            .cloned()
        else {
            return;
        };
        let paths = self.pick_paths(crate::path_picker::Purpose::Attachments, cx);
        cx.spawn(async move |_, _| {
            if let Some(paths) = paths.await {
                let _ = port.send(NativeInput::AttachFiles(paths));
            }
        })
        .detach();
    }
}
