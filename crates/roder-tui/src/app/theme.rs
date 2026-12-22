use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::app) struct Theme {
    pub(in crate::app) text: Color,
    pub(in crate::app) text_strong: Color,
    pub(in crate::app) commentary: Color,
    pub(in crate::app) muted: Color,
    pub(in crate::app) subtle: Color,
    pub(in crate::app) accent: Color,
    pub(in crate::app) accent_soft: Color,
    pub(in crate::app) tool: Color,
    pub(in crate::app) tool_running: Color,
    pub(in crate::app) working: Color,
    pub(in crate::app) working_sheen: Color,
    pub(in crate::app) diff_added: Color,
    pub(in crate::app) diff_added_bg: Color,
    pub(in crate::app) diff_removed: Color,
    pub(in crate::app) diff_removed_bg: Color,
    pub(in crate::app) diff_line_number: Color,
    pub(in crate::app) shell: Color,
    pub(in crate::app) error: Color,
    pub(in crate::app) border: Color,
    pub(in crate::app) mode_default: Color,
    pub(in crate::app) mode_accept_all: Color,
    pub(in crate::app) mode_plan: Color,
    pub(in crate::app) mode_bypass: Color,
    pub(in crate::app) dialog: Color,
    pub(in crate::app) dialog_bg: Color,
    pub(in crate::app) dialog_shadow: Color,
    pub(in crate::app) dialog_key_bg: Color,
    pub(in crate::app) selection_fg: Color,
    pub(in crate::app) selection_bg: Color,
    pub(in crate::app) thinking: Color,
    pub(in crate::app) user_message_bg: Color,
    /// Whether this palette is meant for a dark background.
    pub(in crate::app) dark: bool,
    /// Whether the terminal shows 24-bit color.
    pub(in crate::app) true_color: bool,
    /// If true, renderers skip nodes whose CSS class would resolve to
    /// `display: none`. The CSS engine populates this from the active
    /// stylesheet — see `crate::theme::overrides::ThemeOverrides::hides`.
    pub hide_thinking: bool,
    /// Optional fill for the entire frame. `None` means the theme is
    /// transparent and the terminal's native background bleeds through —
    /// this is the default and matches `:root { background: transparent }`.
    /// Themes set a concrete color via `:root { background: ... }`,
    /// `:root { --background: ... }`, or `#body { background-color: ... }`.
    pub body_background: Option<Color>,
    /// Border shape applied to every framed widget (composer, popup, dialog,
    /// tool detail, palette, diff). Themes set this via
    /// `:root { border-radius: 0 }`, `:root { border-style: rounded }`, or
    /// `#body { border: double }`.
    pub border_type: BorderType,
    /// When the theme requests `border: none` / `border-style: none`, framed
    /// widgets render their inner area only and skip drawing the box.
    pub borders_visible: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::app) enum TerminalColorDepth {
    Ansi256,
    TrueColor,
}

impl Theme {
    pub(in crate::app) fn for_terminal() -> Self {
        Self::for_terminal_background(
            terminal_theme::detect_dark_background(),
            detect_terminal_color_depth(),
        )
    }

    pub(in crate::app) fn for_terminal_capabilities(
        dark: bool,
        color_depth: TerminalColorDepth,
    ) -> Self {
        Self::for_dark_background_with_color_depth(dark, color_depth)
    }

    pub(in crate::app) fn for_dark_background(dark: bool) -> Self {
        Self::for_dark_background_with_color_depth(dark, TerminalColorDepth::Ansi256)
    }

