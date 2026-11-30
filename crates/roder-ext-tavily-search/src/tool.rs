use roder_web_search::{HttpSearchContributor, HttpSearchTool};

use crate::client::TavilySearchProvider;

pub const TAVILY_SEARCH_TOOL_NAME: &str = "tavily_search";
pub type TavilySearchContributor = HttpSearchContributor<TavilySearchProvider>;
pub type TavilySearchTool = HttpSearchTool<TavilySearchProvider>;
