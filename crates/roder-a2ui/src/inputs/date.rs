use super::*;
use chrono::{Datelike, Days, Local, Months, NaiveDate, NaiveTime};

#[derive(Clone, Copy)]
enum Picker {
    Closed,
    Month(NaiveDate),
    Time,
}

#[derive(Clone, Copy)]
struct Schedule {
    has_date: bool,
    has_time: bool,
    day: Option<NaiveDate>,
    time: Option<NaiveTime>,
    first: Option<NaiveDate>,
    last: Option<NaiveDate>,
    earliest: Option<NaiveTime>,
    latest: Option<NaiveTime>,
    step: usize,
}

fn parse(v: &Value) -> (Option<NaiveDate>, Option<NaiveTime>) {
    let s = v.as_str().unwrap_or_default();
    let (date, time) = match s.split_once('T') {
        Some((date, time)) => (date.parse().ok(), time),
        None if s.contains(':') => (None, s),
        None => return (s.parse().ok(), None),
    };
    // Pick wall-clock values as written. Applying the machine's time zone
    // could move both the selection and its bounds onto a different day.
    let clock = time
        .strip_suffix('Z')
        .unwrap_or(time)
        .parse()
        .ok()
        .or_else(|| NaiveTime::parse_from_str(time, "%H:%M%:z").ok())
        .or_else(|| NaiveTime::parse_from_str(time, "%H:%M:%S%.f%:z").ok());
    (date, clock)
}

impl Schedule {
    fn new(p: &Value) -> Self {
        let (day, time) = parse(&p["value"]);
        let (first, earliest) = parse(&p["min"]);
        let (last, latest) = parse(&p["max"]);
        let has_time = p["enableTime"] == true;
        Self {
            has_date: !has_time || p["enableDate"] == true,
            has_time,
            day,
            time,
            first,
            last,
            earliest,
            latest,
            step: p["timeStep"].as_u64().unwrap_or(1).clamp(1, 1440) as usize,
        }
    }

    fn default_day(&self) -> NaiveDate {
        let day = self.day.unwrap_or_else(|| Local::now().date_naive());
        day.max(self.first.unwrap_or(day))
            .min(self.last.unwrap_or(NaiveDate::MAX))
    }

    fn times(&self, day: NaiveDate) -> impl Iterator<Item = NaiveTime> {
        let min = self
            .earliest
            .filter(|_| !self.has_date || self.first.is_none_or(|d| d == day));
        let max = self
            .latest
            .filter(|_| !self.has_date || self.last.is_none_or(|d| d == day));
        (0..1440)
            .step_by(self.step)
            .filter_map(|minutes| NaiveTime::from_num_seconds_from_midnight_opt(minutes * 60, 0))
            .filter(move |time| {
                if !self.has_date
                    && let (Some(min), Some(max)) = (min, max)
                    && min > max
                {
                    *time >= min || *time <= max
                } else {
                    min.is_none_or(|min| *time >= min) && max.is_none_or(|max| *time <= max)
                }
            })
    }

    fn choose(&self, day: NaiveDate) -> Option<NaiveTime> {
        if self.first.is_some_and(|min| day < min) || self.last.is_some_and(|max| day > max) {
            return None;
        }
        if !self.has_time {
            return Some(NaiveTime::MIN);
        }
        self.time
            .filter(|t| self.times(day).any(|v| v == *t))
            .or_else(|| self.times(day).next())
    }

    fn value(&self, day: NaiveDate, time: NaiveTime) -> Value {
        let t = time.format("%H:%M");
        Value::String(if !self.has_date {
            t.to_string()
        } else if self.has_time {
            format!("{day}T{t}")
        } else {
            day.to_string()
        })
    }
}

fn show(state: &Entity<Picker>, view: Picker, cx: &mut App) {
    state.update(cx, |p, cx| {
        *p = view;
        cx.notify()
    })
}

