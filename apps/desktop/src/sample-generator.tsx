import { type FormEvent, useLayoutEffect, useRef, useState } from 'react';
import { invokeDesktop } from './desktop-ipc';
import './sample-generator.css';

const sampleLifetime = 30_000;
const groups = [
  ['lowercase', 'Lowercase'],
  ['uppercase', 'Uppercase'],
  ['digits', 'Numbers'],
  ['symbols', 'Symbols'],
] as const;

type Props = { admission: string; onRevoked: () => void };

export function SampleGenerator(props: Props) {
  const [panel, setPanel] = useState({ open: false, revision: 0 });
  return (
    <section
      className="sample-generator"
      aria-labelledby="sample-generator-toggle"
    >
      <button
        type="button"
        id="sample-generator-toggle"
        aria-controls="sample-generator-panel"
        aria-expanded={panel.open}
        onClick={() =>
          setPanel(({ open, revision }) => ({
            open: !open,
            revision: revision + 1,
          }))
        }
      >
        Sample password generator
      </button>
      <div id="sample-generator-panel" hidden={!panel.open}>
        {panel.open && <GeneratorForm key={panel.revision} {...props} />}
      </div>
    </section>
  );
}

function GeneratorForm({ admission, onRevoked }: Props) {
  const [working, setWorking] = useState(false);
  const [available, setAvailable] = useState(false);
  const [revealed, setRevealed] = useState(false);
  const [status, setStatus] = useState('');
  const [error, setError] = useState('');
  const sample = useRef<{ value: string; expires: number } | undefined>(
    undefined,
  );
  const timer = useRef<number | undefined>(undefined);
  const display = useRef<HTMLDivElement>(null);
  const revision = useRef(0);

  useLayoutEffect(() => {
    const node = display.current;
    return () => {
      window.clearTimeout(timer.current);
      sample.current = undefined;
      if (node) node.textContent = '';
    };
  }, []);

  function clear(message = '') {
    revision.current += 1;
    window.clearTimeout(timer.current);
    sample.current = undefined;
    if (display.current) display.current.textContent = '';
    setRevealed(false);
    setAvailable(false);
    setStatus(message);
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (working) return;
    const form = new FormData(event.currentTarget);
    clear();
    setError('');
    if (!groups.some(([name]) => form.has(name))) {
      setError('Select at least one character group.');
      return;
    }
    setWorking(true);
    const request = revision.current;
    try {
      const { password } = await invokeDesktop<{ password: string }>(
        'desktop_generate_sample',
        {
          admission,
          payload: {
            length: Number(form.get('length')),
            lowercase: form.has('lowercase'),
            uppercase: form.has('uppercase'),
            digits: form.has('digits'),
            symbols: form.has('symbols'),
            exclude_ambiguous: form.has('exclude_ambiguous'),
          },
        },
      );
      if (!display.current || request !== revision.current) return;
      sample.current = {
        value: password,
        expires: performance.now() + sampleLifetime,
      };
      timer.current = window.setTimeout(
        () => clear('Sample password expired.'),
        sampleLifetime,
      );
      setAvailable(true);
      setStatus('Sample password generated. It clears after 30 seconds.');
    } catch (failure) {
      if (!display.current || request !== revision.current) return;
      if (failure === 'LOCKED' || failure === 'STALE' || failure === 'DENIED')
        onRevoked();
      else if (failure === 'INVALID_REQUEST')
        setError('Choose 12 to 128 characters and at least one group.');
      else setError('Could not generate a sample password. Try again.');
    } finally {
      if (display.current) setWorking(false);
    }
  }

  async function toggleReveal() {
    const node = display.current;
    if (!node) return;
    if (revealed) {
      node.textContent = '';
      setRevealed(false);
      return;
    }
    if (!sample.current) return;
    const request = ++revision.current;
    const state = await invokeDesktop('desktop_vault_status').catch(() => null);
    if (!display.current || request !== revision.current) return;
    if (
      !Array.isArray(state) ||
      state[0] !== 'unlocked' ||
      state[1] !== admission
    ) {
      clear();
      onRevoked();
      return;
    }
    const value = sample.current;
    if (!value || performance.now() >= value.expires) {
      clear('Sample password expired.');
      return;
    }
    node.textContent = value.value;
    setRevealed(true);
  }

  return (
    <form
      autoComplete="off"
      onSubmit={(event) => void submit(event)}
      onChange={() => {
        clear();
        setError('');
      }}
    >
      <label className="sample-generator-length">
        Length
        <input
          type="number"
          name="length"
          min={12}
          max={128}
          defaultValue={20}
          required
          disabled={working}
        />
      </label>
      <fieldset disabled={working}>
        <legend>Character groups</legend>
        {groups.map(([name, label]) => (
          <label key={name}>
            <input type="checkbox" name={name} defaultChecked /> {label}
          </label>
        ))}
        <label>
          <input type="checkbox" name="exclude_ambiguous" defaultChecked />{' '}
          Exclude similar characters
        </label>
      </fieldset>
      <div className="sample-generator-actions">
        <button className="preview-primary" type="submit" disabled={working}>
          {working ? 'Generating…' : 'Generate sample password'}
        </button>
        <button
          type="button"
          disabled={!available}
          aria-controls="sample-generated-password"
          aria-expanded={revealed}
          onClick={() => void toggleReveal()}
        >
          {revealed ? 'Hide sample password' : 'Reveal sample password'}
        </button>
      </div>
      {error && <p role="alert">{error}</p>}
      <p className="sample-generator-status" role="status">
        {status}
      </p>
      <div
        className="sample-generated-password"
        id="sample-generated-password"
        ref={display}
        hidden={!revealed}
        dir="ltr"
      />
    </form>
  );
}
