use std::sync::Arc;

use password_manager_vault_core::{PrimaryVault, SystemEvent};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::{
        Power::{
            RegisterSuspendResumeNotification, UnregisterSuspendResumeNotification, HPOWERNOTIFY,
        },
        RemoteDesktop::{
            ProcessIdToSessionId, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
            NOTIFY_FOR_THIS_SESSION,
        },
        Threading::GetCurrentProcessId,
    },
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            DEVICE_NOTIFY_WINDOW_HANDLE, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMECRITICAL,
            PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, WM_NCDESTROY, WM_POWERBROADCAST,
            WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
        },
    },
};

const SUBCLASS_ID: usize = 1;

struct Receiver {
    owner: Arc<PrimaryVault>,
    power: HPOWERNOTIFY,
    session: u32,
}

/// Called on the thread that created the live main window, between creation and event dispatch.
pub unsafe fn register(window: HWND, owner: Arc<PrimaryVault>) -> bool {
    let mut session = 0;
    // SAFETY: the process ID is current, the output is live and HWND belongs to this thread.
    if unsafe {
        ProcessIdToSessionId(GetCurrentProcessId(), &mut session) == 0
            || WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) == 0
    } {
        return false;
    }
    // SAFETY: the recipient is the live window and the flags request window notifications.
    let power = unsafe { RegisterSuspendResumeNotification(window, DEVICE_NOTIFY_WINDOW_HANDLE) };
    if power == 0 {
        // SAFETY: WTS subscription succeeded on this same window.
        unsafe { WTSUnRegisterSessionNotification(window) };
        return false;
    }
    let receiver = Box::into_raw(Box::new(Receiver {
        owner,
        power,
        session,
    }));
    // SAFETY: the callback takes ownership of the box on WM_NCDESTROY if installation succeeds.
    if unsafe { SetWindowSubclass(window, Some(receive), SUBCLASS_ID, receiver as usize) } == 0 {
        // SAFETY: installation failed, so no callback can access the box or subscriptions.
        unsafe {
            drop(Box::from_raw(receiver));
            UnregisterSuspendResumeNotification(power);
            WTSUnRegisterSessionNotification(window);
        }
        return false;
    }
    true
}

unsafe extern "system" fn receive(
    window: HWND,
    message: u32,
    parameter: WPARAM,
    value: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    let receiver = data as *mut Receiver;
    // SAFETY: the installed callback owns this box on the originating window thread until destroy.
    unsafe {
        if message == WM_NCDESTROY {
            let receiver = Box::from_raw(receiver);
            RemoveWindowSubclass(window, Some(receive), id);
            UnregisterSuspendResumeNotification(receiver.power);
            WTSUnRegisterSessionNotification(window);
            receiver.owner.lock();
            return DefSubclassProc(window, message, parameter, value);
        } else if let Some(event) = system_event(message, parameter, value, (*receiver).session) {
            (*receiver).owner.system_event(event);
            if message == WM_POWERBROADCAST {
                DefSubclassProc(window, message, parameter, value);
                return 1;
            }
        }
        DefSubclassProc(window, message, parameter, value)
    }
}

fn system_event(
    message: u32,
    parameter: WPARAM,
    value: LPARAM,
    session: u32,
) -> Option<SystemEvent> {
    if message == WM_WTSSESSION_CHANGE && value == session as LPARAM {
        return match parameter as u32 {
            WTS_SESSION_LOCK => Some(SystemEvent::SessionLocked),
            WTS_SESSION_UNLOCK => Some(SystemEvent::SessionUnlocked),
            _ => None,
        };
    }
    if message == WM_POWERBROADCAST {
        return match parameter as u32 {
            PBT_APMSUSPEND => Some(SystemEvent::Suspend),
            PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND | PBT_APMRESUMECRITICAL => {
                Some(SystemEvent::Resume)
            }
            _ => None,
        };
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_window_retires_pending_status_across_lock_resume_and_destroy() {
        use password_manager_vault_core::{
            PrimaryVaultStatus, ProtectedVaultDirectory, SessionError,
        };
        use std::ptr::{null, null_mut};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SendMessageW, WS_POPUP,
        };

        struct TestWindow(HWND);
        impl Drop for TestWindow {
            fn drop(&mut self) {
                // SAFETY: this test owns the hidden window on its creating thread.
                unsafe { DestroyWindow(self.0) };
            }
        }

        let temp = tempfile::tempdir().unwrap();
        let root = ProtectedVaultDirectory::open_or_create(&temp.path().join("fixture")).unwrap();
        let owner = Arc::new(PrimaryVault::open(root).unwrap());
        let sample = b"public lifecycle status fixture";
        owner.create(sample).unwrap();
        let mut session = 0;
        // SAFETY: the session output is writable and STATIC is a predefined window class.
        let window = unsafe {
            assert_ne!(ProcessIdToSessionId(GetCurrentProcessId(), &mut session), 0);
            let hwnd = CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!hwnd.is_null(), "{}", std::io::Error::last_os_error());
            let window = TestWindow(hwnd);
            assert!(register(hwnd, Arc::clone(&owner)));
            window
        };
        let notify = |message, parameter: u32, id: u32| {
            // SAFETY: synchronous delivery targets only this test's live window.
            unsafe { SendMessageW(window.0, message, parameter as WPARAM, id as LPARAM) };
        };
        owner.unlock(sample, owner.admission()).unwrap();
        let pending = owner.admission();
        notify(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK, session ^ 1);
        assert_eq!(owner.with_active_admission(pending, || true), Some(true));

        notify(WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK, session);
        assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
        notify(WM_POWERBROADCAST, PBT_APMSUSPEND, 0);
        notify(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC, 0);
        assert!(matches!(
            owner.unlock(sample, owner.admission()),
            Err(SessionError::Locked)
        ));
        notify(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK, session);
        assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
        owner.unlock(sample, owner.admission()).unwrap();
        assert_eq!(owner.with_active_admission(pending, || true), None);

        let resumed = owner.admission();
        assert_eq!(owner.with_active_admission(resumed, || true), Some(true));
        notify(WM_POWERBROADCAST, PBT_APMSUSPEND, 0);
        assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
        assert!(matches!(
            owner.unlock(sample, owner.admission()),
            Err(SessionError::Locked)
        ));
        notify(WM_POWERBROADCAST, PBT_APMRESUMESUSPEND, 0);
        assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
        owner.unlock(sample, owner.admission()).unwrap();
        assert_eq!(owner.with_active_admission(resumed, || true), None);

        let before_close = owner.admission();
        assert_eq!(
            owner.with_active_admission(before_close, || true),
            Some(true)
        );
        drop(window);
        assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
        assert_eq!(owner.with_active_admission(before_close, || true), None);
    }

    #[test]
    fn maps_power_and_current_session_messages() {
        let lock = WTS_SESSION_LOCK as WPARAM;
        assert_eq!(system_event(WM_WTSSESSION_CHANGE, lock, 3, 2), None);
        assert_eq!(
            system_event(WM_WTSSESSION_CHANGE, lock, 2, 2),
            Some(SystemEvent::SessionLocked)
        );
        assert_eq!(
            system_event(WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK as WPARAM, 2, 2),
            Some(SystemEvent::SessionUnlocked)
        );
        assert_eq!(
            system_event(WM_POWERBROADCAST, PBT_APMSUSPEND as WPARAM, 0, 2),
            Some(SystemEvent::Suspend)
        );
        assert_eq!(
            system_event(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC as WPARAM, 0, 2),
            Some(SystemEvent::Resume)
        );
    }
}
