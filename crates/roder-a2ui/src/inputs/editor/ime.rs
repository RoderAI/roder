use super::*;

fn byte(text: &str, units: usize) -> usize {
    let mut start = 0;
    for (i, c) in text.char_indices() {
        start += c.len_utf16();
        if start > units {
            return i;
        }
    }
    text.len()
}

fn bytes(text: &str, r: Range<usize>) -> Range<usize> {
    byte(text, r.start)..byte(text, r.end.max(r.start))
}

fn units(text: &str, r: Range<usize>) -> Range<usize> {
    text[..r.start].encode_utf16().count()..text[..r.end].encode_utf16().count()
}

fn replacement(
    text: &str,
    marked: Option<Range<usize>>,
    platform: Option<Range<usize>>,
    selection: Range<usize>,
) -> Range<usize> {
    // A preedit already occupies bytes in the editor. Subsequent IME updates
    // replace it, even if the platform supplies a separate UTF-16 range.
    marked
        .or_else(|| platform.map(|r| bytes(text, r)))
        .unwrap_or(selection)
}

impl Editor {
    fn insert(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Range<usize> {
        let range = replacement(&self.text, self.mark.take(), r, self.selection());
        let mut insert = s.replace("\r\n", "\n").replace('\r', "\n");
        if self.config.role != Role::MultilineTextInput {
            insert = insert.replace('\n', " ")
        }
        let first = range.start;
        self.text.replace_range(range, &insert);
        self.select(first + insert.len(), false, w, cx);
        w.notify_text_input_changed(&self.focus);
        first..self.cursor
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let r = bytes(&self.text, r);
        *actual = Some(units(&self.text, r.clone()));
        Some(self.text[r].to_owned())
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: units(&self.text, self.selection()),
            reversed: self.cursor < self.anchor,
        })
    }
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let range = bytes(&self.text, r);
        self.anchor = range.start;
        self.select(range.end, true, w, cx);
    }
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.mark.clone().map(|r| units(&self.text, r))
    }
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.mark.is_some() {
            self.commit(w, cx);
            w.notify_text_input_changed(&self.focus);
            cx.notify();
        }
    }
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.disabled {
            return;
        }
        self.insert(r, s, w, cx);
        self.commit(w, cx);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        selected: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.config.disabled {
            return;
        }
        let inserted = self.insert(r, s, w, cx);
        if let Some(selected) = selected {
            let relative = bytes(&self.text[inserted.clone()], selected);
            self.anchor = inserted.start + relative.start;
            self.cursor = inserted.start + relative.end;
        }
        self.mark = (!inserted.is_empty()).then_some(inserted);
    }
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        let range = bytes(&self.text, r);
        let start = layout.position_for_index(self.display_index(range.start))?;
        let end = layout.position_for_index(self.display_index(range.end))?;
        Some(Bounds::new(
            start,
            size(
                (end.x - start.x).max(px(1.)),
                layout.line_height() + end.y - start.y,
            ),
        ))
    }
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.text[..self.index_at(p)].encode_utf16().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_utf16_round_trip_around_surrogates() {
        let text = "💡a漢";
        assert_eq!(&text[bytes(text, 0..2)], "💡");
        assert_eq!(&text[bytes(text, 1..100)], text);
        assert_eq!(units(text, bytes(text, 2..4)), 2..4);
    }

    #[test]
    fn commits_over_the_current_preedit_even_with_a_platform_range() {
        let mut text = "💡かな!".to_owned();
        let mark = bytes(&text, 2..4);
        let range = replacement(&text, Some(mark), Some(4..4), 0..0);
        text.replace_range(range, "仮名");
        assert_eq!(text, "💡仮名!");
        assert_eq!(replacement(&text, None, Some(2..4), 0..0), 4..10);
    }
}
