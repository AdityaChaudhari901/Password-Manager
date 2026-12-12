fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "desktop_storage_status",
            "desktop_vault_status",
            "desktop_create_sample",
            "desktop_unlock_sample",
            "desktop_lock",
            "desktop_list_records",
            "desktop_get_record",
            "desktop_save_record",
            "desktop_generate_sample",
            "desktop_create_backup",
        ]),
    ))
    .expect("desktop command manifest could not be built");
}
