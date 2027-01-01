//! Hand the verified file to Android. No WebView-supplied URI, path or Intent.
use jni::objects::JClass;
use std::{path::Path, time::Duration};
use tauri::Manager;
use tokio::sync::oneshot;

const UNAVAILABLE: &str = "无法打开系统安装界面，请返回帧览后重试。";

pub(super) async fn install(
    app: &tauri::AppHandle,
    path: &Path,
    version: &str,
) -> Result<&'static str, &'static str> {
    let (tx, rx) = oneshot::channel();
    app.get_webview_window("main")
        .ok_or(UNAVAILABLE)?
        .with_webview(move |webview| {
            webview.jni_handle().exec(move |env, activity, _| {
                let context = env
                    .get_java_vm()
                    .and_then(|vm| Ok((vm, env.new_global_ref(activity)?)));
                if context.is_err() {
                    let _ = env.exception_clear();
                }
                let _ = tx.send(context);
            });
        })
        .map_err(|_| UNAVAILABLE)?;
    let (vm, activity) = tokio::time::timeout(Duration::from_secs(10), rx)
        .await
        .map_err(|_| UNAVAILABLE)?
        .map_err(|_| UNAVAILABLE)?
        .map_err(|_| UNAVAILABLE)?;

    // PackageManager can spend substantial time checking archive signatures.
    // Keep that work off the main looper and use Wry's app class loader.
    let path = path.to_str().ok_or(UNAVAILABLE)?.to_owned();
    let version = version.to_owned();
    let status = tauri::async_runtime::spawn_blocking(move || -> jni::errors::Result<i32> {
        let mut env = vm.attach_current_thread()?;
        let result = env.with_local_frame(8, |env| {
            let name = env.new_string("io.github.zyzmlwxy.framepeek.UpdateInstaller")?;
            let class = env
                .call_method(
                    &activity,
                    "getAppClass",
                    "(Ljava/lang/String;)Ljava/lang/Class;",
                    &[(&name).into()],
                )?
                .l()?;
            let path = env.new_string(path)?;
            let version = env.new_string(version)?;
            env.call_static_method(
                JClass::from(class),
                "install",
                "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;)I",
                &[activity.as_obj().into(), (&path).into(), (&version).into()],
            )?
            .i()
        });
        if result.is_err() {
            let _ = env.exception_clear();
        }
        result
    })
    .await
    .map_err(|_| UNAVAILABLE)?
    .map_err(|_| UNAVAILABLE)?;

    match status {
        0 => Ok("installer"),
        1 => Ok("permission"),
        2 => Err("安装包无效，或应用标识、版本与更新信息不符。"),
        3 => Err("安装包签名与当前版本不同，请使用与当前版本签名一致的更新包。"),
        _ => Err(UNAVAILABLE),
    }
}
