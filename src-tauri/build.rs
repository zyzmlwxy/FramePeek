fn main() {
    // Tauri regenerates gen/android on fresh checkouts. Use its managed
    // manifest block so repeated builds don't duplicate the permission.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        tauri_utils::build::update_android_manifest(
            "framepeek-network-state",
            "manifest",
            r#"<uses-permission android:name="android.permission.ACCESS_NETWORK_STATE" />"#.into(),
        )
        .expect("cannot configure Android network state permission");
    }
    tauri_build::build()
}
