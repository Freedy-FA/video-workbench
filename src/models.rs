use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Resolved,
    Imported,
    Analyzing,
    Analyzed,
    Rendering,
    Ready,
    Packaging,
    Packaged,
    // Read legacy task records without treating an old external submission as a current feature.
    #[serde(alias = "publishing")]
    LegacyPublishing,
    #[serde(alias = "submitted")]
    LegacySubmitted,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VideoTask {
    pub id: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub stage: Stage,
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub douyin: Option<DouyinSource>,
    pub file_path: Option<String>,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub analysis_dir: Option<String>,
    #[serde(default)]
    pub analysis: Option<VideoAnalysis>,
    pub rendered_path: Option<String>,
    #[serde(default)]
    pub covers: Vec<Cover>,
    #[serde(default)]
    pub package_dir: Option<String>,
    #[serde(default)]
    pub publish_manifest: Option<PublishManifest>,
    pub last_error: Option<String>,
    #[serde(default)]
    pub last_log: Option<String>,
}

impl VideoTask {
    pub fn new(stage: Stage, title: String) -> Self {
        let now = Utc::now();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            created_at: now,
            updated_at: now,
            stage,
            source_url: None,
            douyin: None,
            file_path: None,
            title,
            description: String::new(),
            tags: Vec::new(),
            analysis_dir: None,
            analysis: None,
            rendered_path: None,
            covers: Vec::new(),
            package_dir: None,
            publish_manifest: None,
            last_error: None,
            last_log: None,
        }
    }

    pub fn invalidate_package(&mut self) {
        self.package_dir = None;
        self.publish_manifest = None;
        if self.stage == Stage::Packaged {
            self.stage = self.resting_stage();
        }
    }

    pub fn resting_stage(&self) -> Stage {
        if self.publish_manifest.is_some() {
            Stage::Packaged
        } else if self.rendered_path.is_some() {
            Stage::Ready
        } else if self.analysis.is_some() {
            Stage::Analyzed
        } else {
            Stage::Imported
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Cover {
    pub ratio: String,
    pub file: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DouyinSource {
    pub video_id: String,
    pub duration_seconds: f64,
    pub width: u32,
    pub height: u32,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VideoAnalysis {
    pub schema: String,
    pub source_file: String,
    pub duration_seconds: f64,
    pub width: u32,
    pub height: u32,
    pub frame_rate: Option<f64>,
    pub video_codec: Option<String>,
    pub has_audio: bool,
    pub scene_threshold: f64,
    #[serde(default = "legacy_minimum")]
    pub min_shot_seconds: f64,
    pub shots: Vec<Shot>,
}

fn legacy_minimum() -> f64 {
    0.8
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Shot {
    pub index: usize,
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub duration_seconds: f64,
    pub keyframe_file: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PublishManifest {
    #[serde(default)]
    pub revision: Option<uuid::Uuid>,
    pub schema: String,
    pub task_id: String,
    pub created_at: DateTime<Utc>,
    pub video_file: String,
    pub video_bytes: u64,
    #[serde(default)]
    pub covers: Vec<Cover>,
    #[serde(default)]
    pub caption_file: Option<String>,
    pub platforms: Vec<String>,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub creative_statement: String,
    pub rights_confirmed: bool,
}

#[derive(Debug, Deserialize)]
pub struct ResolveRequest {
    pub link: String,
    pub rights_confirmed: bool,
}

#[derive(Debug, Deserialize)]
pub struct RenderRequest {
    pub aspect: String,
}

#[derive(Debug, Deserialize)]
pub struct AnalyzeRequest {
    pub scene_threshold: Option<f64>,
    pub min_shot_seconds: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct MetadataRequest {
    pub expected_updated_at: Option<DateTime<Utc>>,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct PublishRequest {
    pub platforms: Vec<String>,
    pub rights_confirmed: bool,
    pub creative_statement: Option<String>,
    pub metadata: Option<MetadataRequest>,
    pub expected_updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
pub struct HealthResponse {
    pub status: &'static str,
    pub data_dir: String,
    pub upload_max_mib: usize,
}
