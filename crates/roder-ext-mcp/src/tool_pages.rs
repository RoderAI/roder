//! Collects a `tools/list` result that a server may split over several pages.

use std::collections::HashSet;

use anyhow::Context;
use serde_json::{Value, json};

use crate::client::McpToolDescriptor;

const MAX_PAGES: usize = 100;

#[derive(Default)]
pub(crate) struct ToolPages {
    tools: Vec<McpToolDescriptor>,
    names: HashSet<String>,
    cursors: HashSet<String>,
}

impl ToolPages {
    /// Adds one page and returns the params that request the next one.
    pub(crate) fn add(&mut self, page: Value) -> anyhow::Result<Option<Value>> {
        let tools = page.get("tools").cloned().unwrap_or_else(|| json!([]));
        let tools: Vec<McpToolDescriptor> =
            serde_json::from_value(tools).context("parse tools/list result")?;
        for tool in tools {
            // A list that changes between pages can repeat a tool.
            if self.names.insert(tool.name.clone()) {
                self.tools.push(tool);
            }
        }
        let Some(cursor) = page
            .get("nextCursor")
            .and_then(Value::as_str)
            .filter(|cursor| !cursor.is_empty())
        else {
            return Ok(None);
        };
        // A cursor seen before starts a loop, so everything has been listed.
        if !self.cursors.insert(cursor.to_string()) {
            return Ok(None);
        }
        anyhow::ensure!(
            self.cursors.len() < MAX_PAGES,
            "tools/list did not end after {MAX_PAGES} pages"
        );
        Ok(Some(json!({ "cursor": cursor })))
    }

    pub(crate) fn into_tools(self) -> Vec<McpToolDescriptor> {
        self.tools
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_cursors_and_keeps_the_first_of_a_repeated_tool() {
        let mut pages = ToolPages::default();
        let next = pages
            .add(json!({"tools": [{"name": "a", "description": "first"}], "nextCursor": "2"}))
            .unwrap();
        assert_eq!(next, Some(json!({"cursor": "2"})));
        let next = pages
            .add(json!({"tools": [{"name": "a"}, {"name": "b"}], "nextCursor": null}))
            .unwrap();
        assert_eq!(next, None);
        let tools = pages.into_tools();
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].description.as_deref(), Some("first"));
    }

    #[test]
    fn a_repeated_cursor_ends_the_list_and_endless_pages_fail() {
        let mut looping = ToolPages::default();
        let page = json!({"tools": [{"name": "a"}], "nextCursor": "same"});
        assert!(looping.add(page.clone()).unwrap().is_some());
        assert!(looping.add(page).unwrap().is_none());

        let mut endless = ToolPages::default();
        let error = (0..1_000)
            .find_map(|n| endless.add(json!({"nextCursor": n.to_string()})).err())
            .unwrap();
        assert!(error.to_string().contains("100 pages"));
    }
}
