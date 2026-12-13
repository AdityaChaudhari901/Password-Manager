import { useCallback, useEffect, useRef, useState } from 'react';
import {
  invokeDesktop,
  type RestoreAction,
  type VaultAction,
} from './desktop-ipc';
import { SampleGenerator } from './sample-generator';
import { SampleRecords } from './sample-records';
import {
  isRestorePreview,
  type RestorePreview,
  SampleRestore,
} from './sample-restore';
import {
  type DesktopSettings,
  defaultSettings,
  isDesktopSettings,
  type LoadedSettings,
  SampleSettings,
} from './sample-settings';
import './preview.css';

type View = 'checking' | 'new' | 'locked' | 'unlocked' | 'unavailable';

const screens = {
  checking: {
    title: 'Checking local storage',
    detail: 'Looking for the sample vault on this device.',
  },
  new: {
    title: 'Create a sample vault',
    detail:
      'Try an encrypted vault that stays on this device. This development build uses a public sample passphrase. Use sample data only.',
  },
  locked: {
    title: 'Sample vault locked',
    detail: 'Unlock the vault using the built-in sample passphrase.',
  },
  unlocked: {
    title: 'Sample vault unlocked',
    detail: 'The encrypted sample vault is open. Lock it when you’re finished.',
  },
  unavailable: {
    title: 'Sample vault unavailable',
    detail:
      'Check that you opened the bundled Windows development app. If it’s already open, close it and try again.',
  },
} satisfies Record<View, { title: string; detail: string }>;

const actions = {
  new: {
    command: 'desktop_create_sample',
    label: 'Create sample vault',
    pending: 'Creating vault…',
  },
  locked: {
    command: 'desktop_unlock_sample',
    label: 'Unlock sample vault',
    pending: 'Unlocking vault…',
  },
  unlocked: {
    command: 'desktop_lock',
    label: 'Lock sample vault',
    pending: 'Locking vault…',
  },
} as const;

