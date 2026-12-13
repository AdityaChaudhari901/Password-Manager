use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

use password_manager_vault_core::{
    new_vault_id, DesktopSettings, PrimaryVault, PrimaryVaultStatus, ProtectedVaultDirectory,
    RestoreArchive, RestorePreview, SessionError, UnlockAdmission, Uuid, VaultError,
};
use serde::{Deserialize, Serialize};
use tauri::{
    ipc::{Invoke, InvokeBody, InvokeError, InvokeMessage},
    App, Builder, Manager, Runtime, Url, Webview, WebviewWindow,
};

use crate::vault_commands;
use crate::windows_backup::ArchivePicker;

const SAMPLE_PASSPHRASE: &[u8] = b"public desktop onboarding fixture only";

struct Storage {
    owner: Option<Arc<PrimaryVault>>,
    watching: AtomicBool,
    document: Mutex<Option<Uuid>>,
    archive_busy: Arc<AtomicBool>,
    #[cfg(all(test, feature = "custom-protocol"))]
    backup_picker: Mutex<Option<TestPicker>>,
}

#[cfg(all(test, feature = "custom-protocol"))]
type TestPicker = Box<dyn FnMut(ArchivePicker) -> TestSelection + Send>;

#[cfg(all(test, feature = "custom-protocol"))]
enum TestSelection {
    CancelNative(PathBuf),
    Pick(PathBuf),
}

impl Storage {
    fn new(owner: Option<PrimaryVault>) -> Self {
        Self {
            owner: owner.map(Arc::new),
            watching: AtomicBool::new(false),
            document: Mutex::new(None),
            archive_busy: Arc::new(AtomicBool::new(false)),
            #[cfg(all(test, feature = "custom-protocol"))]
            backup_picker: Mutex::new(None),
        }
    }
}

pub fn prepare<R: Runtime>(app: &App<R>) {
    if tauri::is_dev() {
        return;
    }
    let owner = app.path().local_data_dir().ok().and_then(|path| {
        let root = path.join(format!("{}.vault-fixtures", app.config().identifier));
        let root = ProtectedVaultDirectory::open_or_create(&root).ok()?;
        PrimaryVault::open(root).ok()
    });
    app.manage(Storage::new(owner));
}

pub fn watch(window: &WebviewWindow) {
    let Some(storage) = window.try_state::<Storage>() else {
        return;
    };
    let (Some(owner), Ok(hwnd)) = (&storage.owner, window.hwnd()) else {
        return;
    };
    // SAFETY: setup is on the main window's creating thread and the window is live.
    let watching = unsafe { crate::windows_lifecycle::register(hwnd.0, Arc::clone(owner)) };
    storage.watching.store(watching, Ordering::Release);
    let app = window.app_handle().clone();
    window.on_window_event(move |event| {
        if matches!(
            event,
            tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
        ) {
            if let Some(storage) = app.try_state::<Storage>() {
                storage.watching.store(false, Ordering::Release);
            }
            revoke(&app);
        }
    });
}

pub fn revoke<R: Runtime>(source: &impl Manager<R>) {
    if let Some(storage) = source.try_state::<Storage>() {
        let mut document = storage
            .document
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(owner) = &storage.owner {
            owner.lock();
        }
        *document = None;
    }
}

pub fn publish_document(window: &WebviewWindow, url: &Url) {
    if !accepts_bundled_main(window.label(), url, tauri::is_dev()) {
        return;
    }
    let Some(state) = window.try_state::<Storage>() else {
        return;
    };
    let Ok(id) = new_vault_id() else {
        return;
    };
    let Ok(mut document) = state.document.lock() else {
        return;
    };
    *document = Some(id);
    drop(document);
    if window
        .eval(format!("window.__PM_VAULT_DOCUMENT__ = '{id}';"))
        .is_err()
    {
        revoke(window);
    }
}

pub fn register<R: Runtime>(builder: Builder<R>) -> Builder<R> {
    if tauri::is_dev() {
        builder
    } else {
        builder.invoke_handler(dispatch)
    }
}

fn accepts_bundled_main(label: &str, url: &Url, is_dev: bool) -> bool {
    !is_dev && label == "main" && super::bundled_page(url)
}

fn authorize<R: Runtime>(webview: &Webview<R>) -> Result<(), &'static str> {
    let url = webview.url().map_err(|_| "DENIED")?;
    if !accepts_bundled_main(webview.label(), &url, tauri::is_dev()) {
        return Err("DENIED");
    }
    Ok(())
}

