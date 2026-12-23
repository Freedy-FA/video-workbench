mod analysis;
mod api;
mod config;
mod covers;
mod models;
mod providers;
mod publish;
mod store;
#[cfg(test)]
mod workflow_tests;

use std::{net::SocketAddr, sync::Arc};

use anyhow::Context;
use axum::Router;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
pub struct AppState {
    pub config: Arc<config::Config>,
    pub store: store::TaskStore,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let config = config::Config::from_env()?;
    config.prepare().await?;
    let port = std::env::var("FRAMEFLOW_PORT")
        .unwrap_or_else(|_| "8787".to_owned())
        .parse::<u16>()
        .context("invalid FRAMEFLOW_PORT")?;
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = TcpListener::bind(address)
        .await
        .with_context(|| format!("bind local workbench at http://{address}"))?;
    let store = store::TaskStore::load(config.data_dir.join("tasks.json")).await?;
    for mut task in store.list().await {
        if matches!(
            task.stage,
            models::Stage::Analyzing | models::Stage::Rendering | models::Stage::Packaging
        ) {
            task.stage = task.resting_stage();
            task.last_error = Some("上次处理被中断，已保留原有结果，请重试。".to_owned());
            store.save(task).await?;
        }
    }
    let state = AppState {
        config: Arc::new(config),
        store,
    };

    let app: Router = api::router(state);
    tracing::info!(url = %format!("http://{address}"), "video workbench is ready");
    println!("Video Workbench is ready: http://{address}");
    axum::serve(listener, app)
        .await
        .context("serve local workbench")?;
    Ok(())
}