impl Input<'_> {
    pub(super) fn date(&self, w: &mut Window, cx: &mut App) -> AnyElement {
        let schedule = Schedule::new(self.props);
        let popup = w.use_keyed_state(self.id.clone(), cx, |_, _| Picker::Closed);
        let view = if self.disabled() {
            Picker::Closed
        } else {
            *popup.read(cx)
        };
        let mut controls = div().flex().items_center().gap(px(6.)).flex_wrap();
        let theme = self.theme;
        let date = schedule.default_day();
        if schedule.has_date {
            let placeholder = self.props["placeholder"].as_str().unwrap_or("Choose date");
            let caption = schedule.day.map_or_else(
                || placeholder.to_owned(),
                |d| d.format("%b %-d, %Y").to_string(),
            );
            let state = popup.clone();
            let target = if matches!(view, Picker::Month(_)) {
                Picker::Closed
            } else {
                Picker::Month(date)
            };
            controls = controls.child(
                button(
                    "day",
                    self.accessible(),
                    theme,
                    self.disabled(),
                    move |_, _, cx| show(&state, target, cx),
                )
                .aria_expanded(matches!(view, Picker::Month(_)))
                .aria_value(caption.clone())
                .bg(theme.bg)
                .border_color(theme.border)
                .px(px(9.))
                .py(px(3.))
                .child(caption)
                .child("⌄"),
            );
        }
        if schedule.has_time {
            let caption = schedule.time.map_or_else(
                || "Choose time".to_owned(),
                |t| t.format("%H:%M").to_string(),
            );
            let state = popup.clone();
            let target = if matches!(view, Picker::Time) {
                Picker::Closed
            } else {
                Picker::Time
            };
            controls = controls.child(
                button(
                    "time",
                    format!("{} time", self.accessible()),
                    theme,
                    self.disabled(),
                    move |_, _, cx| show(&state, target, cx),
                )
                .aria_expanded(matches!(view, Picker::Time))
                .aria_value(caption.clone())
                .bg(theme.bg)
                .border_color(theme.border)
                .px(px(9.))
                .py(px(3.))
                .child(caption)
                .child("⌄"),
            );
        }
        if self.props["clearable"] == true && (schedule.day.is_some() || schedule.time.is_some()) {
            let state = popup.clone();
            let change = self.change.clone();
            controls = controls.child(
                button(
                    "clear",
                    "Clear".into(),
                    theme,
                    self.disabled(),
                    move |_, w, cx| {
                        show(&state, Picker::Closed, cx);
                        change("value", Value::String(String::new()), w, cx);
                    },
                )
                .text_color(theme.muted)
                .child("Clear"),
            );
        }
        let close = popup.clone();
        let container = div().flex().flex_col().gap(px(5.)).child(controls).when(
            !matches!(view, Picker::Closed),
            |d| {
                d.on_key_down(move |e, w, cx| {
                    if e.keystroke.key == "escape" {
                        show(&close, Picker::Closed, cx);
                        cx.stop_propagation();
                        w.prevent_default();
                    }
                })
            },
        );
        match view {
            Picker::Closed => container,
            Picker::Month(month) => container.child(self.calendar(popup, schedule, month)),
            Picker::Time => {
                let times: Vec<_> = schedule.times(date).collect();
                let change = self.change.clone();
                let height = px(28. * times.len().min(6) as f32);
                container.child(
                    uniform_list("times", times.len(), move |range, _, _| {
                        range
                            .map(|index| {
                                let time = times[index];
                                let label = time.format("%H:%M").to_string();
                                let action = change.clone();
                                let state = popup.clone();
                                button(
                                    ("time", index),
                                    label.clone(),
                                    theme,
                                    false,
                                    move |_, w, cx| {
                                        show(&state, Picker::Closed, cx);
                                        action("value", schedule.value(date, time), w, cx)
                                    },
                                )
                                .px(px(8.))
                                .h(px(28.))
                                .child(label)
                                .when(
                                    schedule.time == Some(time),
                                    |d| {
                                        d.bg(theme.accent.opacity(0.12))
                                            .font_weight(FontWeight::SEMIBOLD)
                                    },
                                )
                            })
                            .collect::<Vec<_>>()
                    })
                    .h(height)
                    .w(px(112.)),
                )
            }
        }
        .into_any_element()
    }

    fn calendar(&self, popup: Entity<Picker>, schedule: Schedule, month: NaiveDate) -> Div {
        let theme = self.theme;
        let first = month.with_day(1).unwrap_or(month);
        let navigation = |id: &'static str,
                          label: &'static str,
                          icon: &'static str,
                          target: Option<NaiveDate>| {
            let state = popup.clone();
            button(
                id,
                label.into(),
                theme,
                target.is_none(),
                move |_, _, cx| {
                    if let Some(date) = target {
                        show(&state, Picker::Month(date), cx)
                    }
                },
            )
            .justify_center()
            .min_h(px(27.))
            .w(px(28.))
            .child(icon)
        };
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .child(navigation(
                "prev",
                "Previous month",
                "‹",
                first.checked_sub_months(Months::new(1)),
            ))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(month.format("%B %Y").to_string()),
            )
            .child(navigation(
                "next",
                "Next month",
                "›",
                first.checked_add_months(Months::new(1)),
            ));
        let mut panel = div()
            .w_full()
            .max_w(px(266.))
            .rounded(px(10.))
            .bg(theme.bg)
            .p(px(7.))
            .child(header)
            .child(
                div()
                    .flex()
                    .children(["M", "T", "W", "T", "F", "S", "S"].map(|d| {
                        div()
                            .flex_1()
                            .text_center()
                            .text_color(theme.muted)
                            .child(d)
                    })),
            );
        let offset = first.weekday().num_days_from_monday() as usize;
        for week in 0..6 {
            let mut row = div().flex();
            let mut populated = false;
            for column in 0..7 {
                let date = (week * 7 + column as usize)
                    .checked_sub(offset)
                    .and_then(|delta| first.checked_add_days(Days::new(delta as u64)))
                    .filter(|d| d.month() == month.month());
                let Some(day) = date else {
                    row = row.child(div().flex_1());
                    continue;
                };
                populated = true;
                let time = schedule.choose(day);
                let change = self.change.clone();
                let state = popup.clone();
                let active = schedule.day == Some(day);
                row = row.child(
                    button(
                        ("day", day.day() as usize),
                        day.to_string(),
                        theme,
                        time.is_none(),
                        move |_, w, cx| {
                            if let Some(time) = time {
                                show(&state, Picker::Closed, cx);
                                change("value", schedule.value(day, time), w, cx);
                            }
                        },
                    )
                    .flex_1()
                    .justify_center()
                    .min_h(px(27.))
                    .aria_selected(active)
                    .when(time.is_none(), |d| d.opacity(0.4))
                    .when(active, |d| {
                        d.bg(theme.accent.opacity(0.2))
                            .font_weight(FontWeight::BOLD)
                    })
                    .child(day.day().to_string()),
                );
            }
            if populated {
                panel = panel.child(row)
            }
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn limits_the_first_and_last_day_and_steps_by_minutes() {
        let s = Schedule::new(
            &json!({"enableDate":true,"enableTime":true,"min":"2028-02-29T10:25","max":"2028-03-01T11:00","timeStep":30}),
        );
        let day = s.first.unwrap();
        assert_eq!(s.choose(day.pred_opt().unwrap()), None);
        assert_eq!(s.value(day, s.choose(day).unwrap()), "2028-02-29T10:30");
        assert_eq!(s.times(s.last.unwrap()).count(), 23);
        let t = Schedule::new(&json!({"enableTime":true,"enableDate":false,"value":"12:30"}));
        assert_eq!(t.value(day, t.time.unwrap()), "12:30");
    }

    #[test]
    fn picks_time_only_when_enable_date_is_omitted_and_time_is_enabled() {
        let s = Schedule::new(&json!({"enableTime":true,"value":"10:30-04:00",
            "min":"10:00+02:00","max":"11:00:00+02:00","timeStep":30}));
        assert!(!s.has_date);
        assert_eq!(s.value(s.default_day(), s.time.unwrap()), "10:30");
        assert_eq!(s.times(s.default_day()).count(), 3);
        let d = Schedule::new(&json!({"value":"2028-02-29"}));
        assert!(d.has_date && !d.has_time);
        assert_eq!(parse(&json!("2028-02-29T10:00+02:00")), (d.day, s.earliest));
    }

    #[test]
    fn time_only_bounds_can_cross_midnight() {
        let t =
            Schedule::new(&json!({"enableTime":true,"min":"22:00","max":"02:00","timeStep":60}));
        assert_eq!(t.times(t.default_day()).count(), 5);
    }
}
