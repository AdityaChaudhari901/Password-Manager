import {
  type FormEvent,
  useCallback,
  useEffect,
  useRef,
  useState,
} from 'react';
import { invokeDesktop } from './desktop-ipc';
import './sample-records.css';

type RecordSummary = {
  id: string;
  title: string;
  username: string;
  favorite: boolean;
  revision: string;
};
type RecordDetails = { record: RecordSummary; origins: string[] };
type RecordPage = { records: RecordSummary[]; has_more: boolean };
type Editor = 'new' | RecordDetails;

const pageSize = 25;

export function SampleRecords({
  admission,
  onRevoked,
  onSavedAfterLock,
}: {
  admission: string;
  onRevoked: () => void;
  onSavedAfterLock: () => void;
}) {
  const [location, setLocation] = useState({ query: '', offset: 0 });
  const [page, setPage] = useState<RecordPage>();
  const [loading, setLoading] = useState(true);
  const [editor, setEditor] = useState<Editor>();
  const [working, setWorking] = useState(false);
  const [error, setError] = useState('');
  const active = useRef(false);
  const search = useRef<HTMLInputElement>(null);
  const editHeading = useRef<HTMLHeadingElement>(null);
  const editTrigger = useRef<HTMLButtonElement>(null);
  const restoreFocus = useRef(false);

  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);

  const showError = useCallback(
    (failure: unknown) => {
      if (failure === 'SAVED_THEN_LOCKED') onSavedAfterLock();
      if (!active.current) return;
      if (
        failure === 'STALE' ||
        failure === 'LOCKED' ||
        failure === 'DENIED' ||
        failure === 'SAVED_THEN_LOCKED'
      ) {
        onRevoked();
        return;
      }
      if (failure === 'CONFLICT')
        setError(
          'This login changed. Cancel and open it again to edit the latest version.',
        );
      else if (failure === 'INVALID_ORIGIN')
        setError(
          'Enter up to 16 HTTPS test origins, one per line. Use an origin such as https://mail.fixture.test.',
        );
      else if (failure === 'INVALID_REQUEST')
        setError('Check the field lengths and enter a title.');
      else if (failure === 'MISSING_RECORD')
        setError(
          'This sample login is no longer available. Search again to refresh the list.',
        );
      else setError('The vault could not finish the request. Try again.');
    },
    [onRevoked, onSavedAfterLock],
  );

  useEffect(() => {
    let current = true;
    setLoading(true);
    setPage(undefined);
    void invokeDesktop<RecordPage>('desktop_list_records', {
      admission,
      payload: location,
    })
      .then((result) => {
        if (current) setPage(result);
      })
      .catch((failure: unknown) => {
        if (current) showError(failure);
      })
      .finally(() => {
        if (current) setLoading(false);
      });
    return () => {
      current = false;
    };
  }, [admission, location, showError]);

  useEffect(() => {
    if (editor) editHeading.current?.focus();
  }, [editor]);

  useEffect(() => {
    if (editor || working || loading || !restoreFocus.current) return;
    restoreFocus.current = false;
    if (editTrigger.current?.isConnected) editTrigger.current.focus();
    else search.current?.focus();
  }, [editor, working, loading]);

  async function openRecord(id: string, trigger: HTMLButtonElement) {
    editTrigger.current = trigger;
    setWorking(true);
    setError('');
    try {
      const result = await invokeDesktop<RecordDetails>('desktop_get_record', {
        admission,
        payload: { id },
      });
      if (active.current) setEditor(result);
    } catch (failure) {
      showError(failure);
    } finally {
      if (active.current) setWorking(false);
    }
  }

  function changePage(query: string, offset: number) {
    setError('');
    setLocation({ query, offset });
  }

  function closeEditor() {
    restoreFocus.current = true;
    setEditor(undefined);
    setError('');
  }

  async function save(event: FormEvent<HTMLFormElement>, draft: Editor) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const origins = String(form.get('origins') ?? '')
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter(Boolean);
    if (origins.length > 16) {
      showError('INVALID_ORIGIN');
      return;
    }
    setWorking(true);
    setError('');
    try {
      await invokeDesktop('desktop_save_record', {
        admission,
        payload: {
          title: String(form.get('title') ?? ''),
          username: String(form.get('username') ?? ''),
          favorite: form.has('favorite'),
          origins,
          ...(draft === 'new'
            ? {}
            : { id: draft.record.id, revision: draft.record.revision }),
        },
      });
      if (active.current) {
        closeEditor();
        changePage(location.query, 0);
      } else onSavedAfterLock();
    } catch (failure) {
      showError(failure);
    } finally {
      if (active.current) setWorking(false);
    }
  }

  const existing = editor && editor !== 'new' ? editor : undefined;
  return (
    <div className="sample-records">
      <div className="sample-records-toolbar">
        <h2>Sample logins</h2>
        <button
          type="button"
          disabled={working || loading || !!editor}
          onClick={(event) => {
            editTrigger.current = event.currentTarget;
            setError('');
            setEditor('new');
          }}
        >
          Add sample login
        </button>
      </div>
      {error && <p role="alert">{error}</p>}
      <div className="preview-vault">
        <section
          className="preview-list"
          aria-label="Login results"
          aria-busy={loading}
        >
          <form
            onSubmit={(event) => {
              event.preventDefault();
              changePage(search.current?.value ?? '', 0);
            }}
          >
            <label htmlFor="sample-search">Search by title or username</label>
            <div className="sample-records-actions">
              <input
                ref={search}
                id="sample-search"
                type="search"
                maxLength={256}
                disabled={working || !!editor}
                autoComplete="off"
              />
              <button type="submit" disabled={working || loading || !!editor}>
                Search
              </button>
            </div>
          </form>
          <p className="preview-count" role="status">
            {loading
              ? 'Searching…'
              : page?.records.length === 0
                ? 'No sample logins found.'
                : page
                  ? `Showing ${location.offset + 1}–${location.offset + page.records.length}`
                  : 'Results unavailable.'}
          </p>
          <ul>
            {page?.records.map((record) => (
              <li key={record.id}>
                <button
                  type="button"
                  data-current={existing?.record.id === record.id || undefined}
                  disabled={working || !!editor}
                  onClick={(event) =>
                    void openRecord(record.id, event.currentTarget)
                  }
                >
                  <strong>{record.title}</strong>
                  {record.username && <span>{record.username}</span>}
                  {record.favorite && <span>Favorite</span>}
                </button>
              </li>
            ))}
          </ul>
          {(location.offset > 0 || page?.has_more) && (
            <nav
              className="sample-records-actions sample-pages"
              aria-label="Search pages"
            >
              <button
                type="button"
                disabled={
                  loading || working || !!editor || location.offset === 0
                }
                onClick={() =>
                  changePage(location.query, location.offset - pageSize)
                }
              >
                Previous
              </button>
              <button
                type="button"
                disabled={loading || working || !!editor || !page?.has_more}
                onClick={() =>
                  changePage(location.query, location.offset + pageSize)
                }
              >
                Next
              </button>
            </nav>
          )}
        </section>
        <section
          className="preview-details"
          aria-labelledby="sample-editor-heading"
        >
          <h2 id="sample-editor-heading" ref={editHeading} tabIndex={-1}>
            {editor
              ? existing
                ? 'Edit sample login'
                : 'New sample login'
              : 'Login editor'}
          </h2>
          {editor ? (
            <form
              className="sample-editor"
              autoComplete="off"
              onSubmit={(event) => void save(event, editor)}
            >
              <label>
                Title
                <input
                  name="title"
                  defaultValue={existing?.record.title}
                  maxLength={256}
                  required
                  disabled={working}
                />
              </label>
              <label>
                Username
                <input
                  name="username"
                  defaultValue={existing?.record.username}
                  maxLength={512}
                  autoComplete="off"
                  disabled={working}
                />
              </label>
              <label>
                Allowed test origins
                <textarea
                  name="origins"
                  defaultValue={existing?.origins.join('\n')}
                  maxLength={32784}
                  placeholder="https://mail.fixture.test"
                  rows={3}
                  disabled={working}
                />
              </label>
              <label className="sample-favorite">
                <input
                  type="checkbox"
                  name="favorite"
                  defaultChecked={existing?.record.favorite}
                  disabled={working}
                />{' '}
                Favorite
              </label>
              <div className="sample-records-actions">
                <button
                  type="submit"
                  className="preview-primary"
                  disabled={working}
                >
                  Save sample login
                </button>
                <button type="button" onClick={closeEditor} disabled={working}>
                  Cancel
                </button>
              </div>
            </form>
          ) : (
            <p>Select a sample login to edit it, or add a new one.</p>
          )}
        </section>
      </div>
    </div>
  );
}
