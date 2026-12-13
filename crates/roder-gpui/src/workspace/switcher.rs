use super::*;
use std::ops::Range;

#[derive(Default)]
pub(crate) struct Switcher {
    pub query: String,
    pub selection: Range<usize>,
    selected: usize,
    hosts: Vec<String>,
    ssh_only: bool,
    scroll: ScrollHandle,
}
#[derive(Clone)]
enum Choice {
    Tab(usize),
    Local,
    Connect,
    Ssh(String),
}

impl Workspace {
    pub(super) fn open_switcher(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.composition = None;
        if self.switcher.is_some() {
            self.switcher = None;
        } else {
            let mut hosts = self.hosts.clone();
            hosts.extend(self.tabs.iter().filter_map(|t| t.host.clone()));
            if let Some(home) = std::env::var_os("HOME")
                && let Ok(config) = std::fs::read_to_string(PathBuf::from(home).join(".ssh/config"))
            {
                for line in config.lines() {
                    let mut words = line.split('#').next().unwrap_or("").split_whitespace();
                    if words.next().is_some_and(|s| s.eq_ignore_ascii_case("Host")) {
                        hosts.extend(
                            words
                                .filter(|s| !s.contains(['*', '?', '!']))
                                .map(str::to_owned),
                        );
                    }
                }
            }
            hosts.sort();
            hosts.dedup();
            self.switcher = Some(Switcher {
                hosts,
                ..Default::default()
            });
        }
        w.focus(&self.focus, cx);
        cx.notify();
    }
    fn choices(&self) -> Vec<(Choice, String, String)> {
        let Some(s) = &self.switcher else {
            return Vec::new();
        };
        let q = s.query.trim().to_lowercase();
        let mut rows = Vec::new();
        if !s.ssh_only {
            for t in &self.tabs {
                let title = t.title();
                let host = t.host.as_deref().unwrap_or("Local");
                if title.to_lowercase().contains(&q) || host.to_lowercase().contains(&q) {
                    rows.push((Choice::Tab(t.id), title, host.to_owned()));
                }
            }
            if q.is_empty() || "new local tab".contains(&q) {
                rows.push((Choice::Local, "New local tab".into(), self.project.clone()));
            }
            if "connect via ssh".contains(&q) {
                rows.push((Choice::Connect, "Connect via SSH".into(), "›".into()));
            }
        }
        for host in &s.hosts {
            if host.to_lowercase().contains(&q) {
                rows.push((
                    Choice::Ssh(host.clone()),
                    format!("Connect to {host}"),
                    "SSH".into(),
                ));
            }
        }
        if !q.is_empty() && !s.hosts.iter().any(|h| h == s.query.trim()) {
            let dest = s.query.trim().to_owned();
            rows.push((
                Choice::Ssh(dest.clone()),
                format!("Connect to {dest}"),
                "SSH".into(),
            ));
        }
        rows
    }
    fn choose(&mut self, choice: Choice, w: &mut Window, cx: &mut Context<Self>) {
        self.composition = None;
        let Some(mut picker) = self.switcher.take() else {
            return;
        };
        match choice {
            Choice::Connect => {
                picker.ssh_only = true;
                picker.replace(Some(0..picker.query.len()), "");
                self.switcher = Some(picker);
                w.focus(&self.focus, cx);
                cx.notify();
            }
            Choice::Tab(id) => self.activate(id, w, cx),
            Choice::Local => self.add(None, None, w, cx),
            Choice::Ssh(host) => self.add(Some(host), None, w, cx),
        }
    }
    pub(super) fn switcher_key(
        &mut self,
        k: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let rows = self.choices();
        let s = self.switcher.as_mut().unwrap();
        match k.key.as_str() {
            "escape" if s.ssh_only => {
                s.ssh_only = false;
                s.replace(Some(0..s.query.len()), "");
                self.composition = None;
            }
            "escape" => {
                self.switcher = None;
                self.composition = None;
            }
            "up" | "down" | "tab" if !rows.is_empty() => {
                let step = if k.key == "up" || k.modifiers.shift {
                    -1
                } else {
                    1
                };
                s.selected = (s.selected as isize + step).rem_euclid(rows.len() as isize) as usize;
                s.scroll.scroll_to_item(s.selected);
            }
            "enter" => {
                if let Some((choice, _, _)) = rows.get(s.selected) {
                    self.choose(choice.clone(), w, cx);
                }
            }
            "a" if k.modifiers.platform => s.selection = 0..s.query.len(),
            "v" if k.modifiers.platform => {
                if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
                    s.replace(None, &text);
                }
            }
            "backspace" | "delete" => {
                if s.selection.is_empty() {
                    if k.key == "backspace" {
                        s.selection.start = s.query[..s.selection.start]
                            .char_indices()
                            .next_back()
                            .map_or(0, |(i, _)| i);
                    } else {
                        s.selection.end += s.query[s.selection.end..]
                            .chars()
                            .next()
                            .map_or(0, char::len_utf8);
                    }
                }
                s.replace(None, "");
            }
            "left" | "right" => {
                let pos = if k.key == "left" {
                    s.query[..s.selection.start]
                        .char_indices()
                        .next_back()
                        .map_or(0, |(i, _)| i)
                } else {
                    s.selection.end
                        + s.query[s.selection.end..]
                            .chars()
                            .next()
                            .map_or(0, char::len_utf8)
                };
                s.selection = pos..pos;
            }
            _ => return false,
        }
        cx.notify();
        true
    }
    pub(super) fn switcher_view(&self, c: crate::theme::ChromeColors, cx: &Context<Self>) -> Div {
        let s = self.switcher.as_ref().unwrap();
        let mut list = div()
            .id("switch-results")
            .overflow_y_scroll()
            .track_scroll(&s.scroll)
            .min_h_0();
        let choices = self.choices();
        let height = (68. + 40. * choices.len() as f32).min(388.);
        for (i, (choice, title, host)) in choices.into_iter().enumerate() {
            let current = matches!(choice, Choice::Tab(id) if id == self.active);
            list = list.child(
                div()
                    .id(("switch", i))
                    .role(Role::Button)
                    .aria_label(title.clone())
                    .px_3()
                    .h(px(40.))
                    .border_1()
                    .border_color(transparent_black())
                    .gap_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded_md()
                    .cursor_pointer()
                    .when(i == s.selected, |d| d.border_color(c.muted))
                    .when(current, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .hover(|d| d.bg(c.selected.opacity(0.7)))
                    .child(
                        div()
                            .w(px(14.))
                            .flex_none()
                            .child(if current { "✓" } else { "" }),
                    )
                    .child(div().flex_1().min_w_0().truncate().text_sm().child(title))
                    .child(
                        div()
                            .max_w(relative(0.4))
                            .truncate()
                            .text_xs()
                            .text_color(c.muted)
                            .child(host),
                    )
                    .on_click(cx.listener(move |app, _, w, cx| app.choose(choice.clone(), w, cx))),
            );
        }
        let (text, selection, _) = self.document();
        let field = div()
            .flex()
            .items_center()
            .child(text[..selection.start].to_owned())
            .when(!selection.is_empty(), |d| {
                d.child(
                    div()
                        .bg(c.selected)
                        .child(text[selection.clone()].to_owned()),
                )
            })
            .child(div().w(px(1.)).h(px(17.)).bg(c.ink))
            .child(text[selection.end..].to_owned())
            .when(text.is_empty(), |d| {
                d.child(div().text_color(c.muted).child(if s.ssh_only {
                    "SSH alias or ssh://user@host/path"
                } else {
                    "Search tabs or SSH hosts"
                }))
            });
        div()
            .size_full()
            .pt_8()
            .px_4()
            .flex()
            .justify_center()
            .child(
                div()
                    .w(px(540.))
                    .max_w_full()
                    .h(px(height))
                    .max_h_full()
                    .p_2()
                    .flex()
                    .flex_col()
                    .rounded_xl()
                    .border_1()
                    .border_color(c.border)
                    .bg(c.panel)
                    .shadow_lg()
                    .child(
                        div()
                            .id("switch-query")
                            .flex_none()
                            .overflow_hidden()
                            .role(Role::TextInput)
                            .track_focus(&self.focus)
                            .aria_label(if s.ssh_only {
                                "SSH destination"
                            } else {
                                "Search tabs or SSH hosts"
                            })
                            .aria_value(text.clone())
                            .p_3()
                            .border_b_1()
                            .border_color(c.border)
                            .child(field),
                    )
                    .child(list),
            )
    }
}
impl Switcher {
    pub(crate) fn replace(&mut self, range: Option<Range<usize>>, text: &str) {
        let range = range.unwrap_or_else(|| self.selection.clone());
        if self.query.get(range.clone()).is_none() {
            return;
        }
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        self.query.replace_range(range.clone(), &text);
        let cursor = range.start + text.len();
        self.selection = cursor..cursor;
        self.selected = 0;
        self.scroll.scroll_to_item(0);
    }
}
