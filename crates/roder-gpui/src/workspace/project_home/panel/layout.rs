use super::*;
use roder_tui::NativeAttention;

// Bound the text element itself: the intrinsic width of a nested flex button
// can otherwise exceed its parent's final size in GPUI.
#[derive(Clone, Copy)]
pub(super) struct Columns {
    pub padding: f32,
    content: f32,
}

impl Columns {
    pub(super) fn new(width: f32) -> Self {
        let padding = if width < 260. { 8. } else { 16. };
        Self {
            padding,
            content: (width - 2. * padding - 1.).max(0.),
        }
    }

    fn issue_width(self) -> Pixels {
        // Marker, two gaps and the widest status including the disclosure.
        px((self.content - 26. - 8. - 72.).max(0.))
    }

    fn thread_width(self) -> Pixels {
        // Dot, three gaps, attention label and disclosure.
        px((self.content - 7. - 18. - 68. - 12.).max(0.))
    }

    pub(super) fn issue_title(self, title: String) -> Div {
        div()
            .w_full()
            .min_w_0()
            .max_w(self.issue_width())
            .line_height(px(typography::PRIMARY_LINE))
            .whitespace_normal()
            .line_clamp(2)
            .text_ellipsis()
            .child(title)
    }

    pub(super) fn thread_title(self, title: String) -> Div {
        div()
            .flex_1()
            .min_w_0()
            .max_w(self.thread_width())
            .truncate()
            .child(title)
    }
}

pub(super) fn worker_state(attention: Option<NativeAttention>, working: bool) -> &'static str {
    match (attention, working) {
        (Some(NativeAttention::Approval), _) => "Approval",
        (Some(NativeAttention::Question), _) => "Needs input",
        (None, true) => "Active",
        (None, false) => "Idle",
    }
}

#[cfg(test)]
mod tests {
    use super::{Columns, NativeAttention, Status, status_name, worker_state};
    use gpui::{Styled, px};

    #[test]
    fn project_rows_reserve_actions_at_each_width() {
        let title = "Flash folder branch picker, branch changes and Git actions";
        for width in [320., 192., 240., 480., 320.] {
            let columns = Columns::new(width);
            for text in [title.to_string(), "unbroken".repeat(128)] {
                let mut issue = columns.issue_title(text.clone());
                let mut thread = columns.thread_title(text);
                assert_eq!(
                    issue.style().max_size.width,
                    Some(columns.issue_width().into())
                );
                assert_eq!(
                    thread.style().max_size.width,
                    Some(columns.thread_width().into())
                );
                for status in [Status::Todo, Status::Doing, Status::Blocked, Status::Done] {
                    let label = status_name(status);
                    let reserved = 26. + 8. + 22. + label.len() as f32 * 7.;
                    assert!(columns.issue_width() + px(reserved) <= px(columns.content));
                }
                assert!(columns.thread_width() + px(105.) <= px(columns.content));
            }
        }
    }

    #[test]
    fn pending_input_wins_over_activity() {
        assert_eq!(
            worker_state(Some(NativeAttention::Approval), true),
            "Approval"
        );
        assert_eq!(
            worker_state(Some(NativeAttention::Question), true),
            "Needs input"
        );
        assert_eq!(worker_state(None, true), "Active");
        assert_eq!(worker_state(None, false), "Idle");
    }
}
