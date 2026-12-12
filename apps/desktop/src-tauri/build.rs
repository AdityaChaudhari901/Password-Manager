fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "desktop_storage_status",
            "desktop_vault_status",
            "desktop_create_sample",
            "desktop_unlock_sample",
            "desktop_lock",
        ]),
    ))
    .expect("desktop command manifest could not be built");
}
