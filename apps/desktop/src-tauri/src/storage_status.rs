use password_manager_vault_core::ProtectedVaultDirectory;
use tauri::{
    ipc::{InvokeBody, Request},
    App, Builder, Manager, Runtime, State, Url, Webview,
};

struct Storage(Option<ProtectedVaultDirectory>);

pub fn prepare<R: Runtime>(app: &App<R>) {
    if tauri::is_dev() {
        return;
    }
    let directory = app.path().local_data_dir().ok().and_then(|path| {
        let root = path.join(format!("{}.vault-fixtures", app.config().identifier));
        ProtectedVaultDirectory::open_or_create(&root).ok()
    });
    app.manage(Storage(directory));
}

pub fn register<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    if tauri::is_dev() {
        builder
    } else {
        builder.invoke_handler(tauri::generate_handler![desktop_storage_status])
    }
}

fn accepts_bundled_main(label: &str, url: &Url, is_dev: bool) -> bool {
    !is_dev && label == "main" && super::bundled_page(url)
}

#[tauri::command]
fn desktop_storage_status<R: Runtime>(
    webview: Webview<R>,
    storage: State<'_, Storage>,
    request: Request<'_>,
) -> Result<&'static str, &'static str> {
    let url = webview.url().map_err(|_| "DENIED")?;
    if !accepts_bundled_main(webview.label(), &url, tauri::is_dev()) {
        return Err("DENIED");
    }
    if !matches!(request.body(), InvokeBody::Json(body) if body.as_object().is_some_and(|map| map.is_empty()))
    {
        return Err("INVALID_REQUEST");
    }
    Ok(if storage.0.is_some() {
        "ready"
    } else {
        "unavailable"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::{ipc::CallbackFn, test, webview::InvokeRequest, WebviewUrl, WebviewWindowBuilder};

    #[test]
    fn authorizes_only_the_bundled_main_document() {
        let bundled = Url::parse("http://tauri.localhost/").unwrap();
        assert!(accepts_bundled_main("main", &bundled, false));
        assert!(!accepts_bundled_main("preview", &bundled, false));
        assert!(!accepts_bundled_main("main", &bundled, true));
        for untrusted in [
            "http://127.0.0.1:1420/",
            "http://tauri.localhost:1420/",
            "https://tauri.localhost/",
            "http://tauri.localhost.example.test/",
            "http://tauri.localhost/other.html",
            "http://tauri.localhost/?test",
        ] {
            assert!(!accepts_bundled_main(
                "main",
                &Url::parse(untrusted).unwrap(),
                false
            ));
        }
    }

    #[test]
    fn ipc_is_denied_outside_the_bundled_main_webview() {
        let app = register(test::mock_builder())
            .build(tauri::generate_context!())
            .unwrap();
        let bundled_url = Url::parse("http://tauri.localhost/").unwrap();
        let other =
            WebviewWindowBuilder::new(&app, "other", WebviewUrl::External(bundled_url.clone()))
                .build()
                .unwrap();
        let main =
            WebviewWindowBuilder::new(&app, "main", WebviewUrl::External(bundled_url.clone()))
                .build()
                .unwrap();
        let request = |url, body| InvokeRequest {
            cmd: "desktop_storage_status".into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url,
            body,
            headers: Default::default(),
            invoke_key: test::INVOKE_KEY.into(),
        };
        let empty = || InvokeBody::Json("{}".parse().unwrap());
        assert!(test::get_ipc_response(&other, request(bundled_url.clone(), empty())).is_err());
        for origin in ["http://127.0.0.1:1420/", "https://other.example.test/"] {
            let origin = Url::parse(origin).unwrap();
            assert!(test::get_ipc_response(&main, request(origin, empty())).is_err());
        }
        if tauri::is_dev() {
            prepare(&app);
            assert!(app.try_state::<Storage>().is_none());
            assert!(test::get_ipc_response(&main, request(bundled_url, empty())).is_err());
        } else {
            app.manage(Storage(None));
            test::assert_ipc_response(
                &main,
                request(bundled_url.clone(), empty()),
                Ok("unavailable"),
            );
            let unexpected = InvokeBody::Json(r#"{"path":"unexpected"}"#.parse().unwrap());
            test::assert_ipc_response(
                &main,
                request(bundled_url.clone(), unexpected),
                Err("INVALID_REQUEST"),
            );
            let oversized = InvokeBody::Raw(vec![0; 4096]);
            test::assert_ipc_response(
                &main,
                request(bundled_url, oversized),
                Err("INVALID_REQUEST"),
            );
        }
    }

    #[cfg(feature = "custom-protocol")]
    #[test]
    #[ignore = "requires Windows WebView2 and a desktop session"]
    fn bundled_webview_calls_the_storage_preflight() {
        use std::{
            sync::{
                atomic::{AtomicBool, Ordering},
                mpsc, Arc,
            },
            thread,
            time::Duration,
        };

        let fixture = tempfile::tempdir().unwrap();
        let directory = fixture.path().join("vaults");
        let profile = fixture.path().join("webview-profile");
        let received_ready = Arc::new(AtomicBool::new(false));
        let observed = Arc::clone(&received_ready);
        let app = register(Builder::default().any_thread())
            .setup(move |app| {
                app.manage(Storage(Some(ProtectedVaultDirectory::open_or_create(&directory)?)));
                crate::main_window(app)?
                    .visible(false)
                    .data_directory(profile)
                    .initialization_script(r#"
                        document.addEventListener('DOMContentLoaded', async () => {
                            try {
                                const status = await window.__TAURI_INTERNALS__.invoke('desktop_storage_status');
                                document.title = status === 'ready' ? 'Storage test passed' : 'Storage test failed';
                            } catch {
                                document.title = 'Storage test failed';
                            }
                        }, { once: true });
                    "#)
                    .on_document_title_changed(move |window, title| match title.as_str() {
                        "Storage test passed" => {
                            observed.store(true, Ordering::Release);
                            window.app_handle().exit(0);
                        }
                        "Storage test failed" => window.app_handle().exit(1),
                        _ => (),
                    })
                    .build()?;
                Ok(())
            })
            .build(tauri::generate_context!())
            .unwrap();
        let handle = app.handle().clone();
        let (finished, wait) = mpsc::channel();
        let timeout = thread::spawn(move || {
            if wait.recv_timeout(Duration::from_secs(20)).is_err() {
                handle.exit(2);
            }
        });
        let exit = app.run_return(|_, _| {});
        let _ = finished.send(());
        timeout.join().unwrap();
        assert_eq!(exit, 0);
        assert!(received_ready.load(Ordering::Acquire));
    }
}
