//! Only the native host sees the service's screenshot URLs.
use super::{bounded_body, content_type, get, Result};
use data_encoding::BASE64;
use reqwest::{StatusCode, Url};

const MAX_SHOTS: usize = 12;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const TOO_LARGE: &str = "截图超过 2 MiB，已停止接收。";
const INVALID: &str = "截图格式异常或不受支持。";
const ACCEPT: &str = "image/jpeg, image/png, image/webp";

fn allowed_url(raw: &str) -> Option<Url> {
    if raw.len() > 2048
        || raw.contains(['\\', '#'])
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    // The alternate host is allowed only for an individual image path.
    // Never forward the magnet or any query parameters to this origin.
    if let Some(key) = raw.strip_prefix("https://whatslink.link/image/") {
        if key.is_empty() || matches!(key, "." | "..") || key.contains(['/', '?']) {
            return None;
        }
        let url = Url::parse(raw).ok()?;
        return url.path().starts_with("/image/").then_some(url);
    }
    // Keep root-relative paths bound to the primary service.
    let path = raw.strip_prefix("https://whatslink.info").unwrap_or(raw);
    if !path.starts_with('/') || path.starts_with("//") {
        return None;
    }
    let url = Url::parse("https://whatslink.info/")
        .ok()?
        .join(path)
        .ok()?;
    if url.path() != "/image" && !url.path().starts_with("/image/") {
        return None;
    }
    Some(url)
}

pub(super) fn urls(items: &serde_json::Value) -> Vec<Url> {
    let mut urls = Vec::new();
    let Some(entries) = items.as_array() else {
        return urls;
    };
    for item in entries {
        let Some(url) = item
            .get("screenshot")
            .and_then(|v| v.as_str())
            .and_then(allowed_url)
        else {
            continue;
        };
        if !urls.contains(&url) {
            urls.push(url);
            if urls.len() == MAX_SHOTS {
                break;
            }
        }
    }
    urls
}

pub(super) async fn fetch(url: Url) -> Result<String> {
    let response = get(url, ACCEPT).await?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::TOO_MANY_REQUESTS => return Err("截图请求过于频繁，请稍后重试。"),
        StatusCode::FORBIDDEN | StatusCode::NOT_FOUND | StatusCode::GONE => {
            return Err("截图不可用或已过期，请重新查询摘要。")
        }
        _ => return Err("截图加载失败，请稍后重试。"),
    }
    let mime = content_type(&response).to_ascii_lowercase();
    if !matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp") {
        return Err(INVALID);
    }
    let body = bounded_body(response, MAX_BYTES, TOO_LARGE).await?;
    inline(&mime, &body)
}

fn inline(mime: &str, body: &[u8]) -> Result<String> {
    // Require a matching raster header, limit decoded pixels independently
    // of download size, and reject animated screenshots.
    let valid = match mime {
        "image/jpeg" => body.starts_with(b"\xff\xd8\xff") && body.ends_with(b"\xff\xd9"),
        "image/png" => {
            body.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
                && !body.windows(4).any(|s| s == b"acTL")
        }
        "image/webp" => {
            body.len() >= 30
                && body.starts_with(b"RIFF")
                && &body[8..15] == b"WEBPVP8"
                && !(body[15] == b'X' && body[20] & 2 != 0)
        }
        _ => false,
    };
    if !valid {
        return Err(INVALID);
    }
    let size = imagesize::blob_size(body).map_err(|_| INVALID)?;
    if !(1..=4096).contains(&size.width)
        || !(1..=4096).contains(&size.height)
        || size.width * size.height > 8_388_608
    {
        return Err("截图尺寸超出预览范围。");
    }
    Ok(format!("data:{mime};base64,{}", BASE64.encode(body)))
}