fn dispatch<R: Runtime>(invoke: Invoke<R>) -> bool {
    let command = invoke.message.command();
    if !matches!(
        command,
        "desktop_storage_status"
            | "desktop_vault_status"
            | "desktop_create_sample"
            | "desktop_unlock_sample"
            | "desktop_create_backup"
            | "desktop_preview_restore"
            | "desktop_confirm_restore"
            | "desktop_cancel_restore"
            | "desktop_get_settings"
            | "desktop_save_settings"
            | "desktop_lock"
    ) && !vault_commands::is_command(command)
    {
        return false;
    }
    let webview = invoke.message.webview_ref();
    let setup =
        authorize(webview).and_then(|()| webview.try_state::<Storage>().ok_or("UNAVAILABLE"));
    let storage = match setup {
        Ok(storage) => storage,
        Err(error) => {
            invoke.resolver.reject(error);
            return true;
        }
    };
    if command == "desktop_storage_status" {
        if matches!(invoke.message.payload(), InvokeBody::Json(body) if body.as_object().is_some_and(|map| map.is_empty()))
        {
            invoke.resolver.resolve(if storage.owner.is_some() {
                "ready"
            } else {
                "unavailable"
            });
        } else {
            invoke.resolver.reject("INVALID_REQUEST");
        }
        return true;
    }
    // Capture authorization before scheduling any blocking work. A queued request must retain its
    // admission if Windows locks, the page reloads, or the user locks the vault.
    let (owner, admission, document) = match admit(&invoke.message, &storage) {
        Ok(value) => value,
        Err(error) => {
            invoke.resolver.reject(error);
            return true;
        }
    };
    if vault_commands::is_command(command) {
        if owner.with_active_admission(admission, || ()).is_none() {
            invoke.resolver.reject("LOCKED");
            return true;
        }
        match vault_commands::Request::parse(command, invoke.message.payload()) {
            Ok(request) => send_vault_reply(invoke, owner, admission, document, request),
            Err(error) => invoke.resolver.reject(error),
        }
        return true;
    }
    match command {
        "desktop_vault_status" => {
            let status = match owner.status() {
                PrimaryVaultStatus::Missing => "new",
                PrimaryVaultStatus::Locked => "locked",
                PrimaryVaultStatus::Unlocked => "unlocked",
            };
            invoke.resolver.resolve((status, admission.ticket()));
        }
        "desktop_lock" => {
            owner.lock();
            invoke.resolver.resolve(());
        }
        "desktop_get_settings" => invoke.resolver.respond_async(async move {
            run_operation(move || Ok(owner.settings()?))
                .await
                .map_err(InvokeError::from)
        }),
        "desktop_save_settings" => {
            let preferences = match invoke.message.payload() {
                InvokeBody::Json(args) => args
                    .get("payload")
                    .filter(|payload| payload.is_object())
                    .and_then(|payload| DesktopSettings::deserialize(payload).ok()),
                InvokeBody::Raw(_) => None,
            };
            if let Some(preferences) = preferences {
                invoke.resolver.respond_async(async move {
                    run_operation(move || owner.save_settings(admission, preferences))
                        .await
                        .map_err(InvokeError::from)
                });
            } else {
                invoke.resolver.reject("INVALID_REQUEST");
            }
        }
        "desktop_create_backup" | "desktop_preview_restore" => {
            let kind = if command == "desktop_create_backup" {
                ArchivePicker::BackupFolder
            } else {
                ArchivePicker::RestoreFile
            };
            let archive_busy = Arc::clone(&storage.archive_busy);
            send_archive(invoke, archive_busy, owner, admission, document, kind);
        }
        "desktop_confirm_restore" | "desktop_cancel_restore" => {
            let confirm = command == "desktop_confirm_restore";
            match restore_token(invoke.message.payload()) {
                Ok(token) => finish_restore(invoke, owner, admission, document, token, confirm),
                Err(error) => invoke.resolver.reject(error),
            }
        }
        "desktop_create_sample" => invoke.resolver.respond_async(async move {
            run_operation(move || owner.create(SAMPLE_PASSPHRASE))
                .await
                .map_err(InvokeError::from)
        }),
        "desktop_unlock_sample" => invoke.resolver.respond_async(async move {
            run_operation(move || owner.unlock(SAMPLE_PASSPHRASE, admission))
                .await
                .map_err(InvokeError::from)
        }),
        _ => unreachable!(),
    }
    true
}

fn admit<R: Runtime>(
    message: &InvokeMessage<R>,
    storage: &Storage,
) -> Result<(Arc<PrimaryVault>, UnlockAdmission, Uuid), &'static str> {
    let InvokeBody::Json(body) = message.payload() else {
        return Err("INVALID_REQUEST");
    };
    let args = body.as_object().ok_or("INVALID_REQUEST")?;
    let has_payload = vault_commands::is_command(message.command())
        || matches!(
            message.command(),
            "desktop_confirm_restore" | "desktop_cancel_restore" | "desktop_save_settings"
        );
    let has_ticket = has_payload
        || matches!(
            message.command(),
            "desktop_unlock_sample" | "desktop_create_backup" | "desktop_preview_restore"
        );
    let id = args
        .get("document")
        .and_then(|arg| arg.as_str())
        .filter(|id| id.len() == 36)
        .and_then(|id| Uuid::try_parse(id).ok())
        .ok_or("INVALID_REQUEST")?;
    if args.len() != 1 + usize::from(has_ticket) + usize::from(has_payload) {
        return Err("INVALID_REQUEST");
    }
    let requested = if has_ticket {
        Some(
            args.get("admission")
                .and_then(|arg| arg.as_str())
                .filter(|arg| arg.len() <= 41)
                .ok_or("INVALID_REQUEST")?,
        )
    } else {
        None
    };
    let document = storage.document.lock().map_err(|_| "UNAVAILABLE")?;
    if *document != Some(id) {
        return Err("DENIED");
    }
    if !storage.watching.load(Ordering::Acquire) {
        return Err("UNAVAILABLE");
    }
    let owner = storage.owner.clone().ok_or("UNAVAILABLE")?;
    let admission = owner.admission();
    if requested.is_some_and(|requested| requested != admission.ticket()) {
        return Err("STALE");
    }
    Ok((owner, admission, id))
}

fn send_vault_reply<R: Runtime>(
    invoke: Invoke<R>,
    owner: Arc<PrimaryVault>,
    admission: UnlockAdmission,
    document: Uuid,
    request: vault_commands::Request,
) {
    let view = invoke.message.webview_ref().clone();
    tauri::async_runtime::spawn(async move {
        let worker = Arc::clone(&owner);
        let outcome = run_operation(move || request.run(&worker, admission)).await;
        let target = view.clone();
        // Navigation and webview delivery use the same window event loop. Recheck the document
        // there before sending a result that may have waited on the worker or the UI thread.
        let _ = view.run_on_main_thread(move || {
            let Some(storage) = target.try_state::<Storage>() else {
                invoke.resolver.reject("DENIED");
                return;
            };
            let Ok(active) = storage.document.lock() else {
                invoke.resolver.reject("DENIED");
                return;
            };
            if *active != Some(document) || !storage.watching.load(Ordering::Acquire) {
                invoke.resolver.reject("DENIED");
                return;
            }
            let saved = matches!(
                outcome,
                Ok(vault_commands::Reply::Saved) | Err("SAVED_THEN_LOCKED")
            );
            if owner
                .with_active_admission(admission, || {
                    invoke
                        .resolver
                        .clone()
                        .respond(outcome.map_err(InvokeError::from));
                })
                .is_none()
            {
                invoke
                    .resolver
                    .reject(if saved { "SAVED_THEN_LOCKED" } else { "LOCKED" });
            }
        });
    });
}

struct ArchivePermit(Arc<AtomicBool>);

