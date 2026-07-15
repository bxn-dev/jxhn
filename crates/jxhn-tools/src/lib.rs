//! Dynamically registered, workspace-scoped agent tools.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use async_trait::async_trait;
use jxhn_core::{DynTool, PermissionMode, Tool, ToolContext, ToolError};
use schemars::{JsonSchema, schema_for};
use serde::Deserialize;
use serde_json::{Value, json};

pub const MAX_OUTPUT_BYTES: usize = 64 * 1024;

#[derive(Default)]
pub struct ToolRegistry(BTreeMap<String, DynTool>);

impl ToolRegistry {
    #[must_use]
    pub fn standard() -> Self {
        let mut registry = Self::default();
        registry.register(Echo);
        registry.register(ListFiles);
        registry.register(ReadFile);
        registry
    }

    pub fn register(&mut self, tool: impl Tool + 'static) {
        self.0.insert(tool.name().into(), Arc::new(tool));
    }
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&DynTool> {
        self.0.get(name)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &DynTool)> {
        self.0.iter().map(|(name, tool)| (name.as_str(), tool))
    }

    pub async fn call(
        &self,
        name: &str,
        args: Value,
        context: &ToolContext,
    ) -> Result<Value, ToolError> {
        let tool = self
            .get(name)
            .ok_or_else(|| ToolError::InvalidArguments(format!("unknown tool: {name}")))?;
        for permission in tool.permissions() {
            if context.permissions.mode(permission) != PermissionMode::Allow {
                return Err(ToolError::PermissionDenied((*permission).into()));
            }
        }
        let value = tool.call(args, context).await?;
        Ok(limit_output(value, MAX_OUTPUT_BYTES))
    }
}

fn limit_output(value: Value, max: usize) -> Value {
    let text = value.to_string();
    if text.len() <= max {
        return value;
    }
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    json!({"truncated": true, "output": format!("{}\n[truncated]", &text[..end])})
}

#[derive(Deserialize, JsonSchema)]
struct EchoArgs {
    text: String,
}
struct Echo;

#[async_trait]
impl Tool for Echo {
    fn name(&self) -> &'static str {
        "echo"
    }
    fn description(&self) -> &'static str {
        "Return text unchanged"
    }
    fn parameters(&self) -> Value {
        serde_json::to_value(schema_for!(EchoArgs)).expect("schema serializes")
    }
    fn permissions(&self) -> &'static [&'static str] {
        &[]
    }
    async fn call(&self, args: Value, _: &ToolContext) -> Result<Value, ToolError> {
        let args: EchoArgs = serde_json::from_value(args)
            .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
        Ok(json!({"text": args.text}))
    }
}

#[derive(Deserialize, JsonSchema)]
struct PathArgs {
    path: PathBuf,
}
struct ListFiles;
struct ReadFile;

fn resolve_path(root: &Path, requested: &Path) -> Result<PathBuf, ToolError> {
    let root = root
        .canonicalize()
        .map_err(|error| ToolError::Failed(error.to_string()))?;
    let candidate = if requested.is_absolute() {
        requested.to_path_buf()
    } else {
        root.join(requested)
    };
    let resolved = candidate
        .canonicalize()
        .map_err(|error| ToolError::Failed(error.to_string()))?;
    if !resolved.starts_with(&root) {
        return Err(ToolError::PermissionDenied("path escapes workspace".into()));
    }
    Ok(resolved)
}

#[async_trait]
impl Tool for ListFiles {
    fn name(&self) -> &'static str {
        "list_files"
    }
    fn description(&self) -> &'static str {
        "List a workspace directory"
    }
    fn parameters(&self) -> Value {
        serde_json::to_value(schema_for!(PathArgs)).expect("schema serializes")
    }
    fn permissions(&self) -> &'static [&'static str] {
        &["filesystem.read"]
    }
    async fn call(&self, args: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let args: PathArgs = serde_json::from_value(args)
            .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
        let path = resolve_path(&context.workspace_root, &args.path)?;
        let mut entries = tokio::fs::read_dir(path)
            .await
            .map_err(|error| ToolError::Failed(error.to_string()))?;
        let mut names = Vec::new();
        while let Some(entry) = entries
            .next_entry()
            .await
            .map_err(|error| ToolError::Failed(error.to_string()))?
        {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
        names.sort();
        Ok(json!({"entries": names}))
    }
}

#[async_trait]
impl Tool for ReadFile {
    fn name(&self) -> &'static str {
        "read_file"
    }
    fn description(&self) -> &'static str {
        "Read a UTF-8 workspace file"
    }
    fn parameters(&self) -> Value {
        serde_json::to_value(schema_for!(PathArgs)).expect("schema serializes")
    }
    fn permissions(&self) -> &'static [&'static str] {
        &["filesystem.read"]
    }
    async fn call(&self, args: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let args: PathArgs = serde_json::from_value(args)
            .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
        let path = resolve_path(&context.workspace_root, &args.path)?;
        let content = tokio::fs::read_to_string(path)
            .await
            .map_err(|error| ToolError::Failed(error.to_string()))?;
        Ok(json!({"content": content}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jxhn_core::PermissionSet;
    use tokio_util::sync::CancellationToken;
    use uuid::Uuid;

    fn context(root: PathBuf) -> ToolContext {
        let mut permissions = PermissionSet::default();
        permissions
            .0
            .insert("filesystem.read".into(), PermissionMode::Allow);
        ToolContext {
            workspace_root: root,
            session_id: Uuid::new_v4(),
            cancellation: CancellationToken::new(),
            permissions,
        }
    }

    #[tokio::test]
    async fn traversal_is_rejected() {
        let root = std::env::temp_dir().join(format!("jxhn-{}", Uuid::new_v4()));
        tokio::fs::create_dir(&root).await.unwrap();
        let result = ToolRegistry::standard()
            .call(
                "read_file",
                json!({"path": "../outside"}),
                &context(root.clone()),
            )
            .await;
        assert!(result.is_err());
        tokio::fs::remove_dir(root).await.unwrap();
    }

    #[test]
    fn output_is_limited() {
        assert!(
            limit_output(json!({"x": "a".repeat(100)}), 20)["truncated"]
                .as_bool()
                .unwrap()
        );
    }
}
