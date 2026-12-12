use std::future::Future;
use std::pin::Pin;

use serde_json::Value;

use crate::config::VaultConfig;
use crate::mcp::protocol::{CallToolResult, RpcError, ToolSchema};
use crate::vault::{Vault, VaultError};

pub mod capture;
pub mod editing;
pub mod files;
pub mod graph;
pub mod maintenance;
pub mod periodic;
pub mod search;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone)]
pub struct ToolContext {
    pub vault_config: VaultConfig,
}

impl ToolContext {
    pub fn open_vault(&self) -> Result<Vault, VaultError> {
        Vault::new(&self.vault_config.path)
    }
}

pub struct ToolEntry {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: fn() -> Value,
    pub call: fn(ToolContext, Value) -> BoxFuture<'static, Result<CallToolResult, RpcError>>,
}

pub fn boxed<F>(fut: F) -> BoxFuture<'static, Result<CallToolResult, RpcError>>
where
    F: Future<Output = Result<CallToolResult, RpcError>> + Send + 'static,
{
    Box::pin(fut)
}

pub fn all_tools() -> Vec<ToolEntry> {
    let mut tools = Vec::with_capacity(23);
    tools.extend(files::tools());
    tools.extend(editing::tools());
    tools.extend(search::tools());
    tools.extend(periodic::tools());
    tools.extend(graph::tools());
    tools.extend(capture::tools());
    tools.extend(maintenance::tools());
    tools
}

pub fn list_schemas() -> Vec<ToolSchema> {
    all_tools()
        .into_iter()
        .map(|tool| ToolSchema {
            name: tool.name,
            description: tool.description,
            input_schema: (tool.input_schema)(),
        })
        .collect()
}

pub fn find_tool(name: &str) -> Option<ToolEntry> {
    all_tools().into_iter().find(|tool| tool.name == name)
}
