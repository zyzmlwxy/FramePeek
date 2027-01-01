mod online;
mod updates;

use reqwest::Url;
use std::sync::Mutex;
use tokio::sync::oneshot;

#[derive(Default)]
struct Active(Mutex<Option<Query>>);

struct Query {
    id: u32,
    // Dropping the sender stops the pending HTTP request.
    cancel: Option<oneshot::Sender<()>>,
    screenshots: Vec<Url>,
    loading: Option<(u32, oneshot::Sender<()>)>,
}

impl Active {
    fn start(&self, id: u32) -> oneshot::Receiver<()> {
        let (tx, rx) = oneshot::channel();
        *self.0.lock().unwrap() = Some(Query {
            id,
            cancel: Some(tx),
            screenshots: Vec::new(),
            loading: None,
        });
        rx
    }

    fn clear(&self, id: u32) {
        let mut slot = self.0.lock().unwrap();
        if slot.as_ref().is_some_and(|query| query.id == id) {
            slot.take();
        }
    }

    async fn run(
        &self,
        id: u32,
        lookup: impl std::future::Future<Output = online::Result<online::Summary>>,
    ) -> online::Result<online::Summary> {
        let cancelled = self.start(id);
        let mut result = tokio::select! {
            biased;
            _ = cancelled => Err("已取消查询"),
            result = lookup => result,
        };
        let mut slot = self.0.lock().unwrap();
        let Some(query) = slot.as_mut().filter(|q| q.id == id) else {
            return Err("已取消查询");
        };
        if let Ok(summary) = &mut result {
            query.screenshots = std::mem::take(&mut summary.urls);
        }
        query.cancel = None;
        if query.screenshots.is_empty() {
            slot.take();
        }
        result
    }

    // The WebView can choose an index, never a network address.
    fn begin_image(
        &self,
        query_id: u32,
        index: usize,
        id: u32,
    ) -> online::Result<(Url, oneshot::Receiver<()>)> {
        let mut slot = self.0.lock().unwrap();
        let query = slot
            .as_mut()
            .filter(|q| q.id == query_id)
            .ok_or("摘要已失效，请重新查询。")?;
        let url = query
            .screenshots
            .get(index)
            .ok_or("没有这张截图。")?
            .clone();
        let (tx, rx) = oneshot::channel();
        query.loading = Some((id, tx));
        Ok((url, rx))
    }

    fn stop_image(&self, query_id: u32, id: u32) {
        let mut slot = self.0.lock().unwrap();
        if let Some(query) = slot.as_mut().filter(|q| q.id == query_id) {
            if query.loading.as_ref().is_some_and(|(job, _)| *job == id) {
                query.loading.take();
            }
        }
    }

    async fn image(
        &self,
        query_id: u32,
        index: usize,
        id: u32,
        allow_external: bool,
    ) -> online::Result<String> {
        let (url, cancelled) = self.begin_image(query_id, index, id)?;
        let result = tokio::select! {
            biased;
            _ = cancelled => Err("已取消加载截图"),
            result = online::screenshot(url, allow_external) => result,
        };
        self.stop_image(query_id, id);
        result
    }
}

#[tauri::command]
async fn lookup_online(
    hash: String,
    id: u32,
    active: tauri::State<'_, Active>,
) -> online::Result<online::Summary> {
    active.run(id, online::lookup(&hash)).await
}

#[tauri::command]
fn cancel_magnet(id: u32, active: tauri::State<'_, Active>) {
    active.clear(id);
}

#[tauri::command]
async fn load_screenshot(
    query_id: u32,
    index: usize,
    id: u32,
    allow_external: Option<bool>,
    active: tauri::State<'_, Active>,
) -> online::Result<String> {
    active
        .image(query_id, index, id, allow_external.unwrap_or(false))
        .await
}

#[tauri::command]
fn cancel_screenshot(query_id: u32, id: u32, active: tauri::State<'_, Active>) {
    active.stop_image(query_id, id);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(Active::default())
        .manage(updates::Updater::default())
        .invoke_handler(tauri::generate_handler![
            lookup_online,
            cancel_magnet,
            load_screenshot,
            cancel_screenshot,
            updates::check_update,
            updates::download_update,
            updates::cancel_update,
            updates::install_update
        ])
        .run(tauri::generate_context!())
        .expect("failed to run FramePeek");
}
