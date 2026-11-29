use serde::Deserialize;
use std::{collections::HashMap, fs};

#[derive(Clone, Deserialize)]
pub struct Config {
    pub server: Server,
    pub scheduler: SchedulerConfig,
    pub model: ModelConfig,
    pub memory: MemoryConfig,
    pub agent: AgentConfig,
    pub tools: ToolConfig,
}
#[derive(Clone, Deserialize)]
pub struct Server {
    pub bind: String,
}
#[derive(Clone, Deserialize)]
pub struct SchedulerConfig {
    pub queue_capacity: usize,
    pub auto_drain: bool,
}
#[derive(Clone, Deserialize)]
pub struct ModelConfig {
    pub binary: String,
    pub model_dir: String,
    pub catalog: HashMap<String, String>,
    pub port: u16,
    pub idle_ttl_secs: u64,
    pub start_timeout_secs: u64,
    pub request_timeout_secs: u64,
    pub max_tokens: u32,
    pub gpu_layers: i32,
    pub threads: u32,
    pub batch_size: u32,
    pub ubatch_size: u32,
    pub device: Option<String>,
    pub model_vram_mb: HashMap<String, u64>,
}
#[derive(Clone, Deserialize)]
pub struct MemoryConfig {
    pub database: String,
    pub embedding_model: String,
}
#[derive(Clone, Deserialize)]
pub struct AgentConfig {
    pub max_iterations: usize,
    pub max_tokens: u32,
    pub profiles: HashMap<String, AgentProfile>,
}
#[derive(Clone, Deserialize)]
pub struct AgentProfile {
    pub system_prompt: String,
    pub tools: Vec<String>,
    pub preferred_model_id: String,
    pub temperature: f32,
    pub max_tokens: u32,
}
#[derive(Clone, Deserialize)]
pub struct ToolConfig {
    pub workspace_root: String,
    pub command_allowlist: Vec<String>,
}
impl Config {
    pub fn load(path: &str) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        Ok(toml::from_str(&fs::read_to_string(path)?)?)
    }
}
