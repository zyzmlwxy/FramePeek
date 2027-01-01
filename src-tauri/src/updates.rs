//! User-initiated updates from this project's stable and beta GitHub Releases.
//! The WebView cannot choose URLs, file names, hashes, or installation paths.
#[cfg(target_os = "android")]
mod android;
mod release;
#[cfg(target_os = "windows")]
mod windows;

use release::{Asset, Check, Track};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use tauri::{ipc::Channel, Manager};
use tokio::{
    fs,
    io::{AsyncReadExt, AsyncWriteExt},
    sync::{oneshot, Mutex as AsyncMutex},
};

const MAX_BYTES: u64 = 128 * 1024 * 1024;
const IO_ERROR: &str = "无法读写更新缓存，请检查可用空间后重试。";
const BAD_FILE: &str = "更新文件大小或 SHA-256 校验失败，请重新检查更新。";
const EXPIRED: &str = "更新信息已失效，请重新检查更新。";
const BUSY: &str = "已有更新操作正在进行，请稍后重试。";
const UNSUPPORTED: &str = "仅支持 Windows x64 和 Android ARM64 客户端更新。";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Default)]
pub(crate) struct Updater {
    // Serialize checks, downloads and installation. Cancellation is independent
    // of the async lock so it can always interrupt a stalled HTTP response.
    selected: AsyncMutex<Option<Asset>>,
    active: Mutex<Option<(u32, oneshot::Sender<()>)>>,
}

impl Updater {
    fn cancel(&self, id: u32) {
        let mut job = self.active.lock().unwrap();
        if job.as_ref().is_some_and(|(current, _)| *current == id) {
            job.take();
        }
    }

    async fn run<T>(
        &self,
        id: u32,
        request: impl std::future::Future<Output = Result<T>>,
    ) -> Result<T> {
        let (tx, rx) = oneshot::channel();
        *self.active.lock().unwrap() = Some((id, tx));
        let result = tokio::select! {
            biased;
            _ = rx => Err("已取消更新操作。"),
            result = request => result,
        };
        self.cancel(id);
        result
    }
}

#[tauri::command]
pub(crate) async fn check_update(
    id: u32,
    channel: Track,
    updater: tauri::State<'_, Updater>,
) -> Result<Check> {
    let mut selected = updater.selected.try_lock().map_err(|_| BUSY)?;
    *selected = None;
    let (check, asset) = updater.run(id, release::latest(channel)).await?;
    *selected = asset;
    Ok(check)
}

#[tauri::command]
pub(crate) fn cancel_update(id: u32, updater: tauri::State<'_, Updater>) {
    updater.cancel(id);
}

fn directory(app: &tauri::AppHandle) -> Result<PathBuf> {
    Ok(app
        .path()
        .app_cache_dir()
        .map_err(|_| IO_ERROR)?
        .join("updates"))
}

#[tauri::command]
pub(crate) async fn download_update(
    app: tauri::AppHandle,
    updater: tauri::State<'_, Updater>,
    id: u32,
    version: String,
    channel: Track,
    on_progress: Channel<u64>,
) -> Result<()> {
    let mut selected = updater.selected.try_lock().map_err(|_| BUSY)?;
    let asset = selected
        .as_mut()
        .filter(|a| a.matches(channel, &version))
        .ok_or(EXPIRED)?;
    asset.ready = false;
    let dir = directory(&app)?;
    updater
        .run(id, async {
            let response = release::open(asset).await?;
            save(&dir, asset, response, |n| {
                let _ = on_progress.send(n);
            })
            .await
        })
        .await?;
    asset.ready = true;
    Ok(())
}

struct Partial(PathBuf);
impl Drop for Partial {
    fn drop(&mut self) {
        // Covers cancellation, truncated responses and mismatches.
        let _ = std::fs::remove_file(&self.0);
    }
}

async fn save(
    dir: &Path,
    asset: &Asset,
    mut response: reqwest::Response,
    progress: impl Fn(u64),
) -> Result<()> {
    if response.status() != reqwest::StatusCode::OK
        || response.content_length().is_some_and(|n| n != asset.size)
        || !(1..=MAX_BYTES).contains(&asset.size)
    {
        return Err(BAD_FILE);
    }
    fs::create_dir_all(dir).await.map_err(|_| IO_ERROR)?;
    let path = dir.join(&asset.name);
    let temp = Partial(dir.join(format!("download-{}.part", std::process::id())));
    // A previous hard exit can leave a partial. Never follow it as a symlink.
    remove_if_present(&temp.0).await?;
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp.0)
        .await
        .map_err(|_| IO_ERROR)?;
    let mut total = 0u64;
    let mut reported = 0;
    let mut hash = Sha256::new();
    while let Some(bytes) = response
        .chunk()
        .await
        .map_err(|_| "更新下载中断，请重新下载。")?
    {
        total += bytes.len() as u64;
        if total > asset.size {
            return Err(BAD_FILE);
        }
        file.write_all(&bytes).await.map_err(|_| IO_ERROR)?;
        hash.update(&bytes);
        if total == asset.size || total - reported >= 256 * 1024 {
            progress(total);
            reported = total;
        }
    }
    if total != asset.size || hash.finalize().as_slice() != asset.digest {
        return Err(BAD_FILE);
    }
    file.flush().await.map_err(|_| IO_ERROR)?;
    file.sync_all().await.map_err(|_| IO_ERROR)?;
    drop(file);
    remove_if_present(&path).await?;
    fs::rename(&temp.0, &path).await.map_err(|_| IO_ERROR)?;
    Ok(())
}

async fn remove_if_present(path: &Path) -> Result<()> {
    match fs::remove_file(path).await {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(IO_ERROR),
    }
}

async fn verify(path: &Path, asset: &Asset) -> Result<()> {
    let meta = fs::symlink_metadata(path).await.map_err(|_| EXPIRED)?;
    if !meta.is_file() || meta.len() != asset.size {
        return Err(BAD_FILE);
    }
    let mut file = fs::File::open(path)
        .await
        .map_err(|_| IO_ERROR)?
        .take(asset.size + 1);
    let mut hash = Sha256::new();
    let mut buf = vec![0; 65536];
    loop {
        let n = file.read(&mut buf).await.map_err(|_| IO_ERROR)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    if hash.finalize().as_slice() != asset.digest {
        return Err(BAD_FILE);
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn install_update(
    app: tauri::AppHandle,
    updater: tauri::State<'_, Updater>,
    version: String,
    channel: Track,
) -> Result<&'static str> {
    let selected = updater.selected.try_lock().map_err(|_| BUSY)?;
    let asset = selected
        .as_ref()
        .filter(|a| a.ready && a.matches(channel, &version))
        .ok_or(EXPIRED)?;
    let path = directory(&app)?.join(&asset.name);
    verify(&path, asset).await?;
    #[cfg(target_os = "android")]
    return android::install(&app, &path, &version).await;
    #[cfg(target_os = "windows")]
    return windows::install(&app, &path, asset.digest).await;
    #[cfg(not(any(target_os = "android", target_os = "windows")))]
    Err(UNSUPPORTED)
}

#[cfg(test)]
mod tests;