impl Drop for ArchivePermit {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

enum ArchiveReply {
    Status(&'static str),
    Preview(RestorePreview),
}

#[derive(Serialize)]
struct RestoreReply {
    token: String,
    vault_id: String,
    created_at: u64,
    credentials: u64,
    expires_in_ms: u64,
}

enum ArchiveWork {
    Backup(ProtectedVaultDirectory),
    Restore(RestoreArchive),
}

fn send_archive<R: Runtime>(
    invoke: Invoke<R>,
    archive_busy: Arc<AtomicBool>,
    owner: Arc<PrimaryVault>,
    admission: UnlockAdmission,
    document: Uuid,
    kind: ArchivePicker,
) {
    if !archive_admitted(&owner, kind, admission) {
        invoke.resolver.reject(match kind {
            ArchivePicker::BackupFolder => "BACKUP_LOCK_REQUIRED",
            ArchivePicker::RestoreFile => "RESTORE_LOCK_REQUIRED",
        });
        return;
    }
    if archive_busy.swap(true, Ordering::AcqRel) {
        invoke.resolver.reject("BUSY");
        return;
    }
    let permit = ArchivePermit(archive_busy);
    if matches!(kind, ArchivePicker::RestoreFile) {
        if let Err(error) = owner.begin_restore_picker(admission) {
            invoke.resolver.reject(operation_error(error));
            return;
        }
    }
    let view = invoke.message.webview_ref().clone();
    let target = view.clone();
    let on_schedule_error = invoke.resolver.clone();
    // Posting from a worker prevents Wry from running the modal dialog inline in the IPC callback.
    tauri::async_runtime::spawn(async move {
        if view
            .run_on_main_thread(move || {
                let Some(storage) = target.try_state::<Storage>() else {
                    invoke.resolver.reject("DENIED");
                    return;
                };
                let current = || {
                    storage.watching.load(Ordering::Acquire)
                        && storage
                            .document
                            .lock()
                            .is_ok_and(|active| *active == Some(document))
                        && archive_admitted(&owner, kind, admission)
                };
                if !current() {
                    invoke.resolver.reject("STALE");
                    return;
                }
                // The dialog runs a modal message loop. No document or session guard is held here.
                let choice = pick_archive(&target, &storage, kind);
                if !current() {
                    invoke.resolver.reject("STALE");
                    return;
                }
                let path = match choice {
                    Ok(Some(path)) => path,
                    Ok(None) => {
                        invoke.resolver.resolve("cancelled");
                        return;
                    }
                    Err(error) => {
                        invoke.resolver.reject(error);
                        return;
                    }
                };
                let prepared = match kind {
                    ArchivePicker::BackupFolder => owner
                        .prepare_backup_destination(admission, &path)
                        .map(ArchiveWork::Backup),
                    ArchivePicker::RestoreFile => RestoreArchive::open(&path)
                        .map(ArchiveWork::Restore)
                        .map_err(SessionError::from),
                };
                let work = match prepared {
                    Ok(work) => work,
                    Err(error) => {
                        let category = match error {
                            SessionError::Vault(
                                VaultError::InvalidPath | VaultError::Missing | VaultError::Storage,
                            ) => match kind {
                                ArchivePicker::BackupFolder => "INVALID_DESTINATION",
                                ArchivePicker::RestoreFile => "INVALID_ARCHIVE",
                            },
                            _ => operation_error(error),
                        };
                        invoke.resolver.reject(category);
                        return;
                    }
                };
                tauri::async_runtime::spawn(async move {
                    let worker = Arc::clone(&owner);
                    let outcome = run_operation(move || match work {
                        ArchiveWork::Backup(destination) => {
                            #[cfg(test)]
                            eprintln!("Fixture backup worker started");
                            let filename = format!("Sample vault {}.pmbk", new_vault_id()?);
                            worker.backup_sample(
                                admission,
                                SAMPLE_PASSPHRASE,
                                &destination,
                                filename.as_ref(),
                            )?;
                            #[cfg(test)]
                            eprintln!("Fixture backup worker verified the archive");
                            Ok(ArchiveReply::Status("created"))
                        }
                        ArchiveWork::Restore(input) => {
                            #[cfg(test)]
                            eprintln!("Fixture restore worker started verification");
                            let preview =
                                worker.preview_restore(admission, input, SAMPLE_PASSPHRASE)?;
                            #[cfg(test)]
                            eprintln!("Fixture restore worker verified the stage");
                            Ok(ArchiveReply::Preview(preview))
                        }
                    })
                    .await;
                    send_archive_reply(
                        invoke,
                        &target,
                        owner,
                        admission,
                        document,
                        outcome,
                        Some(permit),
                    );
                });
            })
            .is_err()
        {
            on_schedule_error.reject("UNAVAILABLE");
        }
    });
}

fn archive_admitted(owner: &PrimaryVault, kind: ArchivePicker, admission: UnlockAdmission) -> bool {
    match kind {
        ArchivePicker::BackupFolder => owner.permits_backup(admission),
        ArchivePicker::RestoreFile => owner.permits_restore(admission),
    }
}

fn pick_archive<R: Runtime>(
    view: &Webview<R>,
    _storage: &Storage,
    kind: ArchivePicker,
) -> Result<Option<PathBuf>, &'static str> {
    let parent = view.window().hwnd().map_err(|_| "UNAVAILABLE")?;
    #[cfg(all(test, feature = "custom-protocol"))]
    let selection = _storage
        .backup_picker
        .lock()
        .map_err(|_| "UNAVAILABLE")?
        .as_mut()
        .map(|picker| picker(kind));
    #[cfg(all(test, feature = "custom-protocol"))]
    if let Some(selection) = selection {
        return match selection {
            TestSelection::CancelNative(folder) => {
                crate::windows_backup::cancel_fixture_dialog(parent, &folder, kind)
                    .map_err(|_| "UNAVAILABLE")
            }
            TestSelection::Pick(folder) => Ok(Some(folder)),
        };
    }
    crate::windows_backup::choose_archive(parent, kind).map_err(|_| "UNAVAILABLE")
}

fn restore_token(body: &InvokeBody) -> Result<Uuid, &'static str> {
    let InvokeBody::Json(body) = body else {
        return Err("INVALID_REQUEST");
    };
    body.get("payload")
        .and_then(|payload| payload.as_object())
        .filter(|payload| payload.len() == 1)
        .and_then(|payload| payload.get("token"))
        .and_then(|token| token.as_str())
        .filter(|token| token.len() == 36)
        .and_then(|token| Uuid::try_parse(token).ok())
        .filter(|token| !token.is_nil())
        .ok_or("INVALID_REQUEST")
}

fn finish_restore<R: Runtime>(
    invoke: Invoke<R>,
    owner: Arc<PrimaryVault>,
    admission: UnlockAdmission,
    document: Uuid,
    token: Uuid,
    confirm: bool,
) {
    let view = invoke.message.webview_ref().clone();
    tauri::async_runtime::spawn(async move {
        let worker = Arc::clone(&owner);
        let outcome = run_operation(move || {
            if confirm {
                worker.confirm_restore(admission, token)?;
                Ok(ArchiveReply::Status("restored"))
            } else {
                worker.cancel_restore(admission, token)?;
                Ok(ArchiveReply::Status("cancelled"))
            }
        })
        .await;
        send_archive_reply(invoke, &view, owner, admission, document, outcome, None);
    });
}

