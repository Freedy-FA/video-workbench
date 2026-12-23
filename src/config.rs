use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Config {
    pub data_dir: PathBuf,
    pub ffmpeg_command: String,
    pub ffprobe_command: String,
    pub upload_max_bytes: usize,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        let data_dir = PathBuf::from(
            std::env::var("VIDEO_WORKBENCH_DATA").unwrap_or_else(|_| "./data".to_owned()),
        );
        let upload_max_mib = std::env::var("UPLOAD_MAX_MIB")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(2048)
            .clamp(1, 16_384);
        Ok(Self {
            data_dir,
            ffmpeg_command: std::env::var("FFMPEG_COMMAND").unwrap_or_else(|_| "ffmpeg".to_owned()),
            ffprobe_command: std::env::var("FFPROBE_COMMAND")
                .unwrap_or_else(|_| "ffprobe".to_owned()),
            upload_max_bytes: upload_max_mib * 1024 * 1024,
        })
    }

    pub async fn prepare(&self) -> anyhow::Result<()> {
        for subdir in ["media", "analysis", "renders", "covers", "packages"] {
            tokio::fs::create_dir_all(self.data_dir.join(subdir)).await?;
        }
        Ok(())
    }
}
