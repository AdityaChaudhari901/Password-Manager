import { useCallback, useEffect, useRef, useState } from 'react';
import './preview.css';

declare global {
  interface Window {
    __TAURI__?: {
      core: {
        invoke(command: string, args: Record<string, string>): Promise<unknown>;
      };
    };
    __PM_VAULT_DOCUMENT__?: string;
  }
}

type View = 'checking' | 'new' | 'locked' | 'unlocked' | 'unavailable';
type Action =
  | 'desktop_create_sample'
  | 'desktop_unlock_sample'
  | 'desktop_lock';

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

async function invoke(
  command: 'desktop_vault_status' | Action,
  admission?: string,
) {
  const bridge = window.__TAURI__?.core;
  const document = window.__PM_VAULT_DOCUMENT__;
  if (!bridge || !document)
    throw new Error('Desktop command bridge unavailable');
  return bridge.invoke(
    command,
    admission === undefined ? { document } : { document, admission },
  );
}

export function SampleVault() {
  const [view, setView] = useState<View>('checking');
  const [working, setWorking] = useState(false);
  const [error, setError] = useState('');
  const heading = useRef<HTMLHeadingElement>(null);
  const busy = useRef(false);
  const request = useRef(0);
  const admission = useRef<string | undefined>(undefined);

  const refresh = useCallback(async () => {
    const version = ++request.current;
    try {
      const result = await invoke('desktop_vault_status');
      if (request.current === version) {
        if (
          Array.isArray(result) &&
          typeof result[1] === 'string' &&
          (result[0] === 'new' ||
            result[0] === 'locked' ||
            result[0] === 'unlocked')
        ) {
          admission.current = result[1];
          setView(result[0]);
        } else {
          admission.current = undefined;
          setView('unavailable');
        }
      }
    } catch {
      if (request.current === version) {
        admission.current = undefined;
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
    if (view !== 'checking') heading.current?.focus();
  }, [view]);

  async function run(action: Action) {
    if (busy.current) return;
    busy.current = true;
    request.current += 1;
    setWorking(true);
    setError('');
    try {
      await invoke(
        action,
        action === 'desktop_unlock_sample' ? admission.current : undefined,
      );
    } catch (failure) {
      setError(
        failure === 'LOCKED' || failure === 'STALE'
          ? 'The unlock was interrupted. Once your Windows session is available, try again.'
          : 'The vault action could not finish. Try again in a moment.',
      );
    } finally {
      await refresh();
      busy.current = false;
      setWorking(false);
    }
  }

  const screen = screens[view];
  const action =
    view === 'checking' || view === 'unavailable' ? undefined : actions[view];
  return (
    <main className="preview">
      <header className="preview-bar">
        <strong>Password Manager</strong>
        <span>Synthetic testing only</span>
      </header>
      <section className="preview-intro" aria-busy={working}>
        <h1 ref={heading} tabIndex={-1}>
          {screen.title}
        </h1>
        <p>{screen.detail}</p>
        {action && (
          <button
            className="preview-primary"
            type="button"
            disabled={working}
            onClick={() => void run(action.command)}
          >
            {working ? action.pending : action.label}
          </button>
        )}
      </section>
      {error && (
        <p className="preview-intro sample-error" role="alert">
          {error}
        </p>
      )}
    </main>
  );
}
