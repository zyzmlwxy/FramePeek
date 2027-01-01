mod online;

use std::sync::Mutex;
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

    // A new query or cancellation drops the response body and network future.
    async fn run<T>(
        &self,
        id: u32,
        lookup: impl std::future::Future<Output = Result<T, &'static str>>,
    ) -> Result<T, &'static str> {
        let cancelled = self.start(id);
        let result = tokio::select! {
            biased;
            _ = cancelled => Err("已取消查询"),
            result = lookup => result,
        };
        self.clear(id);
        result
    }
}

#[tauri::command]
async fn lookup_online(
    hash: String,
    id: u32,
    active: tauri::State<'_, Active>,
) -> Result<online::Summary, &'static str> {
    active.run(id, online::lookup(&hash)).await
}

#[tauri::command]
fn cancel_magnet(id: u32, active: tauri::State<'_, Active>) {
    active.clear(id);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(Active::default())
        .invoke_handler(tauri::generate_handler![lookup_online, cancel_magnet])
        .run(tauri::generate_context!())
        .expect("failed to run FramePeek");
}
