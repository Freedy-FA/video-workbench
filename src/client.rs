use std::path::Path;

use anyhow::{Context, Result, bail};
use reqwest::{Client, multipart};
use serde_json::{Value, json};
use tokio::fs;

#[derive(Clone)]
pub struct FrameflowClient {
    http: Client,
    base_url: String,
}

impl FrameflowClient {
    pub fn new(base_url: impl Into<String>) -> Result<Self> {
        let base_url = base_url.into().trim_end_matches('/').to_owned();
        let http = Client::builder().build().context("build HTTP client")?;
        Ok(Self { http, base_url })
    }

    pub async fn get(&self, path: &str) -> Result<Value> {
        let response = self.http.get(self.url(path)).send().await?;
        self.read_json(response).await
    }

    pub async fn post(&self, path: &str, body: Value) -> Result<Value> {
        let response = self.http.post(self.url(path)).json(&body).send().await?;
        self.read_json(response).await
    }

    pub async fn import_video(
        &self,
        file: &Path,
        title: Option<&str>,
        description: &str,
        tags: &[String],
    ) -> Result<Value> {
        let bytes = fs::read(file)
            .await
            .with_context(|| format!("read video file {}", file.display()))?;
        let file_name = file
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("video.mp4")
            .to_owned();
        let part = multipart::Part::bytes(bytes).file_name(file_name);
        let mut form = multipart::Form::new()
            .text("rights_confirmed", "true")
            .part("file", part);
        if let Some(title) = title {
            form = form.text("title", title.to_owned());
        }
        if !description.is_empty() {
            form = form.text("description", description.to_owned());
        }
        if !tags.is_empty() {
            form = form.text("tags", tags.join(","));
        }
        let response = self
            .http
            .post(self.url("/api/import"))
            .multipart(form)
            .send()
            .await?;
        self.read_json(response).await
    }

    pub async fn set_covers(
        &self,
        id: &str,
        portrait: Option<&Path>,
        landscape: Option<&Path>,
    ) -> Result<Value> {
        uuid::Uuid::parse_str(id).context("expected a task UUID")?;
        if portrait.is_none() && landscape.is_none() {
            bail!("choose at least one cover");
        }
        let mut form = multipart::Form::new();
        for (key, file) in [("3x4", portrait), ("4x3", landscape)] {
            if let Some(file) = file {
                if fs::metadata(file).await?.len() > 10 * 1024 * 1024 {
                    bail!("cover is larger than 10 MiB");
                }
                let data = fs::read(file)
                    .await
                    .with_context(|| format!("read cover {}", file.display()))?;
                form = form.part(key, multipart::Part::bytes(data).file_name("cover"));
            }
        }
        let response = self
            .http
            .post(self.url(&format!("/api/tasks/{id}/covers")))
            .multipart(form)
            .send()
            .await?;
        self.read_json(response).await
    }

    async fn read_json(&self, response: reqwest::Response) -> Result<Value> {
        let status = response.status();
        let body = response.text().await.context("read Frameflow response")?;
        let value = serde_json::from_str::<Value>(&body)
            .unwrap_or_else(|_| json!({ "error": body.trim() }));
        if !status.is_success() {
            let message = value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Frameflow request failed");
            bail!("HTTP {}: {message}", status.as_u16());
        }
        Ok(value)
    }

    fn url(&self, path: &str) -> String {
        if path.starts_with("http://") || path.starts_with("https://") {
            path.to_owned()
        } else {
            format!("{}{}", self.base_url, path)
        }
    }
}
