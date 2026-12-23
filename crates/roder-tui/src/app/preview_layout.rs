use super::*;

impl<C: AppClient> TuiApp<C> {
    /// Images and hyperlinks have terminal-side state outside widget z-order.
    /// Disable both when an overlay can cover the transcript.
    pub(super) fn transcript_unobscured(&self) -> bool {
        self.roadmap_mode.is_none()
            && !self.show_palette
            && !self.show_provider_popup
            && !self.show_shortcuts_dialog
            && !self.agent_activity.is_open()
            && !self.side_chat.is_open()
            && self.claude_menu.is_none()
            && !self.workflows.overlay_visible()
            && self.plugin_browser.is_none()
            && self.chrome_panel.is_none()
            && self.review_panel.is_none()
            && self.confirm_dialog.is_none()
            && self.user_input_dialog.is_none()
            && self.tool_detail_modal.is_none()
            && !self.timeline.patches_open()
            && !self.context_counter_hovered
            && !self.source_copy_active()
    }
}
