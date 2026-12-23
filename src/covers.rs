use crate::models::Cover;
use anyhow::{Context, Result, bail, ensure};
use image::{ImageFormat, ImageReader};
use std::{
    io::Cursor,
    path::{Path, PathBuf},
};

pub const MAX_BYTES: usize = 10 * 1024 * 1024;
pub const SLOTS: [&str; 2] = ["3x4", "4x3"];

pub fn validate(ratio: &str, bytes: &[u8]) -> Result<Cover> {
    ensure!(bytes.len() <= MAX_BYTES, "每张封面最大 10 MiB");
    let (x, y) = match ratio {
        "3x4" => (3, 4),
        "4x3" => (4, 3),
        _ => bail!("仅支持 3:4 和 4:3 封面"),
    };
    let format = image::guess_format(bytes).context("请上传 JPG 或 PNG 图片")?;
    let ext = match format {
        ImageFormat::Jpeg => "jpg",
        ImageFormat::Png => "png",
        _ => bail!("请上传 JPG 或 PNG 图片"),
    };
    let (width, height) = ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .context("无法读取封面尺寸")?;
    ensure!(
        width > 0 && height > 0 && width <= 6000 && height <= 6000 && width * height <= 24_000_000,
        "图片最长边限 6000 像素，总像素限 2400 万"
    );
    ensure!(
        width * y == height * x,
        "图片为 {width}×{height}，请按 {x}:{y} 裁切后再保存"
    );
    // Check that the full image decodes, then preserve the original file bytes.
    image::load_from_memory_with_format(bytes, format).context("封面解码失败，请检查文件")?;
    Ok(Cover {
        ratio: ratio.to_owned(),
        width,
        height,
        file: format!("{}.{ext}", uuid::Uuid::new_v4()),
    })
}

pub fn path(root: &Path, task_id: &str, cover: &Cover) -> Result<PathBuf> {
    let id = uuid::Uuid::parse_str(task_id)?;
    let (name, ext) = cover.file.rsplit_once('.').context("缺少图片格式")?;
    let name = uuid::Uuid::parse_str(name)?;
    ensure!(matches!(ext, "jpg" | "png"), "无效封面文件");
    Ok(root
        .join("covers")
        .join(id.to_string())
        .join(format!("{name}.{ext}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checks_decoded_image_and_actual_dimensions() {
        let mut data = Cursor::new(Vec::new());
        image::RgbImage::new(60, 80)
            .write_to(&mut data, ImageFormat::Png)
            .unwrap();
        let data = data.into_inner();
        assert!(validate("4x3", &data).is_err());
        assert!(validate("3x4", &data[..data.len() / 2]).is_err());
        let cover = validate("3x4", &data).unwrap();
        assert_eq!(cover.width, 60);
        assert!(cover.file.ends_with(".png"));
    }
}
