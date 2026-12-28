//! Generic MCP (Model Context Protocol) client extension.
//!
//! Connects to MCP servers over streamable HTTP, discovers their tools at
//! startup, and exposes each remote tool to the agent as
//! `mcp__<server>__<tool>`. Tool calls are forwarded as JSON-RPC
//! `tools/call` requests with either the configured bearer token or, when the
//! server requires it, a thread-scoped bearer token.
//!
//! [`McpManager`] is how Roder itself runs servers: it follows the user's and
//! the project's config files, signs in to servers that ask for it, and swaps
//! tools in and out while the agent runs. [`McpToolsExtension`] serves
//! distributions with a fixed set of servers.
//!
//! [`McpStdioClient`] is the stdio transport for local servers that Roder
//! launches itself (for example the browser-use provider in
//! `roder-ext-browser-use`). It owns the server process group and stops it on
//! shutdown or drop.

pub mod client;
pub mod config;
pub mod extension;
mod line_reader;
pub mod manager;
pub mod oauth;
pub mod stdio;
pub mod stdio_process;
pub mod tool;
mod tool_pages;

pub use client::{
    McpAuthRequired, McpHttpClient, McpRpcError, McpToolAnnotations, McpToolDescriptor,
    McpToolOutcome,
};
pub use config::{McpServerConfig, McpToolCallAuthMode, parse_mcp_servers_json};
pub use extension::{McpManagerExtension, McpToolsExtension};
pub use manager::{McpManager, McpManagerConfig};
pub use stdio::McpStdioClient;
pub use stdio_process::{McpStdioServerConfig, redact_secrets};
pub use tool::{MCP_TOOL_PROVIDER_ID, McpRemoteTool, McpToolContributor, mcp_tool_name};
