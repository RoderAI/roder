use roder_web_search::{HttpSearchContributor, HttpSearchTool};

use crate::client::FirecrawlSearchProvider;

pub const FIRECRAWL_SEARCH_TOOL_NAME: &str = "firecrawl_search";
pub type FirecrawlSearchContributor = HttpSearchContributor<FirecrawlSearchProvider>;
pub type FirecrawlSearchTool = HttpSearchTool<FirecrawlSearchProvider>;
