mod bencode;
#[cfg(windows)]
mod direct;
mod discovery;
mod magnet;
mod net;
mod peer;
#[cfg(test)]
mod tests;
mod tracker;

use std::sync::Mutex;
use tauri::ipc::{Channel, Response};
use tokio::sync::oneshot;

#[derive(Default)]
struct Active(Mutex<Option<(u32, oneshot::Sender<()>)>>);

impl Active {
    fn start(&self, id: u32) -> oneshot::Receiver<()> {
        let (tx, rx) = oneshot::channel();
        // Dropping the previous sender also wakes the previous receiver.
        *self.0.lock().unwrap() = Some((id, tx));
        rx
    }

    fn clear(&self, id: u32) {
        let mut slot = self.0.lock().unwrap();
        if slot.as_ref().is_some_and(|(active, _)| *active == id) {
            slot.take();
        }
    }
}

#[tauri::command]
fn supports_peer_direct() -> bool {
    cfg!(windows)
}

#[tauri::command]
async fn resolve_magnet(
    link: String,
    id: u32,
    direct_peers: Option<bool>,
    progress: Channel<magnet::Progress>,
    active: tauri::State<'_, Active>,
) -> Result<Response, String> {
    let cancelled = active.start(id);
    let result = tokio::select! {
        biased;
        _ = cancelled => Err("已取消解析".into()),
        result = magnet::resolve(&link, direct_peers.unwrap_or(false), |p| { let _ = progress.send(p); }) => result,
    };
    active.clear(id);
    result.map(Response::new)
}

#[tauri::command]
fn cancel_magnet(id: u32, active: tauri::State<'_, Active>) {
    active.clear(id);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(Active::default())
        .invoke_handler(tauri::generate_handler![
            resolve_magnet,
            cancel_magnet,
            supports_peer_direct
        ])
        .run(tauri::generate_context!())
        .expect("failed to run FramePeek");
}
