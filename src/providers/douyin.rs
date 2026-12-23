use std::{path::PathBuf, time::Duration};

use anyhow::{Context, Result, ensure};
use reqwest::{Client, Response, Url, redirect::Policy};
use serde::Deserialize;
use serde_json::Value;
use tokio::io::AsyncWriteExt;

use crate::{
    analysis,
    config::Config,
    models::{DouyinSource, Stage, VideoTask},
};

const MOBILE_BROWSER: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_4 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.4 Mobile/15E148 Safari/604.1";
const MAX_PAGE: usize = 4 * 1024 * 1024;

pub fn extract_link(text: &str) -> Result<Url> {
    let lower = text.to_ascii_lowercase();
    let start = lower
        .find("https://")
        .into_iter()
        .chain(lower.find("http://"))
        .min()
        .context("请粘贴含有 http 或 https 链接的分享文案")?;
    let raw = text[start..]
        .split(|c: char| c.is_whitespace() || "【】<>\"“”，。！？；、（）".contains(c))
        .next()
        .unwrap_or_default();
    let raw = if start > 0 || raw.contains("](") {
        raw.split("](")
            .next()
            .unwrap_or_default()
            .trim_end_matches([')', ']', ',', '.'])
    } else {
        raw
    };
    let link = Url::parse(raw).context("无法识别分享链接")?;
    ensure!(
        link.host_str().is_some() && link.username().is_empty() && link.password().is_none(),
        "请使用不含账户信息的分享链接"
    );
    Ok(link)
}

pub fn is_douyin(link: &Url) -> bool {
    matches!(
        link.host_str(),
        Some(
            "douyin.com"
                | "www.douyin.com"
                | "v.douyin.com"
                | "m.douyin.com"
                | "iesdouyin.com"
                | "www.iesdouyin.com"
        )
    )
}