export function SampleVault() {
  const [view, setView] = useState<View>('checking');
  const [pending, setPending] = useState<VaultAction | RestoreAction>();
  const [error, setError] = useState('');
  const [backupStatus, setBackupStatus] = useState('');
  const [restoreStatus, setRestoreStatus] = useState('');
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settings, setSettings] = useState<LoadedSettings>();
  const [restore, setRestore] = useState<{
    admission: string;
    preview: RestorePreview;
  }>();
  const heading = useRef<HTMLHeadingElement>(null);
  const settingsButton = useRef<HTMLButtonElement>(null);
  const returnToSettings = useRef(false);
  const backupButton = useRef<HTMLButtonElement>(null);
  const restoreBackupFocus = useRef(false);
  const restorePicker = useRef<HTMLButtonElement>(null);
  const restoreReview = useRef<HTMLHeadingElement>(null);
  const restoreActionFocus = useRef(false);
  const reviewWasVisible = useRef(false);
  const busy = useRef(false);
  const request = useRef(0);
  const admission = useRef<string | undefined>(undefined);
  const [recordTicket, setRecordTicket] = useState<string>();
  const working = pending !== undefined;
  const available = view !== 'checking' && view !== 'unavailable';
  const canEditSettings = view === 'new' || view === 'locked';
  const showSettings = canEditSettings && settingsOpen;

  const refresh = useCallback(async () => {
    const version = ++request.current;
    try {
      const result = await invokeDesktop('desktop_vault_status');
      if (request.current === version) {
        if (
          Array.isArray(result) &&
          typeof result[1] === 'string' &&
          (result[0] === 'new' ||
            result[0] === 'locked' ||
            result[0] === 'unlocked')
        ) {
          admission.current = result[1];
          setRestore((current) =>
            (result[0] === 'locked' || result[0] === 'new') &&
            current?.admission === result[1]
              ? current
              : undefined,
          );
          setRecordTicket(result[0] === 'unlocked' ? result[1] : undefined);
          if (result[0] === 'unlocked') setSettingsOpen(false);
          setView(result[0]);
        } else {
          admission.current = undefined;
          setRestore(undefined);
          setRecordTicket(undefined);
          setSettingsOpen(false);
          setView('unavailable');
        }
      }
    } catch {
      if (request.current === version) {
        admission.current = undefined;
        setRestore(undefined);
        setRecordTicket(undefined);
        setSettingsOpen(false);
        setView('unavailable');
      }
    }
  }, []);

  useEffect(() => {
    void refresh();
    const timer = window.setInterval(() => {
      if (!busy.current) void refresh();
    }, 750);
    return () => {
      window.clearInterval(timer);
      request.current += 1;
    };
  }, [refresh]);

  useEffect(() => {
    if (!available) return;
    let current = true;
    void invokeDesktop('desktop_get_settings')
      .then((values) => {
        if (!isDesktopSettings(values)) throw new Error('Invalid settings');
        if (current) setSettings({ values });
      })
      .catch(() => {
        if (current) {
          setSettings({
            values: defaultSettings,
            warning:
              'Saved settings could not be read. Default settings are shown.',
          });
        }
      });
    return () => {
      current = false;
    };
  }, [available]);

  useEffect(() => {
    document.documentElement.dataset.theme = settings?.values.theme ?? 'system';
  }, [settings]);

  useEffect(() => {
    if (showSettings || view === 'checking') return;
    if (returnToSettings.current && settingsButton.current) {
      returnToSettings.current = false;
      settingsButton.current.focus();
    } else {
      heading.current?.focus();
    }
  }, [showSettings, view]);

  useEffect(() => {
    if (!working && restoreBackupFocus.current) {
      restoreBackupFocus.current = false;
      backupButton.current?.focus();
    }
  }, [working]);

  useEffect(() => {
    if (working) return;
    const reviewEnded = reviewWasVisible.current && !restore;
    reviewWasVisible.current = !!restore;
    if (restoreActionFocus.current || reviewEnded) {
      (restoreReview.current ?? restorePicker.current)?.focus();
    }
    restoreActionFocus.current = false;
    if (reviewEnded && restorePicker.current && !restoreStatus && !error) {
      setRestoreStatus('Restore review ended. Choose the backup again.');
    }
  }, [error, restore, restoreStatus, working]);

  useEffect(() => {
    if (!restore) return;
    const timer = window.setTimeout(() => {
      setRestore(undefined);
      setRestoreStatus('Restore review expired. Choose the backup again.');
    }, restore.preview.expires_in_ms);
    return () => window.clearTimeout(timer);
  }, [restore]);

  const recordsRevoked = useCallback(() => {
    setRecordTicket(undefined);
    setView('locked');
    void refresh();
  }, [refresh]);

  const recordSavedAfterLock = useCallback(() => {
    setError('The sample login was saved before the vault locked.');
  }, []);

  async function saveSettings(values: DesktopSettings) {
    await invokeDesktop('desktop_save_settings', {
      admission: admission.current,
      payload: values,
    });
    setSettings({ values });
  }

  async function run(action: VaultAction) {
    if (busy.current || restore) return;
    busy.current = true;
    request.current += 1;
    const backingUp = action === 'desktop_create_backup';
    setPending(action);
    setError('');
    setBackupStatus('');
    setRestoreStatus('');
    try {
      const result = await invokeDesktop(
        action,
        action === 'desktop_unlock_sample' || backingUp
          ? { admission: admission.current }
          : {},
      );
      if (backingUp) {
        if (result === 'created')
          setBackupStatus(
            'Encrypted backup created in the Password Manager Backups subfolder.',
          );
        else if (result === 'cancelled') setBackupStatus('Backup cancelled.');
        else setError('The backup could not finish. Try again.');
      }
    } catch (failure) {
      const interrupted =
        failure === 'LOCKED' ||
        failure === 'STALE' ||
        failure === 'BACKUP_LOCK_REQUIRED';
      if (backingUp) {
        setError(
          interrupted
            ? 'Backup was interrupted. Keep the sample vault locked and try again.'
            : failure === 'INVALID_DESTINATION'
              ? 'Choose a different local folder. This destination could not be secured.'
              : 'The backup could not finish. Try a different local folder.',
        );
      } else {
        setError(
          interrupted
            ? 'The unlock was interrupted. Once your Windows session is available, try again.'
            : 'The vault action could not finish. Try again in a moment.',
        );
      }
    } finally {
      await refresh();
      busy.current = false;
      restoreBackupFocus.current = backingUp;
      setPending(undefined);
    }
  }

  async function runRestore(action: RestoreAction) {
    const ticket = admission.current;
    if (busy.current || !ticket) return;
    const reviewing = action === 'desktop_preview_restore';
    if (!reviewing && restore?.admission !== ticket) return;
    busy.current = true;
    request.current += 1;
    setPending(action);
    setError('');
    setBackupStatus('');
    setRestoreStatus('');
    try {
      const result = await invokeDesktop(action, {
        admission: ticket,
        ...(reviewing ? {} : { payload: { token: restore?.preview.token } }),
      });
      if (reviewing && isRestorePreview(result)) {
        setRestore({ admission: ticket, preview: result });
      } else if (result === 'restored') {
        setRestoreStatus(
          'Sample vault restored. Unlock it to view the restored logins.',
        );
      } else if (result === 'cancelled') {
        setRestoreStatus('Restore cancelled.');
      } else {
        setError('The restore could not finish. Try again.');
      }
    } catch (failure) {
      if (
        failure === 'RESTORE_EXPIRED' ||
        failure === 'STALE' ||
        failure === 'LOCKED'
      ) {
        setError(
          'Restore review expired or was interrupted. Choose the backup again.',
        );
      } else if (reviewing) {
        setError(
          view === 'new'
            ? 'Could not verify this file. Choose an encrypted .pmbk sample backup.'
            : 'Could not verify this file. Choose an encrypted .pmbk backup from this sample vault.',
        );
      } else {
        setError(
          view === 'new'
            ? 'The restore could not finish. Choose a sample backup to try again.'
            : 'The restore could not finish. The sample vault is locked.',
        );
      }
    } finally {
      if (!reviewing) setRestore(undefined);
      await refresh();
      busy.current = false;
      restoreActionFocus.current = true;
      setPending(undefined);
    }
  }

  const screen = screens[view];
  const action =
    view === 'checking' || view === 'unavailable' ? undefined : actions[view];
  return (
    <main className="preview">
      <header className="preview-bar">
        <strong>Password Manager</strong>
        <div className="sample-vault-header-actions">
          <span>Synthetic testing only</span>
          {canEditSettings && !showSettings && (
            <button
              ref={settingsButton}
              type="button"
              disabled={working || !!restore}
              onClick={() => {
                setError('');
                setSettingsOpen(true);
              }}
            >
              Settings
            </button>
          )}
        </div>
      </header>
      {showSettings && (
        <SampleSettings
          settings={settings}
          onBack={() => {
            returnToSettings.current = true;
            setError('');
            setSettingsOpen(false);
          }}
          onSave={saveSettings}
        />
      )}
      <section
        className={view === 'unlocked' ? 'preview-content' : 'preview-intro'}
        aria-busy={working}
        hidden={showSettings}
      >
        <h1 ref={heading} tabIndex={-1}>
          {screen.title}
        </h1>
        <p>{screen.detail}</p>
        {action && (
          <button
            className="preview-primary"
            type="button"
            disabled={working || !!restore}
            onClick={() => void run(action.command)}
          >
            {pending === action.command ? action.pending : action.label}
          </button>
        )}
        {view === 'locked' && (
          <section
            className="sample-backup"
            aria-labelledby="sample-backup-heading"
          >
            <h2 id="sample-backup-heading">Encrypted backup</h2>
            <p>
              Choose a local folder you keep offline. The app creates a
              protected Password Manager Backups subfolder.
            </p>
            <button
              ref={backupButton}
              type="button"
              disabled={working || !!restore}
              onClick={() => void run('desktop_create_backup')}
            >
              {pending === 'desktop_create_backup'
                ? 'Backing up…'
                : 'Choose backup folder'}
            </button>
            <p className="sample-backup-status" role="status">
              {backupStatus}
            </p>
          </section>
        )}
        {(view === 'locked' || view === 'new') && (
          <SampleRestore
            replacing={view === 'locked'}
            preview={restore?.preview}
            pending={
              pending === 'desktop_preview_restore' ? pending : undefined
            }
            working={working}
            status={restoreStatus}
            picker={restorePicker}
            reviewHeading={restoreReview}
            onAction={(action) => void runRestore(action)}
          />
        )}
        {view === 'unlocked' && recordTicket && !working && (
          <div key={recordTicket}>
            <SampleRecords
              admission={recordTicket}
              onRevoked={recordsRevoked}
              onSavedAfterLock={recordSavedAfterLock}
            />
            <SampleGenerator
              admission={recordTicket}
              onRevoked={recordsRevoked}
            />
          </div>
        )}
      </section>
      {error && !showSettings && (
        <p className="preview-intro sample-error" role="alert">
          {error}
        </p>
      )}
    </main>
  );
}
