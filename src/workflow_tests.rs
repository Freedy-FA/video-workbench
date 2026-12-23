use crate::{
    AppState, api,
    config::Config,
    models::{Stage, VideoTask},
    store::TaskStore,
};
use reqwest::{
    Client, StatusCode,
    multipart::{Form, Part},
};
use serde_json::json;
use std::{path::PathBuf, sync::Arc};
use tokio::net::TcpListener;

struct TestRoot(PathBuf);
impl Drop for TestRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(w, h)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

#[tokio::test]
async fn covers_and_latest_copy_survive_local_export() -> anyhow::Result<()> {
    let root = TestRoot(std::env::temp_dir().join(uuid::Uuid::new_v4().to_string()));
    let config = Config {
        data_dir: root.0.clone(),
        ffmpeg_command: String::new(),
        ffprobe_command: String::new(),
        upload_max_bytes: 1024 * 1024,
    };
    config.prepare().await?;
    let path = root.0.join("tasks.json");
    let store = TaskStore::load(path.clone()).await?;
    let mut task = VideoTask::new(Stage::Imported, "旧标题".to_owned());
    let src = root.0.join("media/video.mp4");
    tokio::fs::write(&src, b"local video bytes").await?;
    task.file_path = Some(src.display().to_string());
    let task = store.save(task).await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/api/tasks/{}", listener.local_addr()?, task.id);
    let app = api::router(AppState {
        config: Arc::new(config),
        store: store.clone(),
    });
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let http = Client::builder().no_proxy().build()?;
    let covers = format!("{url}/covers");
    let upload = |wide| {
        Form::new()
            .part("3x4", Part::bytes(png(30, 40)))
            .part("4x3", Part::bytes(wide))
    };
    let invalid = http
        .post(&covers)
        .multipart(upload(png(30, 40)))
        .send()
        .await?;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
    assert!(store.get(&task.id).await.unwrap().covers.is_empty());
    let saved = http
        .post(&covers)
        .multipart(upload(png(40, 30)))
        .send()
        .await?
        .error_for_status()?
        .json::<VideoTask>()
        .await?;
    assert_eq!(saved.covers.len(), 2);
    assert!(store.save(task.clone()).await.is_err());
    let endpoint = format!("{url}/publish");
    let mut params = json!({"rights_confirmed":false,"platforms":["douyin"],"creative_statement":"none","metadata":{"title":" 新标题 ","description":"正文\n出处","tags":["#校园 #校徽","校园"]}});
    assert_eq!(
        http.post(&endpoint).json(&params).send().await?.status(),
        StatusCode::BAD_REQUEST
    );
    params["rights_confirmed"] = json!(true);
    params["expected_updated_at"] = json!(task.updated_at);
    assert_eq!(
        http.post(&endpoint).json(&params).send().await?.status(),
        StatusCode::CONFLICT
    );
    params["expected_updated_at"] = json!(saved.updated_at);
    let result = http
        .post(&endpoint)
        .json(&params)
        .send()
        .await?
        .error_for_status()?
        .json::<VideoTask>()
        .await?;
    assert_eq!(result.stage, Stage::Packaged);
    let manifest = result.publish_manifest.unwrap();
    assert_eq!(manifest.covers.len(), 2);
    assert_eq!(manifest.creative_statement, "none");
    assert_eq!(manifest.tags, ["校园", "校徽"]);
    let pkg = format!("{url}/package");
    assert_eq!(
        http.get(format!("{pkg}/caption.txt"))
            .send()
            .await?
            .text()
            .await?,
        "新标题\n正文\n出处\n#校园 #校徽"
    );
    assert_eq!(
        http.get(format!("{pkg}/cover-4x3.png"))
            .send()
            .await?
            .bytes()
            .await?,
        png(40, 30)
    );
    let partial = http
        .get(format!("{pkg}/video.mp4"))
        .header("Range", "bytes=0-4")
        .send()
        .await?;
    assert_eq!(partial.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(partial.bytes().await?, "local");
    assert_eq!(
        http.get(format!("{pkg}/other.png")).send().await?.status(),
        StatusCode::NOT_FOUND
    );
    let meta = format!("{url}/metadata");
    let same = http
        .post(&meta)
        .json(&params["metadata"])
        .send()
        .await?
        .json::<VideoTask>()
        .await?;
    assert_eq!(same.stage, Stage::Packaged);
    params["metadata"]["title"] = json!("再次修改");
    let changed = http
        .post(&meta)
        .json(&params["metadata"])
        .send()
        .await?
        .json::<VideoTask>()
        .await?;
    assert!(changed.publish_manifest.is_none());
    assert_eq!(
        http.get(format!("{pkg}/manifest.json"))
            .send()
            .await?
            .status(),
        StatusCode::NOT_FOUND
    );
    let reloaded = TaskStore::load(path).await?.get(&task.id).await.unwrap();
    assert_eq!(reloaded.covers, saved.covers);
    assert_eq!(reloaded.title, "再次修改");
    assert!(
        PathBuf::from(result.package_dir.unwrap())
            .join("manifest.json")
            .is_file()
    );
    server.abort();
    Ok(())
}

#[test]
fn legacy_records_with_no_covers_are_still_readable() {
    let task = VideoTask::new(Stage::Packaged, "旧任务".into());
    let mut old = serde_json::to_value(&task).unwrap();
    old.as_object_mut().unwrap().remove("covers");
    old["publish_manifest"] = json!({
        "schema":"frameflow.publish-package.v1","task_id":task.id,"created_at":task.created_at,
        "video_file":"video.mp4","video_bytes":1024,"platforms":["douyin"],"title":"旧任务",
        "description":"","tags":[],"creative_statement":"none","rights_confirmed":true
    });
    let restored = serde_json::from_value::<VideoTask>(old).unwrap();
    assert!(restored.covers.is_empty());
    let manifest = restored.publish_manifest.unwrap();
    assert!(
        manifest.revision.is_none()
            && manifest.covers.is_empty()
            && manifest.caption_file.is_none()
    );
}
