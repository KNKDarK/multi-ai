use crate::{
    agent, config::Config, memory::Memory, model_manager::ModelManager, planner,
    scheduler::Scheduler,
};
use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{
        IntoResponse, Sse,
        sse::{Event, KeepAlive},
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    convert::Infallible,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub scheduler: Arc<Scheduler>,
    pub memory: Arc<Memory>,
    pub models: ModelManager,
    pub phase: Arc<AtomicU8>,
}
impl AppState {
    pub async fn new(
        config: Arc<Config>,
        scheduler: Arc<Scheduler>,
    ) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let memory = Memory::open(&config.memory.database).map_err(std::io::Error::other)?;
        Ok(Self {
            config,
            scheduler,
            memory: Arc::new(memory),
            models: ModelManager::new(),
            phase: Arc::new(AtomicU8::new(0)),
        })
    }
}
#[derive(Deserialize)]
pub struct TaskRequest {
    pub prompt: String,
}
#[derive(Serialize)]
pub struct TaskResponse {
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "taskType")]
    pub task_type: String,
    #[serde(rename = "dispatchStatus")]
    pub dispatch_status: String,
    #[serde(rename = "plannedSteps")]
    pub planned_steps: usize,
    pub message: String,
    #[serde(rename = "modelLoadMs")]
    pub model_load_ms: u64,
    #[serde(rename = "inferenceMs")]
    pub inference_ms: u64,
    #[serde(rename = "ttftMs")]
    pub ttft_ms: u64,
    #[serde(rename = "tokenCount")]
    pub token_count: u64,
    #[serde(rename = "modelSwap")]
    pub model_swap: bool,
}
pub async fn task(State(s): State<AppState>, Json(body): Json<TaskRequest>) -> impl IntoResponse {
    if body.prompt.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"status":400,"error":"Bad Request","message":"prompt must not be blank"})),
        )
            .into_response();
    }
    let p = planner::fallback_plan(&body.prompt);
    let (permit, dispatched) = match s.scheduler.acquire().await {
        Ok(v) => v,
        Err(e) => {
            return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":e}))).into_response();
        }
    };
    let result = agent::execute(&s.config, &p, &body.prompt, &s.memory, &s.models).await;
    drop(permit);
    match result {
        Ok(r) => Json(TaskResponse {
            task_id: format!(
                "{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ),
            task_type: p.task_type,
            dispatch_status: if dispatched { "DISPATCHED" } else { "QUEUED" }.into(),
            planned_steps: p.subtasks.len(),
            message: r.message,
            model_load_ms: r.load_ms,
            inference_ms: r.inference_ms,
            ttft_ms: r.ttft_ms,
            token_count: r.tokens,
            model_swap: r.swapped,
        })
        .into_response(),
        Err(e) => (StatusCode::BAD_GATEWAY, Json(json!({"error":e}))).into_response(),
    }
}
pub async fn health(State(s): State<AppState>) -> Json<Value> {
    let phase = match s.phase.load(Ordering::Relaxed) {
        1 => "WARMING",
        2 => "READY",
        3 => "SWAPPING",
        _ => "COLD",
    };
    Json(
        json!({"status":if phase=="READY"{"UP"}else{"DOWN"},"phase":phase,"queued":s.scheduler.pending()}),
    )
}
pub async fn embed(State(s): State<AppState>, Json(v): Json<Value>) -> impl IntoResponse {
    let texts = if let Some(a) = v["texts"].as_array() {
        a.iter()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect::<Vec<_>>()
    } else if let Some(t) = v["text"].as_str() {
        vec![t.to_owned()]
    } else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"detail":"provide 'text' or 'texts'"})),
        )
            .into_response();
    };
    match s.memory.embed(texts).await {
        Ok(v) => {
            let count = v.len();
            let dims = v.first().map_or(0, Vec::len);
            if count == 1 {
                Json(json!({"embedding":v[0],"dimensions":dims,"count":1})).into_response()
            } else {
                Json(json!({"embeddings":v,"dimensions":dims,"count":count})).into_response()
            }
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error":e}))).into_response(),
    }
}
pub async fn task_stream(
    State(s): State<AppState>,
    Json(body): Json<TaskRequest>,
) -> impl IntoResponse {
    let stream = async_stream::stream! {let plan=planner::fallback_plan(&body.prompt);yield Ok::<Event,Infallible>(Event::default().event("plan_created").data(json!({"taskType":plan.task_type,"subtasks":plan.subtasks}).to_string()));let Ok((permit,_))=s.scheduler.acquire().await else{yield Ok(Event::default().event("done").data(json!({"error":"queue full"}).to_string()));return};match agent::execute(&s.config,&plan,&body.prompt,&s.memory,&s.models).await{Ok(r)=>{yield Ok(Event::default().event("token").data(r.message.clone()));yield Ok(Event::default().event("done").data(json!({"modelLoadMs":r.load_ms,"inferenceMs":r.inference_ms,"ttftMs":r.ttft_ms,"tokenCount":r.tokens,"modelSwap":r.swapped}).to_string()));},Err(e)=>yield Ok(Event::default().event("done").data(json!({"error":e}).to_string()))}drop(permit)};
    Sse::new(stream).keep_alive(KeepAlive::default())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn response_contract_field_names() {
        let r = TaskResponse {
            task_id: "x".into(),
            task_type: "GENERAL".into(),
            dispatch_status: "DISPATCHED".into(),
            planned_steps: 2,
            message: "ok".into(),
            model_load_ms: 0,
            inference_ms: 1,
            ttft_ms: 2,
            token_count: 3,
            model_swap: false,
        };
        let v = serde_json::to_value(r).unwrap();
        for key in [
            "taskId",
            "taskType",
            "dispatchStatus",
            "plannedSteps",
            "message",
            "modelLoadMs",
            "inferenceMs",
            "ttftMs",
            "tokenCount",
            "modelSwap",
        ] {
            assert!(v.get(key).is_some(), "{key}")
        }
    }
}
