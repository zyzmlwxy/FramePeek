use super::{Result, MAX_BYTES, UNSUPPORTED};
use data_encoding::HEXLOWER;
use reqwest::{redirect, retry, Client, Response, StatusCode, Url};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/zyzmlwxy/FramePeek/releases/latest";
const DOWNLOAD: &str = "https://github.com/zyzmlwxy/FramePeek/releases/download";
const INVALID: &str = "GitHub 发布信息缺失或格式异常。";
const NETWORK: &str = "无法连接 GitHub，请检查网络后重试。";
const UNSAFE: &str = "更新下载地址不受信任，已停止。";
const METADATA_LIMIT: usize = 512 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<File>,
}
#[derive(Deserialize)]
struct File {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

#[derive(Debug)]
pub(super) struct Asset {
    pub(super) version: String,
    pub(super) name: String,
    pub(super) size: u64,
    pub(super) digest: [u8; 32],
    pub(super) ready: bool,
}

#[derive(Debug, Serialize)]
pub(crate) struct Check {
    pub(super) status: &'static str,
    pub(super) version: Option<String>,
    pub(super) size: Option<u64>,
    pub(super) platform: &'static str,
}

fn client(seconds: u64) -> Result<Client> {
    if cfg!(any(test, feature = "local-fixtures")) {
        return Err("本地测试模式不访问 GitHub。");
    }
    Client::builder()
        .https_only(true)
        .redirect(redirect::Policy::none())
        .retry(retry::never())
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(25))
        .timeout(Duration::from_secs(seconds))
        .user_agent(concat!("FramePeek/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| NETWORK)
}

pub(super) async fn latest() -> Result<(Check, Option<Asset>)> {
    let platform = if cfg!(all(target_os = "android", target_arch = "aarch64")) {
        "android"
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "windows"
    } else {
        return Err(UNSUPPORTED);
    };
    let mut response = client(15)?
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .header("Cache-Control", "no-cache")
        .send()
        .await
        .map_err(|_| NETWORK)?;
    let status = response.status();
    match status {
        StatusCode::OK | StatusCode::NOT_FOUND => {}
        StatusCode::TOO_MANY_REQUESTS | StatusCode::FORBIDDEN => {
            return Err("GitHub 限制了此次访问，请稍后重试。")
        }
        _ => return Err(NETWORK),
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
        if data.len() + chunk.len() > METADATA_LIMIT {
            return Err(INVALID);
        }
        data.extend_from_slice(&chunk);
    }
    select(platform, status, &data, env!("CARGO_PKG_VERSION"))
}

pub(super) fn select(
    platform: &'static str,
    status: StatusCode,
    data: &[u8],
    current: &str,
) -> Result<(Check, Option<Asset>)> {
    let mut check = Check {
        status: "unpublished",
        version: None,
        size: None,
        platform,
    };
    if status == StatusCode::NOT_FOUND {
        let message: serde_json::Value = serde_json::from_slice(data).map_err(|_| NETWORK)?;
        if message["message"] == "Not Found" {
            return Ok((check, None));
        }
        return Err(NETWORK);
    }
    let release: Release = serde_json::from_slice(data).map_err(|_| INVALID)?;
    let tag = release.tag_name.strip_prefix('v').ok_or(INVALID)?;
    let version = Version::parse(tag).map_err(|_| INVALID)?;
    if release.draft || release.prerelease || !version.pre.is_empty() || !version.build.is_empty() {
        return Err(INVALID);
    }
    check.version = Some(version.to_string());
    if version <= Version::parse(current).map_err(|_| INVALID)? {
        check.status = "current";
        return Ok((check, None));
    }
    let suffixes: &[&str] = match platform {
        "android" => &["android-arm64.apk", "android-arm64-debug.apk"],
        "windows" => &["windows-x64.exe"],
        _ => return Err(UNSUPPORTED),
    };
    for suffix in suffixes {
        let name = format!("FramePeek-v{version}-{suffix}");
        let Some(file) = release.assets.iter().find(|f| f.name == name) else {
            continue;
        };
        if file.state != "uploaded" || !(1..=MAX_BYTES).contains(&file.size) {
            return Err(INVALID);
        }
        if file.browser_download_url != format!("{DOWNLOAD}/v{version}/{name}") {
            return Err(UNSAFE);
        }
        let digest = file
            .digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .and_then(|v| HEXLOWER.decode(v.as_bytes()).ok())
            .and_then(|v| v.try_into().ok())
            .ok_or("发布包缺少有效的 SHA-256，已停止更新。")?;
        check.status = "available";
        check.size = Some(file.size);
        return Ok((
            check,
            Some(Asset {
                version: version.to_string(),
                name,
                size: file.size,
                digest,
                ready: false,
            }),
        ));
    }
    check.status = "missing";
    Ok((check, None))
}

pub(super) fn github_redirect(raw: &str) -> Result<Url> {
    let url = Url::parse(raw).map_err(|_| UNSAFE)?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
        || !matches!(
            url.host_str(),
            Some(
                "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
    {
        return Err(UNSAFE);
    }
    Ok(url)
}

pub(super) async fn open(asset: &Asset) -> Result<Response> {
    let client = client(300)?;
    let response = client
        .get(format!("{DOWNLOAD}/v{}/{}", asset.version, asset.name))
        .send()
        .await
        .map_err(|_| NETWORK)?;
    // Release binaries normally live on a separate GitHub CDN. Allow only
    // one hop from the canonical repository URL. Never expose signed URLs.
    let response = if response.status().is_redirection() {
        let target = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or(UNSAFE)?;
        client
            .get(github_redirect(target)?)
            .send()
            .await
            .map_err(|_| NETWORK)?
    } else {
        response
    };
    if response.status().is_redirection() {
        return Err(UNSAFE);
    }
    if response.status() != StatusCode::OK {
        return Err("无法下载此版本，请重新检查更新。");
    }
    Ok(response)
}
