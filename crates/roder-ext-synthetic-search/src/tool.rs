use roder_web_search::{HttpSearchContributor, HttpSearchTool};

use crate::client::SyntheticSearchProvider;

pub const SYNTHETIC_SEARCH_TOOL_NAME: &str = "synthetic_search";
pub type SyntheticSearchContributor = HttpSearchContributor<SyntheticSearchProvider>;
pub type SyntheticSearchTool = HttpSearchTool<SyntheticSearchProvider>;
