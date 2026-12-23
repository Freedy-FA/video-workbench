use std::path::Path;

use anyhow::{Context, bail};
use tokio::process::Command;

pub async fn render(
    command: &str,
    input: &Path,
    output: &Path,
    aspect: &str,
) -> anyhow::Result<()> {
    let (width, height) = match aspect {
        "vertical" => (1080, 1920),
        "square" => (1080, 1080),
        "landscape" => (1920, 1080),
        _ => bail!("aspect must be vertical, square, or landscape"),
    };
    if let Some(parent) = output.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let filter = format!(
        "scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height}"
    );
    let result = Command::new(command)
        .arg("-hide_banner")
        .arg("-y")
        .arg("-i")
        .arg(input)
        .args(["-map", "0:v:0", "-map", "0:a?"])
        .arg("-vf")
        .arg(filter)
        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "20"])
        .args(["-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart"])
        .arg(output)
        .output()
        .await
        .with_context(|| format!("start FFmpeg ({command})"))?;
    if !result.status.success() {
        let stderr = String::from_utf8_lossy(&result.stderr);
        let short: String = stderr.chars().take(2_000).collect();
        bail!("FFmpeg exited with {}: {short}", result.status);
    }
    if !output.is_file() {
        bail!("FFmpeg reported success but did not create the output file");
    }
    Ok(())
}
