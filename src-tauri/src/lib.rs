/// Both hosts use the same local UI. No shell, file-system or network plugins.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("failed to run FramePeek");
}