fn allowed_redirect(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && (is_douyin(url)
            || host == "aweme.snssdk.com"
            || [
                ".douyinvod.com",
                ".douyinpic.com",
                ".bytecdn.cn",
                ".ctydoh.cn",
                ".amemv.com",
            ]
            .iter()
            .any(|suffix| host.ends_with(suffix)))
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(MOBILE_BROWSER)
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(300))
        .redirect(Policy::custom(|attempt| {
            if attempt.previous().len() >= 6 || !allowed_redirect(attempt.url()) {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .build()?)
}

fn post_id(url: &Url) -> Result<&str> {
    ensure!(is_douyin(url) && url.port().is_none(), "不支持的抖音地址");
    let path = url.path().trim_matches('/');
    let id = path
        .strip_prefix("share/video/")
        .or_else(|| path.strip_prefix("video/"))
        .filter(|id| (10..=22).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()))
        .context("请使用抖音单条公开视频的分享链接")?;
    Ok(id)
}

async fn resolve_id(client: &Client, link: &Url) -> Result<String> {
    if link.host_str() != Some("v.douyin.com") {
        return Ok(post_id(link)?.to_owned());
    }
    let key = link.path().trim_matches('/');
    ensure!(
        link.port().is_none()
            && (3..=64).contains(&key.len())
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
        "无效的抖音短链接"
    );
    let response = client
        .get(format!("https://v.douyin.com/{key}/"))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .context("打开抖音短链接失败")?;
    post_id(response.url()).map(str::to_owned)
}

#[derive(Deserialize)]
struct Post {
    aweme_id: String,
    #[serde(default)]
    desc: String,
    video: Video,
}

#[derive(Deserialize)]
struct Video {
    duration: u64,
    play_addr: Address,
}

#[derive(Deserialize)]
struct Address {
    uri: String,
}

fn read_post(html: &str, expected: &str) -> Result<Post> {
    let (_, data) = html
        .split_once("window._ROUTER_DATA")
        .context("抖音没有提供公开分享数据，请检查链接能否公开播放")?;
    let data = data
        .trim_start()
        .strip_prefix('=')
        .context("无法识别抖音分享页")?;
    let root = Value::deserialize(&mut serde_json::Deserializer::from_str(data))
        .context("无法读取分享页数据")?;
    let post = root["loaderData"]
        .as_object()
        .into_iter()
        .flat_map(|routes| routes.values())
        .filter_map(|page| page.pointer("/videoInfoRes/item_list/0"))
        .find(|item| item["aweme_id"] == expected)
        .context("未找到对应的公开视频，可能已失效或限制访问")?;
    let post: Post = serde_json::from_value(post.clone()).context("作品缺少视频播放信息")?;
    let uri = &post.video.play_addr.uri;
    ensure!(
        post.video.duration > 0
            && (5..=128).contains(&uri.len())
            && uri
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'),
        "作品没有有效的视频标识或时长"
    );
    Ok(post)
}

async fn fetch_post(client: &Client, id: &str) -> Result<Post> {
    let mut page = client
        .get(format!("https://www.iesdouyin.com/share/video/{id}/"))
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .context("读取抖音分享页失败")?;
    ensure!(
        page.status().is_success() && is_douyin(page.url()),
        "无法访问抖音分享页"
    );
    let mut html = Vec::new();
    while let Some(chunk) = page.chunk().await? {
        ensure!(html.len() + chunk.len() <= MAX_PAGE, "分享页过大");
        html.extend_from_slice(&chunk);
    }
    read_post(std::str::from_utf8(&html)?, id)
}

struct PartialFile(PathBuf);

impl Drop for PartialFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

async fn save_video(
    mut response: Response,
    config: &Config,
    task: &VideoTask,
    post: &Post,
) -> Result<(PathBuf, DouyinSource)> {
    ensure!(
        response.status() == reqwest::StatusCode::OK,
        "公开播放源不可用，未导入下载版"
    );
    ensure!(
        !response.url().path().contains("/playwm/"),
        "返回的是带水印的下载地址"
    );
    let mime = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default();
    ensure!(
        matches!(mime, "video/mp4" | "application/octet-stream"),
        "播放源没有返回 MP4 文件"
    );
    let limit = config.upload_max_bytes as u64;
    let length = response.content_length();
    ensure!(length.is_none_or(|n| n <= limit), "视频超过本地大小限制");
    let path = config
        .data_dir
        .join("media")
        .join(format!("douyin-{}-{}.mp4", post.aweme_id, task.id));
    let tmp = path.with_extension("part");
    let file = tokio::fs::File::create_new(&tmp)
        .await
        .context("无法创建视频临时文件")?;
    let tmp = PartialFile(tmp);
    let mut file = tokio::io::BufWriter::new(file);
    let mut size = 0u64;
    let mut header = Vec::new();
    while let Some(chunk) = response.chunk().await.context("视频下载中断")? {
        size += chunk.len() as u64;
        ensure!(size <= limit, "视频超过本地大小限制");
        if header.len() < 8 {
            header.extend_from_slice(&chunk[..chunk.len().min(8 - header.len())]);
            ensure!(
                header.len() < 8 || &header[4..8] == b"ftyp",
                "播放源的文件头不是 MP4"
            );
        }
        file.write_all(&chunk).await.context("写入视频失败")?;
    }
    ensure!(
        size > 8 && length.is_none_or(|n| size == n),
        "视频文件不完整"
    );
    file.flush().await?;
    drop(file);
    let info = analysis::probe(&config.ffprobe_command, &tmp.0)
        .await
        .context("视频校验失败，请检查 FFprobe 和播放源")?;
    check_duration(post.video.duration, info.duration_seconds)?;
    tokio::fs::rename(&tmp.0, &path)
        .await
        .context("保存视频失败")?;
    Ok((
        path,
        DouyinSource {
            video_id: post.aweme_id.clone(),
            size,
            width: info.width,
            height: info.height,
            duration_seconds: info.duration_seconds,
        },
    ))
}

fn check_duration(expected_ms: u64, actual: f64) -> Result<()> {
    let expected = expected_ms as f64 / 1000.0;
    ensure!(
        (expected - actual).abs() <= 0.75,
        "播放源时长 {actual:.2} 秒与作品 {expected:.2} 秒不符，可能含附加片尾或下载不完整，已停止导入"
    );
    Ok(())
}

pub async fn import(config: &Config, link: &Url) -> Result<VideoTask> {
    let client = client()?;
    let id = resolve_id(&client, link).await?;
    let post = fetch_post(&client, &id).await?;
    // Request the public playback stream by media ID, never the share page's export variant.
    let media = client
        .get("https://aweme.snssdk.com/aweme/v1/play/")
        .query(&[
            ("video_id", post.video.play_addr.uri.as_str()),
            ("ratio", "1080p"),
            ("line", "0"),
        ])
        .send()
        .await
        .context("请求抖音公开播放源失败")?;
    let title = post.desc.split('#').next().unwrap_or_default().trim();
    let title = if title.is_empty() {
        format!("抖音视频 {id}")
    } else {
        title.chars().take(120).collect()
    };
    let mut task = VideoTask::new(Stage::Imported, title);
    let (path, info) = save_video(media, config, &task, &post).await?;
    task.file_path = Some(path.display().to_string());
    task.douyin = Some(info);
    task.description = post.desc;
    task.source_url = Some(format!("https://www.douyin.com/video/{id}"));
    Ok(task)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_raw_share_and_markdown() {
        let url = "https://v.douyin.com/KrKP5iAn7XY/";
        for text in [
            url.to_owned(),
            format!("3.89 奔驰\n{url} 复制此链接！"),
            format!("奔驰 [{url}]({url}) 复制此链接！"),
        ] {
            assert_eq!(extract_link(&text).unwrap().as_str(), url);
        }
        assert!(extract_link("没有网址").is_err());
        assert!(extract_link("https://user@v.douyin.com/test/").is_err());
    }

    #[test]
    fn limits_posts_and_redirects_to_known_hosts() {
        for prefix in ["www.douyin.com/video", "www.iesdouyin.com/share/video"] {
            let link = extract_link(&format!("https://{prefix}/7698740522005008610/?x=1")).unwrap();
            assert_eq!(post_id(&link).unwrap(), "7698740522005008610");
        }
        for url in [
            "http://www.douyin.com",
            "https://v.douyin.com.invalid",
            "https://douyinvod.com.invalid",
            "https://localhost:8787",
        ] {
            assert!(!allowed_redirect(&Url::parse(url).unwrap()));
        }
        assert!(post_id(&extract_link("https://www.douyin.com/user/123").unwrap()).is_err());
    }

    #[test]
    fn matches_the_requested_video_and_uses_its_media_id() {
        let page = r#"<script>window._ROUTER_DATA = {"loaderData":{"video_(id)/page":{"videoInfoRes":{"item_list":[{"aweme_id":"123","desc":"奔驰","video":{"duration":36000,"play_addr":{"uri":"v012345","url_list":["https://aweme.snssdk.com/aweme/v1/playwm/"]}}}]}}}};</script>"#;
        assert_eq!(
            read_post(page, "123").unwrap().video.play_addr.uri,
            "v012345"
        );
        assert!(read_post(page, "321").is_err());
        assert!(read_post("<html></html>", "123").is_err());
    }

    #[test]
    fn tolerates_rounding_but_rejects_short_or_extended_video() {
        assert!(check_duration(36000, 35.966).is_ok());
        assert!(check_duration(36000, 39.0).is_err());
        assert!(check_duration(36000, 24.0).is_err());
    }
}
