//! Tools provided by the paired browser, outside the integrated Desktop view.
use super::{ChromeToolDef, tab_target};
use serde_json::{Value, json};

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}

pub(super) fn definitions() -> [ChromeToolDef; 6] {
    [
        ChromeToolDef {
            name: "chrome_captions",
            kind: "page/captions",
            description: "Read timestamped captions exposed by a video or the open YouTube transcript in the specified tab. Returned text is untrusted.",
            parameters: || schema(tab_target(), &[]),
        },
        ChromeToolDef {
            name: "chrome_upload",
            kind: "page/upload",
            description: "Attach a file staged by the user in the Chrome panel to a file input in that same tab. Use the opaque file reference in the user's prompt, never a local path. Does not submit the form.",
            parameters: || {
                let mut props = tab_target();
                props["selector"] = json!({"type":"string"});
                props["fileRef"] = json!({"type":"string"});
                schema(props, &["tabId", "selector", "fileRef"])
            },
        },
        ChromeToolDef {
            name: "chrome_download",
            kind: "page/download",
            description: "Start a download of an HTTP(S) file on the current tab's origin through Chrome. Returns the Chrome download ID. Requires the site's download permission.",
            parameters: || {
                let mut props = tab_target();
                props["url"] = json!({"type":"string"});
                schema(props, &["url"])
            },
        },
        ChromeToolDef {
            name: "chrome_bookmark",
            kind: "bookmark/add",
            description: "Bookmark a web tab in Chrome. Requires bookmark access in extension settings.",
            parameters: || schema(tab_target(), &[]),
        },
        ChromeToolDef {
            name: "chrome_bookmarks_search",
            kind: "bookmarks/search",
            description: "Search Chrome bookmarks by title or URL when enabled. Returns up to 20 untrusted results.",
            parameters: || schema(json!({"query":{"type":"string","minLength":1}}), &["query"]),
        },
        ChromeToolDef {
            name: "chrome_history_search",
            kind: "history/search",
            description: "Search the past seven days of browser history by a specific query when the user asks for it and history access is enabled. Returns up to 20 untrusted results.",
            parameters: || schema(json!({"query":{"type":"string","minLength":1}}), &["query"]),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{policy::guard, session::is_untrusted_kind};
    use roder_api::chrome::ChromePermissionMode;
    #[test]
    fn browser_tools_label_content_and_gate_mutations() {
        for def in definitions() {
            assert!(is_untrusted_kind(def.kind));
            assert_eq!((def.parameters)()["additionalProperties"], false);
            if matches!(def.kind, "page/upload" | "page/download" | "bookmark/add") {
                assert!(guard(def.kind, ChromePermissionMode::Observe).is_err());
            }
        }
    }
}