fn send_archive_reply<R: Runtime>(
    invoke: Invoke<R>,
    view: &Webview<R>,
    owner: Arc<PrimaryVault>,
    admission: UnlockAdmission,
    document: Uuid,
    outcome: Result<ArchiveReply, &'static str>,
    permit: Option<ArchivePermit>,
) {
    let target = view.clone();
    let _ = view.run_on_main_thread(move || {
        let _permit = permit;
        let Some(storage) = target.try_state::<Storage>() else {
            invoke.resolver.reject("DENIED");
            return;
        };
        let Ok(active) = storage.document.lock() else {
            invoke.resolver.reject("DENIED");
            return;
        };
        if *active != Some(document) || !storage.watching.load(Ordering::Acquire) {
            invoke.resolver.reject("DENIED");
            return;
        }
        match outcome {
            Ok(ArchiveReply::Preview(preview)) => {
                if owner
                    .with_restore_preview(admission, preview.token, |remaining| {
                        invoke.resolver.clone().resolve(RestoreReply {
                            token: preview.token.to_string(),
                            vault_id: preview.summary.vault_id.to_string(),
                            created_at: preview.summary.created_at,
                            credentials: preview.summary.credentials,
                            expires_in_ms: remaining.as_millis().max(1) as u64,
                        });
                    })
                    .is_none()
                {
                    invoke.resolver.reject("RESTORE_EXPIRED");
                }
            }
            Ok(ArchiveReply::Status(status)) => invoke.resolver.resolve(status),
            Err(error) => invoke.resolver.reject(error),
        }
    });
}

async fn run_operation<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T, SessionError> + Send + 'static,
) -> Result<T, &'static str> {
    tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(|_| "UNAVAILABLE")?
        .map_err(operation_error)
}

