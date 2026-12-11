import { useEffect, useRef, useState } from 'react';
import './preview.css';

const logins = [
  {
    title: 'Field Notes',
    username: 'reader@example.test',
    origin: 'https://notes.example.test',
  },
  {
    title: 'Studio Calendar',
    username: 'planner@example.test',
    origin: 'https://calendar.example.test',
  },
];

export function DesktopPreview() {
  const [view, setView] = useState<'welcome' | 'vault' | 'locked'>('welcome');
  const heading = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    if (view !== 'welcome') heading.current?.focus();
  }, [view]);

  return (
    <main className="preview">
      <header className="preview-bar">
        <strong>Password Manager</strong>
        <span>Synthetic preview</span>
      </header>
      {view === 'vault' ? (
        <div className="preview-content">
          <div className="preview-title">
            <h1 ref={heading} tabIndex={-1}>
              Sample vault
            </h1>
            <button type="button" onClick={() => setView('locked')}>
              Lock preview
            </button>
          </div>
          <SampleLogins />
        </div>
      ) : (
        <section className="preview-intro">
          <h1 ref={heading} tabIndex={-1}>
            {view === 'welcome'
              ? 'Your passwords stay with you'
              : 'Preview locked'}
          </h1>
          {view === 'welcome' ? (
            <>
              <p>
                Your vault will live on this device and work offline without an
                account.
              </p>
              <p>
                Keep an encrypted backup and its master passphrase somewhere
                safe. You’ll need both if this device is lost.
              </p>
            </>
          ) : (
            <p>Open the sample vault to browse the example logins again.</p>
          )}
          <button
            className="preview-primary"
            type="button"
            onClick={() => setView('vault')}
          >
            Open sample vault
          </button>
        </section>
      )}
    </main>
  );
}

function SampleLogins() {
  const [query, setQuery] = useState('');
  const [selected, setSelected] = useState<(typeof logins)[number]>();
  const search = query.trim().toLowerCase();
  const matches = logins.filter(
    ({ title, origin }) =>
      title.toLowerCase().includes(search) || origin.includes(search),
  );

  return (
    <div className="preview-vault">
      <section aria-label="Sample logins" className="preview-list">
        <label htmlFor="preview-search">Search logins</label>
        <input
          id="preview-search"
          type="search"
          autoComplete="off"
          value={query}
          onChange={(event) => {
            setQuery(event.currentTarget.value);
            setSelected(undefined);
          }}
        />
        <p className="preview-count" role="status">
          {matches.length === 0
            ? 'No matching logins'
            : `${matches.length} ${matches.length === 1 ? 'login' : 'logins'}`}
        </p>
        <ul>
          {matches.map((login) => (
            <li key={login.origin}>
              <button
                type="button"
                aria-pressed={selected === login}
                onClick={() => setSelected(login)}
              >
                {login.title}
              </button>
            </li>
          ))}
        </ul>
      </section>
      <section
        className="preview-details"
        aria-labelledby="preview-details-title"
      >
        <h2 id="preview-details-title">{selected?.title ?? 'Login details'}</h2>
        {selected ? (
          <dl>
            <dt>Username</dt>
            <dd>{selected.username}</dd>
            <dt>Website origin</dt>
            <dd>{selected.origin}</dd>
          </dl>
        ) : (
          <p>Select a sample login to see its details.</p>
        )}
      </section>
    </div>
  );
}
