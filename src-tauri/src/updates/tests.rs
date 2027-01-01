use super::*;
use data_encoding::HEXLOWER;
use reqwest::StatusCode;
use serde_json::{json, Value};

const APK: &str = "android-arm64-debug.apk";
const BYTES: &[u8] = b"fixture";

fn file(suffix: &str) -> Value {
    let name = format!("FramePeek-v0.2.10-{suffix}");
    json!({
        "name": name, "state": "uploaded", "size": BYTES.len(),
        "digest": format!("sha256:{}", HEXLOWER.encode(&Sha256::digest(BYTES))),
        "browser_download_url": format!("https://github.com/zyzmlwxy/FramePeek/releases/download/v0.2.10/{name}")
    })
}

fn latest() -> Value {
    json!({"tag_name":"v0.2.10", "draft":false, "prerelease":false,
           "assets":[file(APK), file("windows-x64.exe")]})
}

fn select(data: &Value, platform: &'static str) -> Result<(Check, Option<Asset>)> {
    release::select(
        platform,
        Track::Stable,
        StatusCode::OK,
        &serde_json::to_vec(data).unwrap(),
        "0.2.9",
    )
}

fn asset() -> Asset {
    select(&latest(), "android").unwrap().1.unwrap()
}

#[test]
fn selects_newer_stable_package_for_this_device() {
    let mut data = latest();
    let (check, apk) = select(&data, "android").unwrap();
    let apk = apk.unwrap();
    assert_eq!(check.status, "available");
    assert_eq!(check.size, Some(BYTES.len() as u64));
    assert_eq!(check.version.as_deref(), Some("0.2.10"));
    assert!(!apk.ready);
    assert!(apk.name.ends_with(APK));
    assert!(select(&data, "windows")
        .unwrap()
        .1
        .unwrap()
        .name
        .ends_with("-windows-x64.exe"));
    data["assets"][1] = file("android-arm64.apk");
    assert!(select(&data, "android")
        .unwrap()
        .1
        .unwrap()
        .name
        .ends_with("-android-arm64.apk"));
    let (check, exe) = select(&data, "windows").unwrap();
    assert_eq!(check.status, "missing");
    assert!(exe.is_none());
}

