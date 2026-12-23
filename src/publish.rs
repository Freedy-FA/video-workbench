use std::path::Path;

use anyhow::{Context, bail};
use chrono::Utc;

use crate::{
    covers,
    models::{PublishManifest, VideoTask},
};

pub const PLATFORMS: [(&str, &str); 8] = [
    ("douyin", "抖音"),
    ("wechat_channels", "视频号"),
    ("bilibili", "哔哩哔哩"),
    ("baijiahao", "百家号"),
    ("toutiao", "头条"),
    ("kuaishou", "快手"),
    ("xiaohongshu", "小红书"),
    ("tomato_video", "番茄视频"),
];

pub fn caption(title: &str, description: &str, tags: &[String]) -> String {
    let topics = tags
        .iter()
        .map(|t| format!("#{t}"))
        .collect::<Vec<_>>()
        .join(" ");
    [title.trim(), description.trim(), &topics]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

pub async fn prepare_bundle(
    data_dir: &Path,
    task: &VideoTask,
    source_video: &Path,
    platforms: &[String],
    creative_statement: &str,
) -> anyhow::Result<(String, PublishManifest)> {
    let task_id = uuid::Uuid::parse_str(&task.id)?.to_string();
    if task.title.trim().is_empty() {
        bail!("请填写标题");
    }
    // A new revision becomes visible only when its complete manifest is saved to the task.
    let revision = uuid::Uuid::new_v4();
    let bundle_dir = data_dir
        .join("packages")
        .join(&task_id)
        .join(revision.to_string());
    tokio::fs::create_dir_all(&bundle_dir).await?;
    let result = async {
        let extension = source_video
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("video");
        let video_file = format!("video.{}", extension.to_ascii_lowercase());
        let mut packaged_covers = Vec::new();
        for cover in &task.covers {
            let src = covers::path(data_dir, &task_id, cover)?;
            let mut item = cover.clone();
            let ext = src
                .extension()
                .and_then(|e| e.to_str())
                .context("封面格式无效")?;
            if !covers::SLOTS.contains(&cover.ratio.as_str()) {
                bail!("封面比例无效");
            }
            item.file = format!("cover-{}.{ext}", cover.ratio);
            tokio::fs::copy(src, bundle_dir.join(&item.file))
                .await
                .context("读取已保存的封面失败，请重新选择")?;
            packaged_covers.push(item);
        }
        tokio::fs::write(
            bundle_dir.join("caption.txt"),
            caption(&task.title, &task.description, &task.tags),
        )
        .await?;
        let video_bytes = tokio::fs::copy(source_video, bundle_dir.join(&video_file))
            .await
            .context("复制视频到发布包失败")?;
        let manifest = PublishManifest {
            revision: Some(revision),
            schema: "frameflow.publish-package.v2".to_owned(),
            task_id,
            created_at: Utc::now(),
            video_file,
            video_bytes,
            platforms: platforms.to_vec(),
            title: task.title.clone(),
            description: task.description.clone(),
            tags: task.tags.clone(),
            creative_statement: creative_statement.to_owned(),
            rights_confirmed: true,
            covers: packaged_covers,
            caption_file: Some("caption.txt".to_owned()),
        };
        tokio::fs::write(
            bundle_dir.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest)?,
        )
        .await?;
        Ok((bundle_dir.display().to_string(), manifest))
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_dir_all(&bundle_dir).await;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats_caption_without_blank_lines() {
        assert_eq!(
            caption("标题", "正文\n出处", &["科文".into(), "校徽".into()]),
            "标题\n正文\n出处\n#科文 #校徽"
        );
        assert_eq!(caption("标题", "", &[]), "标题");
    }
}