    pub(in crate::app) fn for_dark_background_with_color_depth(
        dark: bool,
        color_depth: TerminalColorDepth,
    ) -> Self {
        if dark {
            return Self {
                text: Color::Reset,
                text_strong: Color::Reset,
                commentary: Color::Indexed(15),
                muted: Color::Indexed(244),
                subtle: Color::Indexed(245),
                accent: Color::Indexed(212),
                accent_soft: Color::Indexed(183),
                tool: Color::Indexed(244),
                tool_running: Color::Indexed(244),
                working: Color::Indexed(15),
                working_sheen: Color::Indexed(183),
                diff_added: Color::Indexed(114),
                diff_added_bg: Color::Indexed(22),
                diff_removed: Color::Indexed(210),
                diff_removed_bg: Color::Indexed(52),
                diff_line_number: Color::Indexed(246),
                shell: Color::Indexed(220),
                error: Color::Indexed(196),
                border: Color::Indexed(244),
                mode_default: Color::Indexed(214),
                mode_accept_all: Color::Indexed(40),
                mode_plan: Color::Indexed(75),
                mode_bypass: Color::Indexed(244),
                dialog: Color::Indexed(62),
                dialog_bg: Color::Reset,
                dialog_shadow: Color::Reset,
                dialog_key_bg: Color::Indexed(238),
                selection_fg: Color::Reset,
                selection_bg: Color::Indexed(212),
                thinking: Color::Indexed(220),
                user_message_bg: user_message_bg_for(dark, color_depth),
                dark,
                true_color: color_depth == TerminalColorDepth::TrueColor,
                hide_thinking: false,
                body_background: None,
                border_type: BorderType::Rounded,
                borders_visible: true,
            };
        }

        Self {
            text: Color::Reset,
            text_strong: Color::Reset,
            commentary: Color::Indexed(16),
            muted: Color::Indexed(240),
            subtle: Color::Indexed(240),
            accent: Color::Indexed(198),
            accent_soft: Color::Indexed(96),
            tool: Color::Indexed(240),
            tool_running: Color::Indexed(240),
            working: Color::Indexed(16),
            working_sheen: Color::Indexed(96),
            diff_added: Color::Indexed(28),
            diff_added_bg: Color::Indexed(194),
            diff_removed: Color::Indexed(160),
            diff_removed_bg: Color::Indexed(224),
            diff_line_number: Color::Indexed(244),
            shell: Color::Indexed(160),
            error: Color::Indexed(160),
            border: Color::Indexed(240),
            mode_default: Color::Indexed(166),
            mode_accept_all: Color::Indexed(28),
            mode_plan: Color::Indexed(25),
            mode_bypass: Color::Indexed(240),
            dialog: Color::Indexed(62),
            dialog_bg: Color::Reset,
            dialog_shadow: Color::Reset,
            dialog_key_bg: Color::Indexed(252),
            selection_fg: Color::Reset,
            selection_bg: Color::Indexed(198),
            thinking: Color::Indexed(130),
            user_message_bg: user_message_bg_for(dark, color_depth),
            dark,
            true_color: color_depth == TerminalColorDepth::TrueColor,
            hide_thinking: false,
            body_background: None,
            border_type: BorderType::Rounded,
            borders_visible: true,
        }
    }

    /// Patch fields from a parsed CSS theme. Variables that the theme does not
    /// declare leave the baseline untouched. Hidden classes (`display: none`)
    /// flip the matching renderer flags. This is the proof's stand-in for full
    /// per-node cascade — see `crates/roder-tui/src/theme/overrides.rs`.
    pub(in crate::app) fn apply_overrides(
        mut self,
        overrides: &crate::theme::ThemeOverrides,
    ) -> Self {
        macro_rules! set {
            ($field:ident, $var:literal) => {
                if let Some(c) = overrides.color($var) {
                    self.$field = c;
                }
            };
        }
        set!(text, "text");
        set!(text_strong, "text");
        set!(commentary, "commentary");
        set!(thinking, "thinking");
        set!(muted, "muted");
        set!(subtle, "subtle");
        set!(accent, "accent");
        set!(accent_soft, "accent-soft");
        set!(tool, "tool");
        set!(tool_running, "tool");
        set!(working, "working");
        set!(working_sheen, "working-sheen");
        set!(diff_added, "diff-added");
        set!(diff_added_bg, "diff-added-bg");
        set!(diff_removed, "diff-removed");
        set!(diff_removed_bg, "diff-removed-bg");
        set!(shell, "shell");
        set!(error, "error");
        set!(border, "border");
        set!(mode_plan, "mode-plan");
        set!(mode_default, "mode-default");
        set!(mode_accept_all, "mode-accept-all");
        set!(mode_bypass, "mode-bypass");
        set!(selection_bg, "selection-bg");
        set!(selection_fg, "selection-fg");
        set!(user_message_bg, "user-message-bg");
        set!(dialog, "dialog");
        // NB: `dialog-bg` / `dialog-shadow` are deliberately *not* honored
        // here even when set by the theme — see the auto-sync block below.
        // The popup interior always matches the body so the popup reads as
        // a framed cutout of the same surface, not as an elevated card.
        // `dialog-key-bg` (hotkey chips on confirm dialogs) stays themable
        // because those chips need contrast against the dialog body.
        set!(dialog_key_bg, "dialog-key-bg");
        if overrides.hides("timeline-thinking") {
            self.hide_thinking = true;
        }
        // `None` from overrides means the theme is transparent — leave the
        // baseline (also `None`) so the terminal's own background shows.
        if overrides.background.is_some() {
            self.body_background = overrides.background;
        }
        // Popup interior + shadow always mirror the body. Transparent body
        // (`body_background == None`) resolves to `Color::Reset` so popups
        // render against the terminal's native background.
        let body_or_reset = self.body_background.unwrap_or(Color::Reset);
        self.dialog_bg = body_or_reset;
        self.dialog_shadow = body_or_reset;
        if let Some(shape) = overrides.border_shape {
            use roder_theme::BorderShape;
            match shape {
                BorderShape::None => {
                    self.borders_visible = false;
                }
                BorderShape::Plain => {
                    self.borders_visible = true;
                    self.border_type = BorderType::Plain;
                }
                BorderShape::Rounded => {
                    self.borders_visible = true;
                    self.border_type = BorderType::Rounded;
                }
                BorderShape::Double => {
                    self.borders_visible = true;
                    self.border_type = BorderType::Double;
                }
                BorderShape::Thick => {
                    self.borders_visible = true;
                    self.border_type = BorderType::Thick;
                }
            }
        }
        self
    }

