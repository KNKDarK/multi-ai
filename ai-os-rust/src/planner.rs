use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Plan {
    pub task_type: String,
    pub model_id: String,
    pub subtasks: Vec<String>,
}
pub fn fallback_plan(text: &str) -> Plan {
    let t = text.to_lowercase();
    let kind = if ["code", "java", "rust", "bug", "debug"]
        .iter()
        .any(|x| t.contains(x))
    {
        "CODING"
    } else if ["research", "compare", "latest", "source"]
        .iter()
        .any(|x| t.contains(x))
    {
        "RESEARCH"
    } else if ["csv", "data", "statistics"].iter().any(|x| t.contains(x)) {
        "DATA"
    } else if ["write", "email", "summarize"]
        .iter()
        .any(|x| t.contains(x))
    {
        "WRITING"
    } else {
        "GENERAL"
    };
    Plan {
        task_type: kind.into(),
        model_id: format!("{}-small", kind.to_lowercase()),
        subtasks: vec![
            "Understand the request and identify needed evidence".into(),
            "Complete the task and verify the result".into(),
        ],
    }
}
