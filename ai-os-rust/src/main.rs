mod agent;
mod api;
mod config;
mod memory;
mod metrics;
mod model_manager;
mod planner;
mod scheduler;
mod tools;

use axum::{
    Router,
    routing::{get, post},
};
use config::Config;
use scheduler::Scheduler;
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    tracing_subscriber::fmt().with_env_filter("info").init();
    let config = Arc::new(Config::load("config.toml")?);
    let scheduler = Arc::new(Scheduler::new(
        config.scheduler.queue_capacity,
        config.scheduler.auto_drain,
    ));
    let state = api::AppState::new(config.clone(), scheduler).await?;
    let app = Router::new()
        .route("/task", post(api::task))
        .route("/task/stream", post(api::task_stream))
        .route("/health", get(api::health))
        .route("/embed", post(api::embed))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(&config.server.bind).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
