#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    tauri::Builder::default()
        .plugin(
            tauri::plugin::Builder::<_, ()>::new("local-navigation")
                .on_navigation(|_, url| {
                    url.scheme() == "http"
                        && match (url.host_str(), url.port_or_known_default()) {
                            (Some("tauri.localhost"), Some(80)) => true,
                            (Some("127.0.0.1"), Some(1420)) => {
                                cfg!(debug_assertions) && tauri::is_dev()
                            }
                            _ => false,
                        }
                })
                .build(),
        )
        .run(tauri::generate_context!())
        .expect("desktop application failed to start");
}
