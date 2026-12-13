use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};

use windows::{
    core::{w, HRESULT, PWSTR},
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
        UI::Shell::{
            FileOpenDialog, IFileOpenDialog, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST,
            FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_NODEREFERENCELINKS, FOS_PATHMUSTEXIST,
            FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
        },
    },
};

#[derive(Clone, Copy)]
pub enum ArchivePicker {
    BackupFolder,
    RestoreFile,
}

pub fn choose_archive(parent: HWND, kind: ArchivePicker) -> windows::core::Result<Option<PathBuf>> {
    choose_archive_with(parent, kind, |_| Ok(()))
}

fn choose_archive_with(
    parent: HWND,
    kind: ArchivePicker,
    configure: impl FnOnce(&IFileOpenDialog) -> windows::core::Result<()>,
) -> windows::core::Result<Option<PathBuf>> {
    // SAFETY: called on the window thread. These COM objects stay in this apartment,
    // and a successful initialization is balanced after the dialog has been dropped.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()?;
        let mode = match kind {
            ArchivePicker::BackupFolder => FOS_PICKFOLDERS,
            ArchivePicker::RestoreFile => FOS_FILEMUSTEXIST,
        };
        dialog.SetOptions(
            options
                | mode
                | FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST
                | FOS_NODEREFERENCELINKS
                | FOS_DONTADDTORECENT
                | FOS_NOCHANGEDIR,
        )?;
        match kind {
            ArchivePicker::BackupFolder => {
                dialog.SetTitle(w!("Choose a folder for the encrypted sample backup"))?
            }
            ArchivePicker::RestoreFile => {
                dialog.SetTitle(w!("Choose an encrypted sample backup (.pmbk)"))?;
            }
        }
        configure(&dialog)?;
        if let Err(error) = dialog.Show(Some(parent)) {
            return if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                Ok(None)
            } else {
                Err(error)
            };
        }
        let path = ShellPath(dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?);
        if path.0.is_null() {
            return Err(windows::core::Error::from_hresult(
                windows::Win32::Foundation::E_FAIL,
            ));
        }
        Ok(Some(PathBuf::from(OsString::from_wide(path.0.as_wide()))))
    }
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: this guard is constructed only after successful CoInitializeEx on this thread.
        unsafe { CoUninitialize() };
    }
}

struct ShellPath(PWSTR);

impl Drop for ShellPath {
    fn drop(&mut self) {
        // SAFETY: IShellItem::GetDisplayName transferred this task-memory allocation.
        unsafe { CoTaskMemFree(Some(self.0 .0.cast())) };
    }
}

#[cfg(all(test, feature = "custom-protocol"))]
pub fn cancel_fixture_dialog(
    parent: HWND,
    folder: &std::path::Path,
    kind: ArchivePicker,
) -> windows::core::Result<Option<PathBuf>> {
    use std::{
        sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        },
        thread,
        time::{Duration, Instant},
    };
    use windows::{
        core::HSTRING,
        Win32::{
            Foundation::E_FAIL,
            UI::Shell::{IShellItem, SHCreateItemFromParsingName},
        },
    };
    use windows_sys::Win32::{
        Foundation::{HWND as RawWindow, LPARAM},
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::{
            EnumThreadWindows, GetWindow, GetWindowTextW, IsWindowVisible, PostMessageW, GW_OWNER,
            WM_CLOSE,
        },
    };

    struct FixtureWindow {
        owner: usize,
        title: &'static str,
        cancelled: bool,
    }

    unsafe extern "system" fn cancel(window: RawWindow, context: LPARAM) -> i32 {
        // SAFETY: EnumThreadWindows invokes this callback synchronously with this fixture context.
        let fixture = unsafe { &mut *(context as *mut FixtureWindow) };
        let mut title = [0u16; 96];
        // SAFETY: window belongs to the fixture event thread being enumerated, and title is writable.
        unsafe {
            if GetWindow(window, GW_OWNER) as usize != fixture.owner || IsWindowVisible(window) == 0
            {
                return 1;
            }
            let count = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32) as usize;
            if !title[..count]
                .iter()
                .copied()
                .eq(fixture.title.encode_utf16())
            {
                return 1;
            }
            fixture.cancelled = PostMessageW(window, WM_CLOSE, 0, 0) != 0;
        }
        i32::from(!fixture.cancelled)
    }

    // SAFETY: this call queries the fixture event thread's own identifier.
    let apartment = unsafe { GetCurrentThreadId() };
    let owner = parent.0 as usize;
    let title = match kind {
        ArchivePicker::BackupFolder => "Choose a folder for the encrypted sample backup",
        ArchivePicker::RestoreFile => "Choose an encrypted sample backup (.pmbk)",
    };
    let closed = Arc::new(AtomicBool::new(false));
    let finished = Arc::clone(&closed);
    let helper = thread::spawn(move || {
        let mut fixture = FixtureWindow {
            owner,
            title,
            cancelled: false,
        };
        let end = Instant::now() + Duration::from_secs(15);
        while !finished.load(Ordering::Acquire) && Instant::now() < end {
            // SAFETY: the context lives until this synchronous enumeration returns.
            unsafe {
                EnumThreadWindows(
                    apartment,
                    Some(cancel),
                    &mut fixture as *mut FixtureWindow as LPARAM,
                )
            };
            if fixture.cancelled {
                return true;
            }
            thread::sleep(Duration::from_millis(100));
        }
        false
    });
    let result = choose_archive_with(parent, kind, |dialog| {
        // SAFETY: the picker initialized COM on this thread and folder is a disposable fixture.
        unsafe {
            let path = HSTRING::from(folder.as_os_str());
            let item: IShellItem = SHCreateItemFromParsingName(&path, None)?;
            dialog.SetFolder(&item)
        }
    });
    closed.store(true, Ordering::Release);
    if !helper.join().unwrap_or(false) && matches!(result, Ok(None)) {
        return Err(windows::core::Error::from_hresult(E_FAIL));
    }
    result
}
