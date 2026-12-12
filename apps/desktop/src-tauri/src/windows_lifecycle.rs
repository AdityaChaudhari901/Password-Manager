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
