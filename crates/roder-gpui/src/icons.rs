//! Monochrome vector controls. GPUI caches each path and tints it for the active theme.
use crate::theme::ChromeColors;
use crate::typography;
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
            .text_size(px(typography::UI))
            .child(self.0.clone())
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Account,
    Phone,
    Minimize,
    Maximize,
    RestoreWindow,
    Plus,
    Close,
    Folder,
    Branch,
    Unmerged,
    ModifiedFile,
    Conversation,
    Sandbox,
    Terminal,
    Threads,
    SplitRight,
    SplitDown,
    Expand,
    Restore,
    Sidebar,
    SidebarPeek,
    Refresh,
    Compact,
    Clock,
    Info,
    Sliders,
    Bookmark,
    Bookmarked,
    Bookmarks,
    Commands,
    Theme,
    Shield,
    Question,
    Mic,
    Pause,
    Play,
    Stop,
    Send,
    Queue,
    Queued,
    TurnRight,
    More,
    Pencil,
    Pin,
    Fork,
    Copy,
    Archive,
    MoveFolder,
    RemoveFolder,
    Open,
    Back,
    Up,
    Down,
    Grip,
    Trash,
    Steer,
    Bolt,
    Chevron,
    ChevronRight,
    Wave,
    Search,
    Check,
    Model,
    Skill,
    Mention,
    File,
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
            Self::Account => {
                line!("M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M4 21v-2a7 5 0 0 1 7-5h2a7 5 0 0 1 7 5v2")
            }
            Self::Minimize => line!("M5 12H19"),
            Self::Maximize => line!("M5 5H19V19H5Z"),
            Self::RestoreWindow => line!("M5 9H15V19H5ZM9 9V5H19V15H15"),
            Self::Plus => line!("M4 12H20M12 4V20"),
            Self::Pin => line!(
                "M15 3L21 9L19 11L17 10L12 15L12 19L10 20L4 14L5 12L9 12L14 7L13 5Z M8 16L3 21"
            ),
            Self::Fork => line!("M3 12H8Q11 12 13 10L20 3M13 3H20V10M12 14L20 21M13 21H20V14"),
            Self::Copy => line!(
                "M7 8H13Q16 8 16 11V18Q16 21 13 21H6Q3 21 3 18V11Q3 8 7 8ZM8 8V6Q8 3 11 3H18Q21 3 21 6V13Q21 16 18 16H16"
            ),
            Self::Archive => {
                line!("M5 4H19Q21 4 21 6V9H3V6Q3 4 5 4ZM4 9V18Q4 21 7 21H17Q20 21 20 18V9M10 13H14")
            }
            Self::MoveFolder => line!(
                "M9 19H5Q3 19 3 16V6Q3 4 5 4H10L13 7H19Q21 7 21 9V12M3 10H21M13 18H21M18 15L21 18L18 21"
            ),
            Self::RemoveFolder => line!(
                "M9 19H5Q3 19 3 16V6Q3 4 5 4H10L13 7H19Q21 7 21 9V12M3 10H21M15 15L21 21M21 15L15 21"
            ),
            Self::Open => line!("M5 19L19 5M7 5H19V17"),
            Self::Back => line!("M15 5L8 12L15 19"),
            Self::Close => line!("M6 6L18 18M6 18L18 6"),
            Self::Question => line!(
                "M12 2a10 10 0 1 1 0 20a10 10 0 1 1 0-20M9 9a3 3 0 1 1 4.5 2.6Q12 12.5 12 14M12 17v.1"
            ),
            Self::Sandbox => line!("M12 2L21 7V17L12 22L3 17V7ZM3 7L12 12L21 7M12 12V22"),
            Self::Terminal => line!("M4 5L11 12L4 19M13 19H21"),
            Self::Folder => {
                line!("M4 5H9L12 8H20Q22 8 22 10V17Q22 20 19 20H5Q2 20 2 17V7Q2 5 4 5ZM2 11H22")
            }
            Self::Branch => line!(
                "M6 3V15M6 21a3 3 0 1 0 0-6 3 3 0 1 0 0 6M18 9a3 3 0 1 0 0-6 3 3 0 1 0 0 6M18 9C18 15 9 11 7 15"
            ),
            Self::Unmerged => line!(
                "M6 8V16M6 8a2.5 2.5 0 1 0 0-5 2.5 2.5 0 1 0 0 5M6 21a2.5 2.5 0 1 0 0-5 2.5 2.5 0 1 0 0 5M18 16V10Q18 5 13 5H11M14 2L11 5L14 8M18 21a2.5 2.5 0 1 0 0-5 2.5 2.5 0 1 0 0 5"
            ),
            Self::ModifiedFile => {
                line!("M11 21H5V3H14L19 8V10M14 3V8H19M13 18L19 12L22 15L16 21H13Z")
            }
            Self::Conversation => {
                line!("M8 18L3.5 21V7Q3.5 4 7 4H17Q20.5 4 20.5 7V15Q20.5 18 17 18Z")
            }
            Self::Threads => line!("M3 3V8H8M3 8A9.2 9.2 0 1 1 3 15M12 7V12L15 14"),
            Self::SplitRight => {
                line!("M5 4H19Q22 4 22 7V17Q22 20 19 20H5Q2 20 2 17V7Q2 4 5 4ZM12 4V20")
            }
            Self::SplitDown => {
                line!("M5 4H19Q22 4 22 7V17Q22 20 19 20H5Q2 20 2 17V7Q2 4 5 4ZM2 12H22")
            }
            Self::Expand => line!("M4 10V4H10M4 4L10 10M20 14V20H14M20 20L14 14"),
            Self::Restore => line!("M4 10H10V4M10 10L4 4M20 14H14V20M14 14L20 20"),
            Self::Sidebar => line!(
                "M5 4H19Q22 4 22 7V17Q22 20 19 20H5Q2 20 2 17V7Q2 4 5 4ZM9 4V20M5.2 8H5.8M5.2 11H5.8"
            ),
            Self::SidebarPeek => line!(
                "M5 3.5H19Q22 3.5 22 6.5V17.5Q22 20.5 19 20.5H5Q2 20.5 2 17.5V6.5Q2 3.5 5 3.5ZM8 4V20M13.5 9L16.5 12L13.5 15"
            ),
            Self::Compact => line!("M5 3L12 9L19 3M5 21L12 15L19 21M3 12H21"),
            Self::Clock => line!("M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12ZM12 7V12L15 14"),
            Self::Info => line!("M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12ZM12 11V16M12 7.5V8"),
            Self::Refresh => {
                line!("M21 4V10H15M20.5 10A8.8 8.8 0 0 0 4 8M3 20V14H9M3.5 14A8.8 8.8 0 0 0 20 16")
            }
            Self::Bookmark => line!("M5 21V5Q5 3 7 3H17Q19 3 19 5V21L12 16.5Z"),
            Self::Bookmarked => {
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path fill="black" d="M4.5 21V5Q4.5 2 7.5 2H16.5Q19.5 2 19.5 5V21Q19.5 22.4 18.2 21.6L12 17.5L5.8 21.6Q4.5 22.4 4.5 21Z"/></svg>"#
            }
            Self::Bookmarks => line!("M3 22V8Q3 6 5 6H14Q16 6 16 8V22L9.5 18ZM8 2H18Q21 2 21 5V17"),
            Self::Commands => line!(
                "M9 9H6A3 3 0 1 1 9 6V18A3 3 0 1 1 6 15H18A3 3 0 1 1 15 18V6A3 3 0 1 1 18 9H9Z"
            ),
            Self::Theme => line!(
                "M12 2a10 10 0 1 0 0 20c1.8 0 2.6-1.8 1.6-3.1l-.7-1c-1.1-1.6.1-3.9 2.1-3.9h2c3.1 0 5-1.9 5-4.7C22 5.4 17.3 2 12 2ZM6.5 12h.2M8.5 8h.2M13 6.5h.2M17 9h.2"
            ),
            Self::Shield => {
                line!("M12 2Q16 5 20 5.5V11C20 16 17 19 12 22C7 19 4 16 4 11V5.5Q8 5 12 2Z")
            }
            Self::Mic => line!(
                "M8 6A4 4 0 0 1 16 6V12A4 4 0 0 1 8 12ZM4.5 12A7.5 7.5 0 0 0 19.5 12M12 20V22"
            ),
            Self::Pause => {
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect x="5" y="4" width="5" height="16" rx="1.5"/><rect x="14" y="4" width="5" height="16" rx="1.5"/></svg>"#
            }
            Self::Play => {
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><path d="M6 5Q6 3 8 4L20 11Q21.5 12 20 13L8 20Q6 21 6 19Z"/></svg>"#
            }
            Self::Phone => {
                line!("M8 2H16Q18 2 18 4V20Q18 22 16 22H8Q6 22 6 20V4Q6 2 8 2ZM11 18.5H13")
            }
            Self::Stop => {
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><rect x="5" y="5" width="14" height="14" rx="2.5"/></svg>"#
            }
            Self::Send => line!("M12 20V4M4.5 11.5L12 4L19.5 11.5"),
            Self::Queue => line!("M3 6H19M3 12H12M3 18H10M18 13V21M14 17H22"),
            Self::Queued => line!("M3 3V16Q3 20 7 20H21M18 17L21 20L18 23M9 6H20M9 12H16"),
            Self::TurnRight => line!("M3 5V10Q3 13 6 13H21M16 8L21 13L16 18"),
            Self::More => {
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path stroke="black" stroke-width="3.2" stroke-linecap="round" d="M5 12h.1M12 12h.1M19 12h.1"/></svg>"#
            }
            Self::Pencil => line!("M4 15L16 3Q17 2 18 3L21 6Q22 7 21 8L9 20L3 21ZM14 5L19 10"),
            Self::Up => line!("M12 20V4M4.5 11.5L12 4L19.5 11.5"),
            Self::Down => line!("M12 4V20M4.5 12.5L12 20L19.5 12.5"),
            Self::Grip => {
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><path stroke="black" stroke-width="3.4" stroke-linecap="round" d="M8 5h.1M16 5h.1M8 12h.1M16 12h.1M8 19h.1M16 19h.1"/></svg>"#
            }
            Self::Trash => line!(
                "M3.5 6H20.5M9 6V4Q9 2.5 10.5 2.5H13.5Q15 2.5 15 4V6M5.5 6L6.5 19Q6.7 21 8.5 21H15.5Q17.3 21 17.5 19L18.5 6M10 10V17M14 10V17"
            ),
            Self::Steer => {
                line!("M4 18H7C13 18 10 6 16 6H21M16 1.5L21 6L16 10.5M12 15Q14 18 18 18H20")
            }
            Self::Bolt => line!("M14 2L3 14H11L10 22L21 9H13Z"),
            Self::ChevronRight => line!("M9 5L16 12L9 19"),
            Self::Sliders => line!(
                "M3 7H12M18 7H21M3 17H6M12 17H21M18 7A3 3 0 1 1 12 7A3 3 0 1 1 18 7M12 17A3 3 0 1 1 6 17A3 3 0 1 1 12 17"
            ),
            Self::Chevron => line!("M5 9L12 16L19 9"),
            Self::Wave => line!("M3 10V14M7.5 6V18M12 2V22M16.5 7V17M21 10V14"),
            Self::Search => line!("M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21"),
            Self::Check => line!("M4 12L10 18L20 6"),
            Self::Model => line!("M12 2L21 7V17L12 22L3 17V7ZM3 7L12 12L21 7M12 12V22"),
            Self::Skill => line!(
                "M12 2L20 6.5V17.5L12 22L4 17.5V6.5ZM4 6.5L12 11L20 6.5M12 11V22M4 12L12 16.5L20 12"
            ),
            Self::Mention => line!(
                "M16 12A4 4 0 1 1 8 12A4 4 0 1 1 16 12M16 8V13A3 3 0 0 0 22 13V12A10 10 0 1 0 17 20.66"
            ),
            Self::File => line!(
                "M14 2H6A2 2 0 0 0 4 4V20A2 2 0 0 0 6 22H18A2 2 0 0 0 20 20V8L14 2ZM14 2V8H20M8 13H16M8 17H13"
            ),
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
