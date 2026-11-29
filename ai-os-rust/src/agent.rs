use crate::{
    config::{AgentProfile, Config},
    memory::Memory,
    model_manager::ModelManager,
    planner::Plan,
    tools,
};
use serde_json::{Value, json};
use std::time::Instant;

pub struct AgentResult {
    pub message: String,
    pub load_ms: u64,
    pub inference_ms: u64,
    pub ttft_ms: u64,
    pub tokens: u64,
    pub swapped: bool,
}
pub async fn execute(
    config: &Config,
    plan: &Plan,
    prompt: &str,
    memory: &Memory,
    models: &ModelManager,
) -> Result<AgentResult, String> {
    let profile = config
        .agent
        .profiles
        .get(&plan.task_type)
        .or_else(|| config.agent.profiles.get("GENERAL"))
        .ok_or("missing agent profile")?;
    let filename = config
        .model
        .catalog
        .get(&plan.model_id)
        .ok_or("unknown model id")?;
    let path = std::path::Path::new(&config.model.model_dir).join(filename);
    let args = server_args(&config.model);
    let start = Instant::now();
    let swapped = models
        .load(
            &plan.model_id,
            path,
            &config.model.binary,
            config.model.port,
            &args,
        )
        .await?;
    let load_ms = start.elapsed().as_millis() as u64;
    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{}/v1/chat/completions", config.model.port);
    let mut messages = vec![
        json!({"role":"system","content":profile.system_prompt}),
        json!({"role":"user","content":prompt}),
    ];
    let began = Instant::now();
    let mut ttft = 0;
    let mut tokens = 0;
    for _ in 0..config.agent.max_iterations {
        let response=client.post(&url).timeout(std::time::Duration::from_secs(config.model.request_timeout_secs)).json(&json!({"model":"local","messages":messages,"tools":tools::schemas(),"temperature":profile.temperature,"max_tokens":profile.max_tokens,"stream":false})).send().await.map_err(|e|e.to_string())?.error_for_status().map_err(|e|e.to_string())?.json::<Value>().await.map_err(|e|e.to_string())?;
        if ttft == 0 {
            ttft = began.elapsed().as_millis() as u64
        }
        let choice = &response["choices"][0];
        let msg = &choice["message"];
        if let Some(calls) = msg["tool_calls"].as_array() {
            messages.push(msg.clone());
            for call in calls {
                let id = tools::normalize_call_id(call["id"].as_str().unwrap_or("call000000"));
                let name = call["function"]["name"].as_str().unwrap_or("");
                let args: Value =
                    serde_json::from_str(call["function"]["arguments"].as_str().unwrap_or("{}"))
                        .unwrap_or(json!({}));
                let result = match name {
                    "rag_search" => memory
                        .search(args["query"].as_str().unwrap_or("").into(), 5)
                        .await?
                        .join("\n"),
                    "rag_store" => {
                        memory
                            .store(args["text"].as_str().unwrap_or("").into())
                            .await?;
                        "stored".into()
                    }
                    "read_file" => {
                        let p = tools::scoped_path(
                            std::path::Path::new(&config.tools.workspace_root),
                            args["path"].as_str().unwrap_or(""),
                        )?;
                        tokio::fs::read_to_string(p)
                            .await
                            .map_err(|e| e.to_string())?
                    }
                    "list_dir" => {
                        let p = tools::scoped_path(
                            std::path::Path::new(&config.tools.workspace_root),
                            args["path"].as_str().unwrap_or("."),
                        )?;
                        let mut rd = tokio::fs::read_dir(p).await.map_err(|e| e.to_string())?;
                        let mut out = vec![];
                        while let Some(e) = rd.next_entry().await.map_err(|e| e.to_string())? {
                            out.push(e.file_name().to_string_lossy().to_string())
                        }
                        out.join("\n")
                    }
                    "run_command" => {
                        let command = args["command"].as_str().unwrap_or("");
                        let av = args["args"]
                            .as_array()
                            .map(|a| {
                                a.iter()
                                    .filter_map(|x| x.as_str().map(str::to_owned))
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default();
                        tools::run_command(
                            std::path::Path::new(&config.tools.workspace_root),
                            &config.tools.command_allowlist,
                            command,
                            &av,
                        )
                        .await?
                    }
                    _ => "unknown tool".into(),
                };
                messages.push(json!({"role":"tool","tool_call_id":id,"content":result}));
            }
            continue;
        }
        let text = msg["content"].as_str().unwrap_or("").to_string();
        tokens = text.split_whitespace().count() as u64;
        return Ok(AgentResult {
            message: text,
            load_ms,
            inference_ms: began.elapsed().as_millis() as u64,
            ttft_ms: ttft,
            tokens,
            swapped,
        });
    }
    Err("max_iterations reached before assistant stop".into())
}
fn server_args(c: &crate::config::ModelConfig) -> Vec<String> {
    let mut a = vec![
        "--n-gpu-layers".into(),
        c.gpu_layers.to_string(),
        "--threads".into(),
        c.threads.to_string(),
        "--batch-size".into(),
        c.batch_size.to_string(),
        "--ubatch-size".into(),
        c.ubatch_size.to_string(),
    ];
    if let Some(d) = &c.device {
        a.extend(["--device".into(), d.clone()])
    }
    a
}
pub fn tool_id(id: &str) -> String {
    tools::normalize_call_id(id)
}
pub fn profile_for<'a>(c: &'a Config, kind: &str) -> Option<&'a AgentProfile> {
    c.agent.profiles.get(kind)
}
