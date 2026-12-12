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
            FileOpenDialog, IFileOpenDialog, FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM,
            FOS_NOCHANGEDIR, FOS_NODEREFERENCELINKS, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
            SIGDN_FILESYSPATH,
        },
    },
};

pub fn choose_folder(parent: HWND) -> windows::core::Result<Option<PathBuf>> {
    choose_folder_with(parent, |_| Ok(()))
}

fn choose_folder_with<T>(
    parent: HWND,
    configure: impl FnOnce(&IFileOpenDialog) -> windows::core::Result<T>,
) -> windows::core::Result<Option<PathBuf>> {
    // SAFETY: called on the window thread. These COM objects stay in this apartment,
    // and a successful initialization is balanced after the dialog has been dropped.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let options = dialog.GetOptions()?;
        dialog.SetOptions(
            options
                | FOS_PICKFOLDERS
                | FOS_FORCEFILESYSTEM
                | FOS_PATHMUSTEXIST
                | FOS_NODEREFERENCELINKS
                | FOS_DONTADDTORECENT
                | FOS_NOCHANGEDIR,
        )?;
        dialog.SetTitle(w!("Choose a folder for the encrypted sample backup"))?;
        let _configuration = configure(&dialog)?;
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
) -> windows::core::Result<Option<PathBuf>> {
    use std::cell::RefCell;
    use windows::{
        core::HSTRING,
        Win32::{
            Foundation::E_FAIL,
            UI::Shell::{IShellItem, SHCreateItemFromParsingName},
        },
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};

    thread_local! {
        static DIALOG: RefCell<Option<IFileOpenDialog>> = const { RefCell::new(None) };
    }

    struct FixtureTimer(usize);

    impl Drop for FixtureTimer {
        fn drop(&mut self) {
            // SAFETY: this fixture owns the thread timer and runs on its creating thread.
            unsafe { KillTimer(std::ptr::null_mut(), self.0) };
            DIALOG.with_borrow_mut(|dialog| {
                dialog.take();
            });
        }
    }

    unsafe extern "system" fn cancel(
        _window: windows_sys::Win32::Foundation::HWND,
        _message: u32,
        id: usize,
        _time: u32,
    ) {
        // SAFETY: the test timer fires on the apartment that owns this specific dialog.
        unsafe { KillTimer(std::ptr::null_mut(), id) };
        let dialog = DIALOG.with_borrow_mut(Option::take);
        if let Some(dialog) = dialog {
            let _ = unsafe { dialog.Close(HRESULT::from_win32(ERROR_CANCELLED.0)) };
        }
    }

    choose_folder_with(parent, |dialog| {
        // SAFETY: the picker initialized COM on this thread and folder is a disposable fixture.
        unsafe {
            let path = HSTRING::from(folder.as_os_str());
            let item: IShellItem = SHCreateItemFromParsingName(&path, None)?;
            dialog.SetFolder(&item)?;
            let id = SetTimer(std::ptr::null_mut(), 0, 300, Some(cancel));
            if id == 0 {
                return Err(windows::core::Error::from_hresult(E_FAIL));
            }
            DIALOG.with_borrow_mut(|slot| *slot = Some(dialog.clone()));
            Ok(FixtureTimer(id))
        }
    })
}