fn operation_error(err: SessionError) -> &'static str {
    match err {
        SessionError::Busy | SessionError::Vault(VaultError::Busy) => "BUSY",
        SessionError::RetryAfter(_) => "RETRY",
        SessionError::Locked => "LOCKED",
        SessionError::CommittedWhileLocking => "SAVED_THEN_LOCKED",
        SessionError::AlreadyUnlocked => "ALREADY_UNLOCKED",
        SessionError::Vault(VaultError::AlreadyExists) => "ALREADY_EXISTS",
        SessionError::Vault(VaultError::Conflict) => "CONFLICT",
        SessionError::Vault(VaultError::InvalidInput) => "INVALID_REQUEST",
        SessionError::Vault(VaultError::AdmissionRevoked) => "STALE",
        SessionError::Vault(VaultError::RestoreExpired) => "RESTORE_EXPIRED",
        SessionError::Vault(VaultError::Missing) => "MISSING_RECORD",
        _ => "UNAVAILABLE",
    }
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
        let request = |command: &str, url, body| InvokeRequest {
            cmd: command.into(),
            callback: CallbackFn(0),
            error: CallbackFn(1),
            url,
            body,
            headers: Default::default(),
            invoke_key: test::INVOKE_KEY.into(),
        };
        let empty = || InvokeBody::Json("{}".parse().unwrap());
        for command in [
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
            "desktop_preview_restore",
            "desktop_confirm_restore",
            "desktop_cancel_restore",
            "desktop_get_settings",
            "desktop_save_settings",
        ] {
            assert!(
                test::get_ipc_response(&other, request(command, bundled_url.clone(), empty()))
                    .is_err()
            );
            for origin in ["http://127.0.0.1:1420/", "https://other.example.test/"] {
                let origin = Url::parse(origin).unwrap();
                assert!(test::get_ipc_response(&main, request(command, origin, empty())).is_err());
            }
        }
        if tauri::is_dev() {
            prepare(&app);
            assert!(app.try_state::<Storage>().is_none());
            assert!(test::get_ipc_response(
                &main,
                request("desktop_vault_status", bundled_url, empty())
            )
            .is_err());
        } else {
            let storage = Storage::new(None);
            *storage.document.lock().unwrap() = Some(Uuid::nil());
            app.manage(storage);
            test::assert_ipc_response(
                &main,
                request("desktop_storage_status", bundled_url.clone(), empty()),
                Ok("unavailable"),
            );
            let unexpected = InvokeBody::Json(r#"{"path":"unexpected"}"#.parse().unwrap());
            test::assert_ipc_response(
                &main,
                request("desktop_create_sample", bundled_url.clone(), unexpected),
                Err("INVALID_REQUEST"),
            );
            let oversized = InvokeBody::Raw(vec![0; 4096]);
            test::assert_ipc_response(
                &main,
                request("desktop_unlock_sample", bundled_url.clone(), oversized),
                Err("INVALID_REQUEST"),
            );
            test::assert_ipc_response(
                &main,
                request(
                    "desktop_unlock_sample",
                    bundled_url.clone(),
                    InvokeBody::Json(
                        r#"{"document":"00000000-0000-0000-0000-000000000000","admission":"0"}"#
                            .parse()
                            .unwrap(),
                    ),
                ),
                Err("UNAVAILABLE"),
            );
            test::assert_ipc_response(
                &main,
                request(
                    "desktop_vault_status",
                    bundled_url,
                    InvokeBody::Json(
                        r#"{"document":"00000000-0000-0000-0000-000000000001"}"#
                            .parse()
                            .unwrap(),
                    ),
                ),
                Err("DENIED"),
            );
        }
    }

    #[cfg(feature = "custom-protocol")]
    #[test]
    #[ignore = "requires Windows WebView2 and a desktop session"]
    fn bundled_webview_restores_unlocks_and_revokes_the_sample_vault() {
        use std::{
            sync::{
                atomic::{AtomicBool, Ordering},
                mpsc, Arc, Mutex,
            },
            thread,
            time::Duration,
        };

        let fixture = tempfile::tempdir().unwrap();
        let directory = fixture.path().join("vaults");
        let profile = fixture.path().join("webview-profile");
        let output = fixture.path().join("chosen");
        std::fs::create_dir(&output).unwrap();
        let unsafe_output = fixture.path().join("inherited");
        std::fs::create_dir_all(unsafe_output.join("Password Manager Backups")).unwrap();
        let chosen_output = output.clone();
        let invalid_archive = fixture.path().join("invalid.pmbk");
        std::fs::write(&invalid_archive, b"invalid synthetic archive fixture").unwrap();
        let source = fixture.path().join("first-run-source");
        std::fs::create_dir(&source).unwrap();
        let first_run_id = new_vault_id().unwrap();
        password_manager_vault_core::Vault::create(&source, first_run_id, SAMPLE_PASSPHRASE)
            .unwrap();
        let first_run_archive = fixture.path().join("first-run.pmbk");
        password_manager_vault_core::create_backup(
            &source,
            first_run_id,
            SAMPLE_PASSPHRASE,
            &first_run_archive,
        )
        .unwrap();
        let received_ready = Arc::new(AtomicBool::new(false));
        let observed = Arc::clone(&received_ready);
        let phase = Arc::new(Mutex::new(String::from("startup")));
        let last_phase = Arc::clone(&phase);
        let app = register(Builder::default().any_thread())
            .setup(move |app| {
                let root = ProtectedVaultDirectory::open_or_create(&directory)?;
                let storage = Storage::new(Some(PrimaryVault::open(root)?));
                let owner = Arc::clone(storage.owner.as_ref().unwrap());
                let mut selections = 0;
                let mut restore_selections = 0;
                *storage.backup_picker.lock().unwrap() = Some(Box::new(move |kind| {
                    if matches!(kind, ArchivePicker::RestoreFile) {
                        if owner.status() == PrimaryVaultStatus::Missing {
                            return TestSelection::Pick(first_run_archive.clone());
                        }
                        restore_selections += 1;
                        return match restore_selections {
                            1 | 5 => TestSelection::CancelNative(chosen_output.clone()),
                            2 => TestSelection::Pick(invalid_archive.clone()),
                            _ => TestSelection::Pick(std::fs::read_dir(chosen_output.join("Password Manager Backups")).unwrap().next().unwrap().unwrap().path()),
                        };
                    }
                    selections += 1;
                    match selections {
                        1 => TestSelection::CancelNative(chosen_output.clone()),
                        2 => {
                            use password_manager_vault_core::SystemEvent;
                            owner.system_event(SystemEvent::SessionLocked);
                            owner.system_event(SystemEvent::SessionUnlocked);
                            TestSelection::Pick(chosen_output.clone())
                        }
                        3 => TestSelection::Pick(unsafe_output.clone()),
                        4 => {
                            assert!(!chosen_output.join("Password Manager Backups").exists());
                            TestSelection::Pick(chosen_output.clone())
                        }
                        _ => panic!("unexpected picker invocation"),
                    }
                }));
                app.manage(storage);
                let window = crate::main_window(app)?
                    .visible(false)
                    .data_directory(profile)
                    .initialization_script(r#"
                        document.addEventListener('DOMContentLoaded', async () => {
                            const delay = () => new Promise(resolve => setTimeout(resolve, 50));
                            const waitFor = async (condition, timeout = 20000) => {
                                const deadline = Date.now() + timeout;
                                while (!condition()) {
                                    if (Date.now() > deadline) throw new Error('fixture timeout');
                                    await delay();
                                }
                            };
                            const heading = () => document.querySelector('h1')?.textContent;
                            const button = label => [...document.querySelectorAll('button')]
                                .find(item => !item.disabled && item.textContent === label);
                            const click = async label => {
                                await waitFor(() => button(label));
                                button(label).click();
                            };
                            const invoke = window.__TAURI__.core.invoke;
                            const reject = async (command, input, expected) => {
                                try {
                                    await invoke(command, input);
                                    throw new Error();
                                } catch (error) {
                                    if (error !== expected) throw error;
                                }
                            };
                            const theme = () => getComputedStyle(document.documentElement).colorScheme;
                            try {
                                if (await invoke('desktop_storage_status') !== 'ready') throw new Error();
                                await waitFor(() => window.__PM_VAULT_DOCUMENT__);
                                const args = { document: window.__PM_VAULT_DOCUMENT__ };
                                const [initial] = await invoke('desktop_vault_status', args);
                                if (initial === 'locked') {
                                    const previous = window.name;
                                    window.name = '';
                                    if (!previous || previous === args.document) throw new Error();
                                    try {
                                        await invoke('desktop_unlock_sample', { document: previous, admission: '0' });
                                        throw new Error();
                                    } catch (error) {
                                        if (error !== 'DENIED') throw error;
                                    }
                                    await waitFor(() => heading() === 'Sample vault locked');
                                    await waitFor(() => theme() === 'dark');
                                    const preferences = await invoke('desktop_get_settings', args);
                                    if (preferences.theme !== 'dark' || preferences.idle_minutes !== 2) throw new Error();
                                    document.title = 'Vault fixture passed';
                                    return;
                                }
                                if (initial !== 'new' || document.querySelector('input')) throw new Error();
                                document.title = 'Vault fixture step settings';
                                const [, settingsAdmission] = await invoke('desktop_vault_status', args);
                                const settingsArgs = { ...args, admission: settingsAdmission };
                                const preference = { theme: 'dark', idle_minutes: 2 };
                                await reject('desktop_get_settings', { document: '00000000-0000-0000-0000-000000000000' }, 'DENIED');
                                await reject('desktop_save_settings', { ...settingsArgs, payload: { ...preference, idle_minutes: 0 } }, 'INVALID_REQUEST');
                                await reject('desktop_save_settings', { ...settingsArgs, payload: { ...preference, path: 'unexpected' } }, 'INVALID_REQUEST');
                                await reject('desktop_save_settings', { ...settingsArgs, payload: ['dark', 60] }, 'INVALID_REQUEST');
                                await click('Settings');
                                const themeField = () => document.querySelector('select[name=theme]');
                                const idleField = () => document.querySelector('input[name=idle_minutes]');
                                await waitFor(() => heading() === 'Settings' && themeField() && idleField());
                                if (themeField().value !== 'system' || idleField().value !== '5') throw new Error();
                                await waitFor(() => document.activeElement === document.querySelector('h1'));
                                document.body.style.zoom = '2';
                                if (document.documentElement.scrollWidth > innerWidth) throw new Error();
                                document.body.style.zoom = '';
                                themeField().value = 'light';
                                idleField().value = '2';
                                await waitFor(() => button('Save settings'));
                                button('Save settings').focus();
                                button('Save settings').click();
                                await waitFor(() => theme() === 'light');
                                if (document.activeElement !== button('Save settings')) throw new Error();
                                themeField().value = 'dark';
                                themeField().dispatchEvent(new Event('change', { bubbles: true }));
                                await waitFor(() => !document.querySelector('.sample-settings [role=status]')?.textContent);
                                await click('Save settings');
                                await waitFor(() => theme() === 'dark');
                                await click('Back to vault');
                                await waitFor(() => document.activeElement === button('Settings'));
                                document.title = 'Vault fixture step first-run preview';
                                await waitFor(() => button('Create sample vault'));
                                if (document.querySelector('input') || document.documentElement.scrollWidth > innerWidth) throw new Error();
                                const firstRunStatus = () => document.querySelector('.sample-restore [role=status]')?.textContent;
                                const firstRunSummary = () => document.querySelector('.sample-restore-review');
                                await click('Choose backup file');
                                await waitFor(() => firstRunSummary()?.querySelectorAll('dd')[2]?.textContent === '0');
                                await waitFor(() => document.activeElement === firstRunSummary()?.querySelector('h3'));
                                if (button('Create sample vault') || document.querySelector('input') ||
                                    firstRunSummary().textContent.includes('previous encrypted vault')) throw new Error();
                                await click('Cancel restore');
                                await waitFor(() => firstRunStatus() === 'Restore cancelled.' && button('Create sample vault'));
                                await waitFor(() => document.activeElement === button('Choose backup file'));
                                if ((await invoke('desktop_vault_status', args))[0] !== 'new') throw new Error();
                                document.title = 'Vault fixture step first-run confirm';
                                await click('Choose backup file');
                                await waitFor(() => firstRunSummary());
                                await click('Restore sample vault');
                                await waitFor(() => heading() === 'Sample vault locked' && firstRunStatus()?.startsWith('Sample vault restored.'));
                                await click('Unlock sample vault');
                                await waitFor(() => heading() === 'Sample vault unlocked');
                                document.title = 'Vault fixture records';
                                const [, recordAdmission] = await invoke('desktop_vault_status', args);
                                const recordArgs = { ...args, admission: recordAdmission };
                                if (button('Settings')) throw new Error();
                                await reject('desktop_save_settings', { ...recordArgs, payload: preference }, 'LOCKED');
                                await reject('desktop_save_settings', { ...settingsArgs, payload: preference }, 'STALE');
                                const field = name => document.querySelector(`[name="${name}"]`);
                                const resultTitle = title => [...document.querySelectorAll('.preview-list li strong')]
                                    .find(item => item.textContent === title);
                                const generatorOptions = { length: 24, lowercase: true, uppercase: true,
                                    digits: true, symbols: true, exclude_ambiguous: true };
                                const generate = 'desktop_generate_sample';
                                await reject('desktop_create_backup', recordArgs, 'BACKUP_LOCK_REQUIRED');
                                {
                                    const generated = await invoke(generate, { ...recordArgs, payload: generatorOptions });
                                    if (Object.keys(generated).join() !== 'password' || generated.password.length !== 24 ||
                                        !/[a-z]/.test(generated.password) || !/[A-Z]/.test(generated.password) ||
                                        !/[0-9]/.test(generated.password) || !/[^a-zA-Z0-9]/.test(generated.password) ||
                                        /[Il1O0o]/.test(generated.password)) throw new Error();
                                }
                                await reject(generate, { ...recordArgs, payload: { ...generatorOptions, length: 129 } }, 'INVALID_REQUEST');
                                await reject(generate, { ...recordArgs, document: '00000000-0000-0000-0000-000000000000', payload: generatorOptions }, 'DENIED');
                                await click('Add sample login');
                                await waitFor(() => field('title'));
                                field('title').value = 'Fixture Mail';
                                field('username').value = 'fixture-reader';
                                field('origins').value = 'https://mail.example.test';
                                await click('Save sample login');
                                await waitFor(() => resultTitle('Fixture Mail'));
                                const first = await invoke('desktop_list_records', { ...recordArgs, payload: { query: 'FIXTURE-READER', offset: 0 } });
                                if (first.records.length !== 1 || first.has_more) throw new Error();
                                const [{ id, revision }] = first.records;
                                const detail = await invoke('desktop_get_record', { ...recordArgs, payload: { id } });
                                if (Object.keys(detail).sort().join() !== 'origins,record' ||
                                    Object.keys(detail.record).sort().join() !== 'favorite,id,revision,title,username' ||
                                    detail.origins.join() !== 'https://mail.example.test') throw new Error();
                                document.querySelector('#sample-search').value = 'absent';
                                await click('Search');
                                await waitFor(() => document.querySelector('.preview-count')?.textContent === 'No sample logins found.');
                                document.querySelector('#sample-search').value = 'FIXTURE';
                                await click('Search');
                                await waitFor(() => resultTitle('Fixture Mail'));
                                resultTitle('Fixture Mail').closest('button').click();
                                await waitFor(() => field('title'));
                                if (field('origins').value !== 'https://mail.example.test') throw new Error();
                                field('title').value = 'Fixture Archive';
                                field('favorite').checked = true;
                                await click('Save sample login');
                                await waitFor(() => resultTitle('Fixture Archive'));
                                await reject('desktop_save_record', { ...recordArgs, payload: {
                                    id, revision, title: 'Stale edit', username: '', favorite: false, origins: [],
                                } }, 'CONFLICT');
                                const archiveButton = resultTitle('Fixture Archive').closest('button');
                                archiveButton.click();
                                await waitFor(() => field('title'));
                                await click('Cancel');
                                await waitFor(() => document.activeElement === archiveButton);
                                resultTitle('Fixture Archive').closest('button').click();
                                await waitFor(() => field('title'));
                                if (!field('favorite').checked) throw new Error();
                                field('title').value = 'Unsaved fixture';
                                document.title = 'Vault fixture generator';
                                const panel = () => document.querySelector('.sample-generator');
                                const shown = () => document.querySelector('#sample-generated-password');
                                await click('Sample password generator');
                                await waitFor(() => field('length'));
                                for (const name of ['lowercase', 'uppercase', 'digits', 'symbols']) field(name).click();
                                await click('Generate sample password');
                                await waitFor(() => panel().querySelector('[role=alert]')?.textContent === 'Select at least one character group.');
                                field('uppercase').click();
                                field('length').value = '128';
                                await click('Generate sample password');
                                await waitFor(() => button('Reveal sample password'));
                                if (!shown().hidden || shown().textContent) throw new Error();
                                await click('Reveal sample password');
                                await waitFor(() => !shown().hidden);
                                if (!/^[A-HJ-NP-Z]{128}$/.test(shown().textContent) || document.documentElement.scrollWidth > innerWidth) throw new Error();
                                await click('Hide sample password');
                                if (shown().textContent) throw new Error();
                                await click('Reveal sample password');
                                await waitFor(() => !shown().hidden);
                                const detached = shown();
                                const toggle = button('Sample password generator');
                                toggle.click();
                                toggle.click();
                                await waitFor(() => shown() && shown() !== detached);
                                if (detached.textContent || shown().textContent || button('Reveal sample password')) throw new Error();
                                await click('Generate sample password');
                                await click('Reveal sample password');
                                await waitFor(() => !shown().hidden);
                                await waitFor(() => panel().querySelector('[role=status]')?.textContent === 'Sample password expired.', 35000);
                                if (shown().textContent || button('Reveal sample password')) throw new Error();
                                await click('Generate sample password');
                                await click('Reveal sample password');
                                await waitFor(() => !shown().hidden);
                                const revoked = shown();
                                document.title = 'Vault fixture suspend';
                                await waitFor(() => heading() === 'Sample vault locked');
                                if (field('title') || resultTitle('Fixture Archive') || panel() || revoked.textContent) throw new Error();
                                const [, blockedAdmission] = await invoke('desktop_vault_status', args);
                                await reject('desktop_list_records', { ...recordArgs, payload: { query: '', offset: 0 } }, 'STALE');
                                await reject('desktop_list_records', { ...args, admission: blockedAdmission, payload: { query: '', offset: 0 } }, 'LOCKED');
                                await reject(generate, { ...recordArgs, payload: generatorOptions }, 'STALE');
                                await reject(generate, { ...args, admission: blockedAdmission, payload: generatorOptions }, 'LOCKED');
                                try {
                                    await invoke('desktop_unlock_sample', { ...args, admission: blockedAdmission });
                                    throw new Error();
                                } catch (error) {
                                    if (error !== 'LOCKED') throw error;
                                }
                                document.title = 'Vault fixture resume';
                                await waitFor(() => window.fixtureResumed);
                                const [, resumedAdmission] = await invoke('desktop_vault_status', args);
                                if (resumedAdmission === blockedAdmission) throw new Error();
                                await invoke('desktop_unlock_sample', { ...args, admission: resumedAdmission });
                                await waitFor(() => heading() === 'Sample vault unlocked');
                                document.title = 'Vault fixture Windows lock';
                                await waitFor(() => heading() === 'Sample vault locked');
                                const [, sessionBlocked] = await invoke('desktop_vault_status', args);
                                try {
                                    await invoke('desktop_unlock_sample', { ...args, admission: sessionBlocked });
                                    throw new Error();
                                } catch (error) {
                                    if (error !== 'LOCKED') throw error;
                                }
                                document.title = 'Vault fixture Windows unlock';
                                await waitFor(() => window.fixtureSessionAvailable);
                                const [, sessionAvailable] = await invoke('desktop_vault_status', args);
                                await invoke('desktop_unlock_sample', { ...args, admission: sessionAvailable });
                                await waitFor(() => heading() === 'Sample vault unlocked');
                                const [, staleAdmission] = await invoke('desktop_vault_status', args);
                                await click('Lock sample vault');
                                await waitFor(() => heading() === 'Sample vault locked');
                                try {
                                    await invoke('desktop_unlock_sample', { ...args, admission: staleAdmission });
                                    throw new Error();
                                } catch (error) {
                                    if (error !== 'STALE') throw error;
                                }
                                document.title = 'Vault fixture backup';
                                const [, backupAdmission] = await invoke('desktop_vault_status', args);
                                await reject('desktop_create_backup', { ...args, admission: backupAdmission, path: 'fixture' }, 'INVALID_REQUEST');
                                const backupStatus = () => document.querySelector('.sample-backup [role=status]')?.textContent;
                                const backupError = () => document.querySelector('.sample-error')?.textContent;
                                document.title = 'Vault fixture step backup picker cancellation';
                                await click('Choose backup folder');
                                await waitFor(() => backupStatus() === 'Backup cancelled.');
                                await waitFor(() => document.activeElement === button('Choose backup folder'));
                                document.title = 'Vault fixture step backup revoked picker';
                                await click('Choose backup folder');
                                await waitFor(() => backupError()?.startsWith('Backup was interrupted.'));
                                document.title = 'Vault fixture step backup unsafe destination';
                                await click('Choose backup folder');
                                await waitFor(() => backupError()?.startsWith('Choose a different local folder.'));
                                document.title = 'Vault fixture step backup publication';
                                await click('Choose backup folder');
                                await waitFor(() => backupStatus()?.startsWith('Encrypted backup created'));
                                if (heading() !== 'Sample vault locked') throw new Error();
                                document.title = 'Vault fixture step unlock after backup';
                                await click('Unlock sample vault');
                                await waitFor(() => heading() === 'Sample vault unlocked');
                                await waitFor(() => resultTitle('Fixture Archive'));
                                document.title = 'Vault fixture restore';
                                resultTitle('Fixture Archive').closest('button').click();
                                await waitFor(() => field('title'));
                                field('title').value = 'Later fixture title';
                                await click('Save sample login');
                                await waitFor(() => resultTitle('Later fixture title'));
                                await click('Lock sample vault');
                                await waitFor(() => heading() === 'Sample vault locked');
                                const restorationStatus = () => document.querySelector('.sample-restore [role=status]')?.textContent;
                                const restoreError = () => document.querySelector('.sample-error')?.textContent;
                                const review = () => document.querySelector('.sample-restore-review');
                                document.title = 'Vault fixture step restore picker cancellation';
                                await click('Choose backup file');
                                await waitFor(() => restorationStatus() === 'Restore cancelled.');
                                await waitFor(() => document.activeElement === button('Choose backup file'));
                                document.title = 'Vault fixture step malformed restore archive';
                                await click('Choose backup file');
                                await waitFor(() => restoreError()?.startsWith('Could not verify this file.'));
                                document.title = 'Vault fixture step cancel verified restore';
                                await click('Choose backup file');
                                await waitFor(() => review()?.querySelectorAll('dd')[2]?.textContent === '1', 35000);
                                await waitFor(() => document.activeElement === review()?.querySelector('h3'));
                                if (button('Unlock sample vault') || button('Choose backup folder')) throw new Error();
                                await click('Cancel restore');
                                await waitFor(() => restorationStatus() === 'Restore cancelled.' && !review());
                                await click('Unlock sample vault');
                                await waitFor(() => resultTitle('Later fixture title'));
                                await click('Lock sample vault');
                                await waitFor(() => heading() === 'Sample vault locked');
                                const [, restoreAdmission] = await invoke('desktop_vault_status', args);
                                document.title = 'Vault fixture step superseded restore';
                                await reject('desktop_preview_restore', { ...args, admission: restoreAdmission, path: 'fixture' }, 'INVALID_REQUEST');
                                const superseded = await invoke('desktop_preview_restore', { ...args, admission: restoreAdmission });
                                if (await invoke('desktop_preview_restore', { ...args, admission: restoreAdmission }) !== 'cancelled') throw new Error();
                                await reject('desktop_confirm_restore', { ...args, admission: restoreAdmission, payload: { token: superseded.token } }, 'RESTORE_EXPIRED');
                                const staged = await invoke('desktop_preview_restore', { ...args, admission: restoreAdmission });
                                if (Object.keys(staged).sort().join() !== 'created_at,credentials,expires_in_ms,token,vault_id') throw new Error();
                                window.fixtureRestoreRevoked = false;
                                document.title = 'Vault fixture Windows lock';
                                await waitFor(() => window.fixtureRestoreRevoked);
                                window.fixtureSessionAvailable = false;
                                document.title = 'Vault fixture Windows unlock';
                                await waitFor(() => window.fixtureSessionAvailable);
                                const [, freshRestore] = await invoke('desktop_vault_status', args);
                                await reject('desktop_confirm_restore', { ...args, admission: freshRestore, payload: { token: staged.token } }, 'RESTORE_EXPIRED');
                                document.title = 'Vault fixture step confirm restore';
                                await click('Choose backup file');
                                await waitFor(() => review() || restoreError()?.startsWith('Restore review expired or was interrupted.'), 35000);
                                // The fixture has a fresh native ticket before the renderer's status poll does.
                                // A stale click must fail closed, and the next explicit click uses the refreshed ticket.
                                if (!review()) {
                                    document.title = 'Vault fixture step retry restore after status refresh';
                                    await click('Choose backup file');
                                }
                                await waitFor(() => review()?.querySelectorAll('dd')[2]?.textContent === '1', 35000);
                                await click('Restore sample vault');
                                await waitFor(() => restorationStatus()?.startsWith('Sample vault restored.'), 35000);
                                if (heading() !== 'Sample vault locked') throw new Error();
                                await click('Unlock sample vault');
                                await waitFor(() => resultTitle('Fixture Archive'));
                                if (resultTitle('Later fixture title')) throw new Error();
                                if (localStorage.length || sessionStorage.length) throw new Error();
                                document.title = 'Vault fixture reload';
                                window.name = args.document;
                                location.reload();
                            } catch {
                                document.title = 'Vault fixture failed';
                            }
                        }, { once: true });
                    "#)
                    .on_document_title_changed(move |window, title| match title.as_str() {
                        "Vault fixture passed" => {
                            observed.store(true, Ordering::Release);
                            window.app_handle().exit(0);
                        }
                        "Vault fixture failed" => window.app_handle().exit(1),
                        "Vault fixture suspend" | "Vault fixture resume" => {
                            use windows_sys::Win32::UI::WindowsAndMessaging::{PBT_APMRESUMEAUTOMATIC, PBT_APMSUSPEND, SendMessageW, WM_POWERBROADCAST};
                            *last_phase.lock().unwrap() = title.clone();
                            let resumed = title == "Vault fixture resume";
                            let event = if resumed { PBT_APMRESUMEAUTOMATIC } else { PBT_APMSUSPEND };
                            // SAFETY: this test is on the creating thread and sends only a benign lifecycle message to its disposable live window.
                            unsafe { SendMessageW(window.hwnd().unwrap().0, WM_POWERBROADCAST, event as usize, 0) };
                            if resumed { window.eval("window.fixtureResumed = true").unwrap(); }
                        }
                        "Vault fixture Windows lock" | "Vault fixture Windows unlock" => {
                            use windows_sys::Win32::{System::{RemoteDesktop::ProcessIdToSessionId, Threading::GetCurrentProcessId}, UI::WindowsAndMessaging::{SendMessageW, WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK}};
                            *last_phase.lock().unwrap() = title.clone();
                            let unlocked = title == "Vault fixture Windows unlock";
                            let event = if unlocked { WTS_SESSION_UNLOCK } else { WTS_SESSION_LOCK };
                            let mut session = 0;
                            // SAFETY: this test queries its own process session and sends one benign message to its live fixture window.
                            unsafe {
                                assert_ne!(ProcessIdToSessionId(GetCurrentProcessId(), &mut session), 0);
                                SendMessageW(window.hwnd().unwrap().0, WM_WTSSESSION_CHANGE, event as usize, session as isize);
                            }
                            if unlocked { window.eval("window.fixtureSessionAvailable = true").unwrap(); }
                            if !unlocked { window.eval("window.fixtureRestoreRevoked = true").unwrap(); }
                        }
                        "Vault fixture create" | "Vault fixture records" | "Vault fixture generator" | "Vault fixture backup" | "Vault fixture restore" | "Vault fixture reload" => *last_phase.lock().unwrap() = title,
                        _ if title.starts_with("Vault fixture step ") => {
                            eprintln!("{title}");
                            *last_phase.lock().unwrap() = title;
                        }
                        _ => (),
                    })
                    .build()?;
                watch(&window);
                Ok(())
            })
            .build(tauri::generate_context!())
            .unwrap();
        let handle = app.handle().clone();
        let (finished, wait) = mpsc::channel();
        let timeout = thread::spawn(move || {
            if wait.recv_timeout(Duration::from_secs(180)).is_err() {
                handle.exit(2);
            }
        });
        let exit = app.run_return(|_, _| {});
        let _ = finished.send(());
        timeout.join().unwrap();
        assert_eq!(exit, 0, "last phase: {}", phase.lock().unwrap());
        assert!(received_ready.load(Ordering::Acquire));
        let target = output.join("Password Manager Backups");
        let mut backups = std::fs::read_dir(target).unwrap();
        let archive = backups.next().unwrap().unwrap().path();
        assert!(backups.next().is_none());
        let bytes = std::fs::read(&archive).unwrap();
        assert!(bytes.starts_with(b"PMBK"));
        for sentinel in [
            b"Fixture Archive".as_slice(),
            b"fixture-reader",
            SAMPLE_PASSPHRASE,
        ] {
            assert!(!bytes.windows(sentinel.len()).any(|chunk| chunk == sentinel));
        }
        let restored =
            ProtectedVaultDirectory::open_or_create(&fixture.path().join("verified-restore"))
                .unwrap();
        let staged = password_manager_vault_core::stage_restore(
            restored.path(),
            &archive,
            SAMPLE_PASSPHRASE,
        )
        .unwrap();
        assert_eq!(staged.summary().credentials, 1);
    }
}
