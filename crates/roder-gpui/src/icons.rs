//! Monochrome vector controls. GPUI caches each path and tints it for the active theme.
use crate::theme::ChromeColors;
use gpui::{prelude::*, *};

pub(crate) struct Tip(pub String, pub ChromeColors);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_md()
            .shadow_md()
            .p_2()
            .max_w(px(440.))
            .bg(self.1.panel)
            .text_color(self.1.ink)
            .text_sm()
            .child(self.0.clone())
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Plus,
    Close,
    Folder,
    Threads,
    Commands,
    Shield,
    Mic,
    Stop,
    Send,
    Queue,
    Steer,
    Bolt,
    Chevron,
    Wave,
    Search,
    Check,
    Model,
    Tool,
}

impl Icon {
    pub fn draw(self, color: Rgba) -> Svg {
        // One viewBox and stroke weight keeps the glyphs aligned at toolbar size.
        macro_rules! line {
            ($path:literal) => {
                concat!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path fill="none" stroke="black" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" d=""#, $path, r#""/></svg>"#)
            };
        }
        let data = match self {
            Self::Plus => line!("M4 12H20M12 4V20"),
            Self::Close => line!("M6 6L18 18M6 18L18 6"),
            Self::Folder => {
                line!("M4 5H9L12 8H20Q22 8 22 10V17Q22 20 19 20H5Q2 20 2 17V7Q2 5 4 5ZM2 11H22")
            }
            Self::Threads => line!("M3 3V8H8M3 8A9.2 9.2 0 1 1 3 15M12 7V12L15 14"),
            Self::Commands => line!(
                "M9 9H6A3 3 0 1 1 9 6V18A3 3 0 1 1 6 15H18A3 3 0 1 1 15 18V6A3 3 0 1 1 18 9H9Z"
            ),
            Self::Shield => {
                line!("M12 2Q16 5 20 5.5V11C20 16 17 19 12 22C7 19 4 16 4 11V5.5Q8 5 12 2Z")
            }
            Self::Mic => line!(
                "M8 6A4 4 0 0 1 16 6V12A4 4 0 0 1 8 12ZM4.5 12A7.5 7.5 0 0 0 19.5 12M12 20V22"
            ),
            Self::Stop => {
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect x="5" y="5" width="14" height="14" rx="2.5"/></svg>"#
            }
            Self::Send => line!("M12 20V4M4.5 11.5L12 4L19.5 11.5"),
            Self::Queue => line!("M3 6H19M3 12H12M3 18H10M18 13V21M14 17H22"),
            Self::Steer => {
                line!("M4 18H7C13 18 10 6 16 6H21M16 1.5L21 6L16 10.5M12 15Q14 18 18 18H20")
            }
            Self::Bolt => line!("M14 2L3 14H11L10 22L21 9H13Z"),
            Self::Chevron => line!("M5 9L12 16L19 9"),
            Self::Wave => line!("M3 10V14M7.5 6V18M12 2V22M16.5 7V17M21 10V14"),
            Self::Search => line!("M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21"),
            Self::Check => line!("M4 12L10 18L20 6"),
            Self::Model => line!("M12 2L21 7V17L12 22L3 17V7ZM3 7L12 12L21 7M12 12V22"),
            Self::Tool => line!("M5 7L1.5 12L5 17M15 5L9 19M19 7L22.5 12L19 17"),
        };
        let size = match self {
            Self::Plus | Self::Mic => px(18.),
            Self::Chevron => px(12.),
            Self::Close => px(14.),
            _ => px(16.),
        };
        svg()
            .data(data.as_bytes())
            .size(size)
            .flex_none()
            .text_color(color)
    }
}

pub(crate) fn button(
    id: impl Into<ElementId>,
    icon: Icon,
    label: impl Into<SharedString>,
    tip: impl Into<String>,
    colors: ChromeColors,
) -> Stateful<Div> {
    let tip = tip.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.into())
        .cursor_pointer()
        .flex_none()
        .size(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .hover(|d| d.opacity(0.74))
        .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone(), colors)).into())
        .child(icon.draw(colors.ink))
}
