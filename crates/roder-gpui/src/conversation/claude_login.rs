use super::{Workspace, control};
use crate::{icons::Tip, theme::ChromeColors};
use gpui::{Context, Div, Stateful, prelude::*};
use roder_tui::NativeViewState;

pub(super) fn needed(frame: &NativeViewState) -> bool {
    frame.backend == "claude-code"
        && frame.remote_workspace.is_none()
        && !frame.status_running
        && frame
            .messages
            .iter()
            .rev()
            .find(|m| m.role != "Turn")
            .is_some_and(|m| expired(m.role, &m.text))
}

fn expired(role: &str, text: &str) -> bool {
    if role != "Error" {
        return false;
    }
    let text = text.to_ascii_lowercase();
    text.contains("oauth access token has expired")
        || text.contains("sign in with claude auth login")
        || (text.contains("failed to authenticate")
            && (text.contains("claude auth login")
                || text.contains("login reached its time limit")))
}

pub(super) fn button(tab: usize, c: ChromeColors, cx: &Context<Workspace>) -> Stateful<Div> {
    control(("claude-login", tab), "Sign in to Claude")
        .bg(c.selected)
        .text_color(c.selected_ink)
        .border_1()
        .border_color(c.border)
        .focusable()
        .tab_stop(true)
        .focus_visible(move |d| d.border_color(c.ink))
        .tooltip(move |_, cx| {
            cx.new(|_| {
                Tip(
                    "Run claude auth login in a new terminal, then return here to retry.".into(),
                    c,
                )
            })
            .into()
        })
        .on_click(cx.listener(move |app, _, w, cx| app.claude_login(tab, w, cx)))
}

#[cfg(test)]
mod tests {
    use super::expired;

    #[test]
    fn recognizes_claude_expiry_only_in_errors() {
        for message in [
            "Failed to authenticate. API Error: 401 OAuth access token has expired. Re-authenticate to continue.",
            "Failed to authenticate: this login reached its time limit and cannot be renewed. Run `claude auth login` to sign in again.",
        ] {
            assert!(expired("Error", message));
            assert!(!expired("You", message));
            assert!(!expired("Roder", message));
        }
        assert!(!expired("Error", "API Error: 401 Invalid API key"));
        assert!(!expired("Error", "Failed to authenticate to GitHub"));
    }
}
