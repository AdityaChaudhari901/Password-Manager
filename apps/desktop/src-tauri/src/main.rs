#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod storage_status;

fn bundled_page(url: &tauri::Url) -> bool {
    url.scheme() == "http"
        && url.host_str() == Some("tauri.localhost")
        && url.port_or_known_default() == Some(80)
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.path(), "/" | "/index.html")
        && url.query().is_none()
}

fn main_window(
    app: &tauri::App,
) -> Result<tauri::WebviewWindowBuilder<'_, tauri::Wry, tauri::App>, Box<dyn std::error::Error>> {
    let window = app.config().app.windows.first().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "missing main window configuration",
        )
    })?;
    Ok(tauri::WebviewWindowBuilder::from_config(app, window)?
        .on_navigation(|url| {
            if tauri::is_dev() {
                url.scheme() == "http"
                    && url.host_str() == Some("127.0.0.1")
                    && url.port() == Some(1420)
            } else {
                bundled_page(url)
            }
        })
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny))
}

fn main() {
    let builder = tauri::Builder::default().setup(|app| {
        #[cfg(windows)]
        storage_status::prepare(app);
        main_window(app)?.build()?;
        Ok(())
    });
    #[cfg(windows)]
    let builder = storage_status::register(builder);
    builder
        .run(tauri::generate_context!())
        .expect("desktop application failed to start");
}
