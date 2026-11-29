use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::process::Command;

pub trait Tool: Send + Sync {
    fn name(&self) -> &'static str;
    fn schema(&self) -> Value;
}

pub fn scoped_path(root: &Path, requested: &str) -> Result<PathBuf, String> {
    let rel = Path::new(requested);
    if rel.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        )
    }) {
        return Err("path traversal rejected".into());
    }
    Ok(root.join(rel))
}

pub async fn run_command(
    root: &Path,
    allow: &[String],
    program: &str,
    args: &[String],
) -> Result<String, String> {
    if !allow.iter().any(|p| p == program) {
        return Err("command not allowlisted".into());
    }
    let mut c = Command::new(program);
    c.args(args).current_dir(root).kill_on_drop(true);
    let out = tokio::time::timeout(Duration::from_secs(10), c.output())
        .await
        .map_err(|_| "command timeout".to_string())?
        .map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

pub fn schemas() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "rag_search",
                "parameters": {
                    "type": "object",
                    "properties": { "query": { "type": "string" } },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "rag_store",
                "parameters": {
                    "type": "object",
                    "properties": { "text": { "type": "string" } },
                    "required": ["text"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "read_file",
                "parameters": {
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
                    "required": ["path"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "list_dir",
                "parameters": {
                    "type": "object",
                    "properties": { "path": { "type": "string" } }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "run_command",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "command": { "type": "string" },
                        "args": { "type": "array", "items": { "type": "string" } }
                    },
                    "required": ["command"]
                }
            }
        }
    ])
}

/// Filters tool schemas to only those permitted by an agent's profile.
pub fn schemas_for_allowed(allowed_tools: &[&str]) -> Value {
    let all = schemas().as_array().cloned().unwrap_or_default();
    let filtered: Vec<Value> = all
        .into_iter()
        .filter(|entry| {
            entry["function"]["name"]
                .as_str()
                .is_some_and(|name| allowed_tools.contains(&name))
        })
        .collect();
    Value::Array(filtered)
}

pub fn normalize_call_id(id: &str) -> String {
    let chars: Vec<char> = id.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let mut out: String = chars.into_iter().take(9).collect();
    while out.len() < 9 {
        out.push('0');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal() {
        assert!(scoped_path(Path::new("/tmp/work"), "../secret").is_err());
    }

    #[test]
    fn ids_nine_alnum() {
        assert_eq!(normalize_call_id("call_!1"), "call10000");
    }

    #[test]
    fn filters_profile_tool_subsets() {
        let subset = schemas_for_allowed(&["rag_search", "read_file"]);
        let arr = subset.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["function"]["name"], "rag_search");
        assert_eq!(arr[1]["function"]["name"], "read_file");
    }
}