    /// Same as [`Self::for_terminal`] but layers any active CSS theme found in
    /// the user's `~/.roder/themes/` directory, the project-local
    /// `.roder/themes/` directory, or the repo's `themes/` directory.
    pub(in crate::app) fn for_terminal_themed(directories: &[PathBuf]) -> Self {
        let base = Self::for_terminal();
        let configured = crate::theme::discovery::configured_active_theme();
        match crate::theme::load_active_theme(directories, configured.as_deref()) {
            Some(overrides) => base.apply_overrides(&overrides),
            None => base,
        }
    }

    /// Public-within-crate handle so the palette can re-apply a freshly loaded
    /// override set without touching `apply_overrides`'s private signature.
    /// The `palette_ui` submodule is the only consumer today; it isn't wired
    /// into the live input loop yet, so allow dead_code while the picker work
    /// continues.
    #[allow(dead_code)]
    pub(crate) fn with_overrides(self, overrides: &crate::theme::ThemeOverrides) -> Self {
        self.apply_overrides(overrides)
    }

    pub(in crate::app) fn text(self) -> Style {
        Style::default().fg(self.text)
    }

    pub(in crate::app) fn strong(self) -> Style {
        Style::default()
            .fg(self.text_strong)
            .add_modifier(Modifier::BOLD)
    }

    pub(in crate::app) fn commentary(self) -> Style {
        Style::default().fg(self.commentary)
    }

    pub(in crate::app) fn thinking(self) -> Style {
        Style::default().fg(self.thinking)
    }

    pub(in crate::app) fn muted(self) -> Style {
        Style::default().fg(self.muted)
    }

    pub(in crate::app) fn subtle(self) -> Style {
        Style::default().fg(self.subtle)
    }

    pub(in crate::app) fn user_surface(self) -> Style {
        Style::default()
            .fg(self.text_strong)
            .bg(self.user_message_bg)
    }

    pub(in crate::app) fn user_rail(self) -> Style {
        Style::default()
            .fg(self.accent)
            .bg(self.user_message_bg)
            .add_modifier(Modifier::BOLD)
    }

    pub(in crate::app) fn accent(self) -> Style {
        Style::default()
            .fg(self.accent)
            .add_modifier(Modifier::BOLD)
    }

    pub(in crate::app) fn link(self) -> Style {
        Style::default()
            .fg(self.accent)
            .add_modifier(Modifier::UNDERLINED)
    }

    pub(in crate::app) fn accent_soft(self) -> Style {
        Style::default()
            .fg(self.accent_soft)
            .add_modifier(Modifier::BOLD)
    }

    pub(in crate::app) fn tool(self) -> Style {
        Style::default().fg(self.tool).add_modifier(Modifier::BOLD)
    }

    pub(in crate::app) fn running(self) -> Style {
        Style::default()
            .fg(self.tool_running)
            .add_modifier(Modifier::BOLD)
    }

