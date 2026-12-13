//! Native clipboard records can describe the same file as a path, preview and text.
//! Prefer the original files, then image bytes, and finally ordinary text.
use crossterm::event::Event;
use gpui::{ClipboardEntry, ClipboardItem};
use roder_tui::NativeInput;

pub fn paste(item: ClipboardItem) -> Vec<NativeInput> {
    let mut files = Vec::new();
    let mut images = Vec::new();
    let mut text = String::new();
    for entry in item.into_entries() {
        match entry {
            ClipboardEntry::ExternalPaths(paths) => files.extend(paths.0),
            ClipboardEntry::Image(image) if !image.bytes.is_empty() => {
                images.push(NativeInput::PasteImage {
                    extension: image.format.extension(),
                    bytes: image.bytes,
                });
            }
            ClipboardEntry::Image(_) => {}
            ClipboardEntry::String(s) => text.push_str(s.text()),
        }
    }
    if !files.is_empty() {
        vec![NativeInput::AttachFiles(files)]
    } else if images.is_empty() && !text.is_empty() {
        vec![NativeInput::Event(Event::Paste(text))]
    } else {
        images
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{ExternalPaths, Image, ImageFormat};

    #[test]
    fn a_single_paste_attaches_only_one_representation() {
        let mut item = ClipboardItem::new_string("Caption".into());
        assert!(
            matches!(paste(item.clone()).as_slice(), [NativeInput::Event(Event::Paste(s))] if s == "Caption")
        );
        item.entries.push(ClipboardEntry::Image(Image::from_bytes(
            ImageFormat::Png,
            vec![1, 2],
        )));
        assert!(
            matches!(paste(item.clone()).as_slice(), [NativeInput::PasteImage {extension:"png",bytes}] if bytes == &[1,2])
        );
        item.entries
            .push(ClipboardEntry::ExternalPaths(ExternalPaths(
                ["a.png".into(), "b.png".into()].into_iter().collect(),
            )));
        assert!(
            matches!(paste(item).as_slice(), [NativeInput::AttachFiles(paths)] if paths.len()==2)
        );
    }
}