#[test]
fn distinguishes_unpublished_current_and_invalid_replies() {
    let not_found = |data: &[u8]| {
        release::select(
            "android",
            Track::Stable,
            StatusCode::NOT_FOUND,
            data,
            "0.2.9",
        )
    };
    let (check, file) = not_found(br#"{"message":"Not Found"}"#).unwrap();
    assert_eq!(check.status, "unpublished");
    assert!(file.is_none());
    assert!(not_found(b"login").is_err());
    assert!(not_found(b"{}").is_err());
    let mut data = latest();
    for tag in ["v0.2.9", "v0.2.8"] {
        data["tag_name"] = json!(tag);
        let (check, asset) = select(&data, "android").unwrap();
        assert_eq!(check.status, "current");
        assert!(asset.is_none());
    }
    for tag in ["v0.3.0-beta", "v0.3.0+local", "0.3.0", "v0.3.0/other"] {
        data["tag_name"] = json!(tag);
        assert!(select(&data, "android").is_err());
    }
    for flag in ["draft", "prerelease"] {
        let mut data = latest();
        data[flag] = json!(true);
        assert!(select(&data, "android").is_err());
    }
}

#[test]
fn refuses_untrusted_incomplete_or_oversized_assets() {
    for (field, value) in [
        ("state", json!("pending")),
        ("size", json!(0)),
        ("size", json!(MAX_BYTES + 1)),
        ("digest", Value::Null),
        ("digest", json!("sha256:00")),
        ("digest", json!(format!("sha256:{}", "zz".repeat(32)))),
        (
            "browser_download_url",
            json!("https://github.com/other/repo/download"),
        ),
        (
            "browser_download_url",
            file("windows-x64.exe")["browser_download_url"].clone(),
        ),
    ] {
        let mut data = latest();
        data["assets"][0][field] = value;
        assert!(select(&data, "android").is_err(), "{field}");
    }
}

#[test]
fn only_allows_https_github_asset_redirects() {
    assert!(
        release::github_redirect("https://release-assets.githubusercontent.com/path?a=b").is_ok()
    );
    for url in [
        "http://objects.githubusercontent.com/example",
        "https://objects.githubusercontent.com.example.org/",
        "https://objects.githubusercontent.com:4321/",
        "https://user@objects.githubusercontent.com/",
        "https://objects.githubusercontent.com/#url",
        "https://127.0.0.1/",
        "//github.com/",
    ] {
        assert!(release::github_redirect(url).is_err());
    }
}

fn beta(version: &str) -> Value {
    let mut data = latest();
    data["prerelease"] = json!(true);
    data["tag_name"] = json!(format!("v{version}-beta"));
    for asset in data["assets"].as_array_mut().unwrap() {
        let name = asset["name"].as_str().unwrap().replace("0.2.10", version);
        asset["browser_download_url"] = json!(format!(
            "https://github.com/zyzmlwxy/FramePeek/releases/download/v{version}-beta/{name}"
        ));
        asset["name"] = json!(name);
    }
    data
}

fn check_beta(list: Value, platform: &'static str) -> Result<(Check, Option<Asset>)> {
    release::select(
        platform,
        Track::Beta,
        StatusCode::OK,
        &serde_json::to_vec(&list).unwrap(),
        "0.2.9",
    )
}

#[test]
fn beta_uses_highest_numeric_version_and_exact_platform_tag() {
    let mut draft = beta("2.0.0");
    draft["draft"] = json!(true);
    let list = json!([
        beta("0.2.8"),
        draft,
        beta("0.2.11"),
        latest(),
        beta("0.2.10")
    ]);
    for (platform, suffix) in [("android", APK), ("windows", "windows-x64.exe")] {
        let (check, asset) = check_beta(list.clone(), platform).unwrap();
        assert_eq!(check.status, "available");
        assert_eq!(check.version.as_deref(), Some("0.2.11"));
        let asset = asset.unwrap();
        let base = "https://github.com/zyzmlwxy/FramePeek/releases/download/v0.2.11-beta";
        assert_eq!(asset.url(), format!("{base}/FramePeek-v0.2.11-{suffix}"));
        assert!(asset.matches(Track::Beta, "0.2.11"));
        assert!(!asset.matches(Track::Stable, "0.2.11"));
        assert!(!asset.matches(Track::Beta, "0.2.10"));
        assert!(!asset.ready);
    }
    assert!(!asset().matches(Track::Beta, "0.2.10"));
}

#[test]
fn beta_requires_both_the_prerelease_flag_and_a_canonical_beta_tag() {
    let mut wrong = beta("1.0.0");
    wrong["prerelease"] = json!(false);
    let mut list = vec![latest(), wrong];
    for tag in [
        "v1.0.0",
        "v1.0.0-rc",
        "v1.0.0-beta.1",
        "v1.0.0+x-beta",
        "v1.0.0/other-beta",
        "1.0.0-beta",
    ] {
        let mut bad = beta("1.0.0");
        bad["tag_name"] = json!(tag);
        list.push(bad);
    }
    for data in [json!(list), json!([])] {
        let (check, asset) = check_beta(data, "android").unwrap();
        assert_eq!(check.status, "unpublished");
        assert!(asset.is_none());
    }
    assert!(select(&beta("1.0.0"), "android").is_err());
    assert!(check_beta(latest(), "android").is_err());
    assert!(serde_json::from_str::<Track>(r#""nightly""#).is_err());
    assert_eq!(
        serde_json::from_str::<Track>(r#""beta""#).unwrap(),
        Track::Beta
    );
    assert_eq!(
        serde_json::from_str::<Track>(r#""stable""#).unwrap(),
        Track::Stable
    );
}

#[test]
fn beta_does_not_downgrade_or_cross_channels_or_reuse_an_older_asset() {
    for version in ["0.2.9", "0.2.8"] {
        let (check, asset) = check_beta(json!([beta(version)]), "android").unwrap();
        assert_eq!(check.status, "current");
        assert!(asset.is_none());
    }
    let mut newest = beta("0.2.11");
    newest["assets"][0]["name"] = json!("FramePeek-v0.2.11-android-arm64.apk");
    let (check, asset) = check_beta(json!([newest, beta("0.2.10")]), "android").unwrap();
    assert_eq!(check.status, "missing");
    assert!(asset.is_none());
    for (field, value) in [
        (
            "browser_download_url",
            latest()["assets"][0]["browser_download_url"].clone(),
        ),
        ("digest", Value::Null),
        ("state", json!("pending")),
        ("size", json!(MAX_BYTES + 1)),
    ] {
        let mut bad = beta("0.2.10");
        bad["assets"][0][field] = value;
        assert!(check_beta(json!([bad]), "android").is_err());
    }
}

#[tokio::test]
async fn both_channels_are_offline_for_local_tests() {
    for channel in [Track::Stable, Track::Beta] {
        assert!(release::latest(channel).await.is_err());
    }
}

struct Cache(PathBuf);

impl Cache {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "framepeek-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Cache {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn response(bytes: &[u8]) -> reqwest::Response {
    tauri::http::Response::new(bytes.to_vec()).into()
}

#[tokio::test]
async fn reports_progress_and_detects_changes_before_install() {
    let dir = Cache::new();
    let asset = asset();
    let path = dir.0.join(&asset.name);
    let progress = std::cell::Cell::new(0);
    save(&dir.0, &asset, response(BYTES), |n| progress.set(n))
        .await
        .unwrap();
    assert_eq!(progress.get(), asset.size);
    assert_eq!(fs::read(&path).await.unwrap(), BYTES);
    verify(&path, &asset).await.unwrap();
    fs::write(&path, b"changed").await.unwrap();
    assert_eq!(verify(&path, &asset).await, Err(BAD_FILE));
    fs::remove_file(&path).await.unwrap();
    assert_eq!(verify(&path, &asset).await, Err(EXPIRED));
}

#[tokio::test]
async fn rejects_bad_downloads_and_removes_partial_files() {
    let dir = Cache::new();
    let asset = asset();
    let error = tauri::http::Response::builder()
        .status(StatusCode::PARTIAL_CONTENT)
        .body(BYTES.to_vec())
        .unwrap()
        .into();
    for reply in [
        error,
        response(b"short"),
        response(b"too long"),
        response(b"changed"),
    ] {
        assert_eq!(save(&dir.0, &asset, reply, |_| {}).await, Err(BAD_FILE));
        assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
    }
    assert!(release::open(&asset).await.is_err());
}

#[tokio::test]
async fn cancellation_targets_only_the_active_operation_and_allows_retry() {
    let updater = Updater::default();
    let operation = updater.run(2, async {
        updater.cancel(1);
        assert!(updater.active.lock().unwrap().is_some());
        updater.cancel(2);
        std::future::pending::<Result<()>>().await
    });
    assert_eq!(operation.await, Err("已取消更新操作。"));
    assert_eq!(updater.run(3, async { Ok(42) }).await, Ok(42));
    assert!(updater.active.lock().unwrap().is_none());
}

#[tokio::test]
async fn cancels_a_stalled_loopback_download_without_leaving_a_file() {
    use std::time::Duration;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = vec![0; 4096];
        assert!(stream.read(&mut request).await.unwrap() > 0);
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 524288\r\n\r\n")
            .await
            .unwrap();
        stream.write_all(&vec![0; 262144]).await.unwrap();
        std::future::pending::<()>().await;
    });
    let response = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap()
        .get(format!("http://{address}/fixture"))
        .send()
        .await
        .unwrap();
    let mut asset = asset();
    asset.size = 524288;
    let updater = Updater::default();
    let dir = Cache::new();
    let result = updater
        .run(
            4,
            save(&dir.0, &asset, response, |n| {
                assert_eq!(n, 262144);
                updater.cancel(4);
            }),
        )
        .await;
    server.abort();
    assert_eq!(result, Err("已取消更新操作。"));
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
}