    pub(in crate::app) fn working(self) -> Style {
        Style::default().fg(self.working)
    }

    pub(in crate::app) fn working_sheen(self) -> Style {
        Style::default()
            .fg(self.working_sheen)
            .add_modifier(Modifier::BOLD)
    }

    pub(in crate::app) fn diff_added(self) -> Style {
        Style::default().fg(self.diff_added).bg(self.diff_added_bg)
    }

    pub(in crate::app) fn diff_removed(self) -> Style {
        Style::default()
            .fg(self.diff_removed)
            .bg(self.diff_removed_bg)
    }

    pub(in crate::app) fn diff_line_number(self) -> Style {
        Style::default().fg(self.diff_line_number)
    }

    pub(in crate::app) fn shell(self) -> Style {
        Style::default().fg(self.shell).add_modifier(Modifier::BOLD)
    }

    pub(in crate::app) fn error(self) -> Style {
        Style::default().fg(self.error).add_modifier(Modifier::BOLD)
    }

    pub(in crate::app) fn border(self) -> Style {
        Style::default().fg(self.border)
    }

    pub(in crate::app) fn policy_mode(self, mode: PolicyMode) -> Style {
        let color = match mode {
            PolicyMode::Default => self.mode_default,
            PolicyMode::AcceptAll => self.mode_accept_all,
            PolicyMode::Bypass => self.mode_bypass,
        };
        Style::default().fg(color).add_modifier(Modifier::BOLD)
    }

    pub(in crate::app) fn dialog(self) -> Style {
        // Border glyphs (├ ┐ ╭ ┴ ...) should blend with the body fill so the
        // popup frame looks like it floats on the body, not stamped with the
        // terminal default. If the theme is transparent (`body_background ==
        // None`) we leave the bg unset so true-transparent terminals stay
        // transparent through the border cells too.
        let mut style = Style::default().fg(self.dialog);
        if let Some(bg) = self.body_background {
            style = style.bg(bg);
        }
        style
    }

    pub(in crate::app) fn dialog_surface(self) -> Style {
        Style::default().fg(self.text).bg(self.dialog_bg)
    }

    pub(in crate::app) fn dialog_shadow(self) -> Style {
        Style::default().bg(self.dialog_shadow)
    }

    pub(in crate::app) fn dialog_key(self) -> Style {
        Style::default()
            .fg(self.text_strong)
            .bg(self.dialog_key_bg)
            .add_modifier(Modifier::BOLD)
    }

    pub(in crate::app) fn button(self) -> Style {
        Style::default().fg(self.text).bg(self.dialog_key_bg)
    }

    /// Swaps the page's own text and background, which contrast in every theme.
    pub(in crate::app) fn button_hovered(self) -> Style {
        self.strong()
            .bg(self.body_background.unwrap_or(Color::Reset))
            .add_modifier(Modifier::REVERSED)
    }

    /// Tints a row under the pointer without looking selected.
    pub(in crate::app) fn row_hovered(self) -> Style {
        Style::default().bg(self.dialog_key_bg)
    }

    pub(in crate::app) fn selected(self) -> Style {
        Style::default().fg(self.selection_fg).bg(self.selection_bg)
    }

    pub(in crate::app) fn palette(self) -> PaletteTheme {
        PaletteTheme {
            text: self.text,
            muted: self.muted,
            accent: self.accent,
            border: self.dialog,
            selection_fg: self.selection_fg,
            selection_bg: self.selection_bg,
            surface_bg: self.body_background.unwrap_or(Color::Reset),
        }
    }
}

pub(in crate::app) use super::terminal_theme::detect_terminal_color_depth;
#[cfg(test)]
pub(in crate::app) use super::terminal_theme::tmux_info_has_truecolor;

pub(in crate::app) fn user_message_bg_for(dark: bool, color_depth: TerminalColorDepth) -> Color {
    match (dark, color_depth) {
        (true, TerminalColorDepth::TrueColor) => Color::Rgb(0x2c, 0x2c, 0x2c),
        (true, TerminalColorDepth::Ansi256) => Color::Indexed(236),
        (false, TerminalColorDepth::TrueColor) => Color::Rgb(0xef, 0xef, 0xef),
        (false, TerminalColorDepth::Ansi256) => Color::Indexed(254),
    }
}
