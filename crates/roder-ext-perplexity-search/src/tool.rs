use roder_web_search::{HttpSearchContributor, HttpSearchTool};

use crate::client::PerplexitySearchProvider;

pub const PERPLEXITY_SEARCH_TOOL_NAME: &str = "perplexity_search";
pub type PerplexitySearchContributor = HttpSearchContributor<PerplexitySearchProvider>;
pub type PerplexitySearchTool = HttpSearchTool<PerplexitySearchProvider>;
