//! Whatslink provides an unverified summary, never trusted torrent metadata.
mod screenshots;

use data_encoding::{BASE32, HEXLOWER, HEXLOWER_PERMISSIVE};
use reqwest::{redirect, retry, Client, StatusCode, Url};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const API: &str = "https://whatslink.info/api/v1/link";
const LIMIT: usize = 128 * 1024;
const TIMEOUT: Duration = Duration::from_secs(15);
const INVALID: &str = "在线服务返回的摘要格式异常。";
const EMPTY: &str = "在线服务暂未提供这条链接的摘要。";
const TOO_LARGE: &str = "在线摘要超过 128 KiB，已停止接收。";
pub(crate) type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
struct Reply {
    name: Option<String>,
    file_type: Option<String>,
    count: Option<u64>,
    size: Option<u64>,
    error: Option<serde_json::Value>,
    #[serde(default)]
    screenshots: serde_json::Value,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Summary {
    name: String,
    size: Option<u64>,
    count: Option<u64>,
    file_type: String,
    screenshot_count: usize,
    external_screenshots: Vec<usize>,
    screenshot_issue: Option<&'static str>,
    #[serde(skip)]
    pub(crate) urls: Vec<Url>,
}

fn decode(bytes: &[u8]) -> Result<Summary> {
    let reply: Reply = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    // Do not forward server error strings, links or screenshot URLs to the WebView.
    if let Some(error) = reply.error {
        if error != "" && error != false && error != 0 {
            return Err(EMPTY);
        }
    }
    let name = reply.name.unwrap_or_default();
    let name = name.trim();
    if name.chars().count() > 512
        || name.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        || [reply.count, reply.size]
            .into_iter()
            .flatten()
            .any(|n| n > (1 << 53) - 1)
    {
        return Err(INVALID);
    }
    // The service uses zeros and an empty name for unknown resources.
    let size = reply.size.filter(|&n| n > 0);
    let count = reply.count.filter(|&n| n > 0);
    let urls = screenshots::urls(&reply.screenshots);
    let external_screenshots = urls
        .iter()
        .enumerate()
        .filter_map(|(i, url)| is_external(url).then_some(i))
        .collect();
    let screenshot_issue = if !urls.is_empty() {
        None
    } else {
        Some(match &reply.screenshots {
            serde_json::Value::Null => "none",
            serde_json::Value::Array(items) if items.is_empty() => "none",
            serde_json::Value::Array(items)
                if items.iter().any(|item| {
                    item.get("screenshot")
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| !s.is_empty())
                }) =>
            {
                "blocked"
            }
            _ => "invalid",
        })
    };
    if name.is_empty() && size.is_none() && count.is_none() && urls.is_empty() {
        return Err(EMPTY);
    }
    let file_type = reply
        .file_type
        .filter(|kind| {
            matches!(
                kind.as_str(),
                "folder" | "video" | "text" | "image" | "audio" | "archive" | "font" | "document"
            )
        })
        .unwrap_or_else(|| "unknown".to_owned());
    Ok(Summary {
        name: name.to_owned(),
        size,
        count,
        file_type,
        screenshot_count: urls.len(),
        external_screenshots,
        screenshot_issue,
        urls,
    })
}

fn query_url(hash: &str) -> Result<Url> {
    // Rebuild the only accepted query from binary BTIH. A caller cannot supply
    // an arbitrary URL, tracker credentials, display name or peer addresses.
    const BAD_ID: &str = "请输入包含有效 BT v1 标识的磁力链接。";
    let hash: [u8; 20] = match hash.len() {
        40 => HEXLOWER_PERMISSIVE.decode(hash.as_bytes()),
        32 => BASE32.decode(&hash.as_bytes().to_ascii_uppercase()),
        _ => return Err(BAD_ID),
    }
    .ok()
    .and_then(|bytes| bytes.try_into().ok())
    .ok_or(BAD_ID)?;
    let uri = format!("magnet:?xt=urn:btih:{}", HEXLOWER.encode(&hash));
    Url::parse_with_params(API, [("url", uri)]).map_err(|_| INVALID)
}

pub(crate) async fn lookup(hash: &str) -> Result<Summary> {
    if cfg!(any(test, feature = "local-fixtures")) {
        return Err("本地测试模式不访问在线查询服务。");
    }
    request(query_url(hash)?).await
}

fn transport_error(err: reqwest::Error) -> &'static str {
    if err.is_timeout() {
        "在线查询超时，请稍后重试。"
    } else {
        "无法连接在线查询服务，请检查网络后重试。"
    }
}

fn client() -> reqwest::ClientBuilder {
    Client::builder()
        .https_only(true)
        .redirect(redirect::Policy::none())
        .retry(retry::never())
        .timeout(TIMEOUT)
        .user_agent(concat!("FramePeek/", env!("CARGO_PKG_VERSION")))
}

async fn get(url: Url, accept: &str) -> Result<reqwest::Response> {
    let builder = client();
    #[cfg(test)]
    let builder = {
        // Only in-process HTTP fixtures may use plaintext, never a proxy.
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        builder.no_proxy().https_only(false)
    };
    let client = builder.build().map_err(transport_error)?;
    client
        .get(url)
        .header("Accept", accept)
        .header("Cache-Control", "no-store")
        .send()
        .await
        .map_err(transport_error)
}

fn content_type(response: &reqwest::Response) -> &str {
    response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .unwrap_or_default()
        .trim()
}

async fn request(url: Url) -> Result<Summary> {
    let response = get(url, "application/json").await?;
    match response.status() {
        StatusCode::OK => {}
        StatusCode::NOT_FOUND | StatusCode::NO_CONTENT => return Err(EMPTY),
        StatusCode::TOO_MANY_REQUESTS => return Err("在线服务查询次数已达上限，请稍后重试。"),
        StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED => return Err("在线服务拒绝了本次查询。"),
        _ => return Err("在线服务暂不可用，请稍后重试。"),
    }
    // Reject interstitials, login pages and other non-JSON responses.
    if !content_type(&response).eq_ignore_ascii_case("application/json") {
        return Err(INVALID);
    }
    decode(&bounded_body(response, LIMIT, TOO_LARGE).await?)
}

async fn bounded_body(
    mut response: reqwest::Response,
    limit: usize,
    too_large: &'static str,
) -> Result<Vec<u8>> {
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(too_large);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
        if body.len() + chunk.len() > limit {
            return Err(too_large);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn is_external(url: &Url) -> bool {
    url.host_str() != Some("whatslink.info")
}

pub(crate) async fn screenshot(url: Url, allow_external: bool) -> Result<String> {
    if is_external(&url) && (!allow_external || url.host_str() != Some("whatslink.link")) {
        return Err("请先确认是否允许访问截图来源。");
    }
    if cfg!(any(test, feature = "local-fixtures")) {
        return Err("本地测试模式不访问在线截图。");
    }
    screenshots::fetch(url).await
}

#[cfg(test)]
mod tests;
