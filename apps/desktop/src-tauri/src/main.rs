#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod storage_status;
#[cfg(windows)]
mod vault_commands;
#[cfg(windows)]
mod windows_backup;
#[cfg(windows)]
mod windows_lifecycle;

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
    #[cfg(windows)]
    let handle = app.handle().clone();
    Ok(tauri::WebviewWindowBuilder::from_config(app, window)?
        .on_navigation(move |url| {
            if tauri::is_dev() {
                url.scheme() == "http"
                    && url.host_str() == Some("127.0.0.1")
                    && url.port() == Some(1420)
            } else {
                let allowed = bundled_page(url);
                #[cfg(windows)]
                if allowed {
                    storage_status::revoke(&handle);
                }
                allowed
            }
        })
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .on_page_load(|_window, _payload| {
            #[cfg(windows)]
            match _payload.event() {
                tauri::webview::PageLoadEvent::Started => storage_status::revoke(&_window),
                tauri::webview::PageLoadEvent::Finished => {
                    storage_status::publish_document(&_window, _payload.url())
                }
            }
        }))
}

fn main() {
    let builder = tauri::Builder::default().setup(|app| {
        #[cfg(windows)]
        storage_status::prepare(app);
        let _window = main_window(app)?.build()?;
        #[cfg(windows)]
        storage_status::watch(&_window);
        Ok(())
    });
    #[cfg(windows)]
    let builder = storage_status::register(builder);
    builder
        .run(tauri::generate_context!())
        .expect("desktop application failed to start");
}
