import {
  type FormEvent,
  useCallback,
  useEffect,
  useRef,
  useState,
} from 'react';
import {
  generatePassword,
  generatorGroups,
  generatorLimits,
} from '../../generator';

function GeneratorForm() {
  const result = useRef<HTMLInputElement>(null);
  const [hasResult, setHasResult] = useState(false);
  const [visible, setVisible] = useState(false);
  const [message, setMessage] = useState('');

  const clear = useCallback(() => {
    if (result.current) result.current.value = '';
    setHasResult(false);
    setVisible(false);
    setMessage('');
  }, []);

  useEffect(() => {
    function clearWhenHidden() {
      if (document.visibilityState === 'hidden') clear();
    }
    document.addEventListener('visibilitychange', clearWhenHidden);
    return () =>
      document.removeEventListener('visibilitychange', clearWhenHidden);
  }, [clear]);

  function generate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const field = result.current;
    if (!field) return;
    const controls = new FormData(event.currentTarget);
    const chosen = controls.getAll('group');
    clear();
    try {
      field.value = generatePassword({
        length: Number(controls.get('length')),
        groups: generatorGroups.filter((group) => chosen.includes(group)),
        excludeAmbiguous: controls.has('excludeAmbiguous'),
      });
      setHasResult(true);
      setMessage('Password generated for this preview.');
    } catch (error) {
      setMessage(
        error instanceof RangeError
          ? error.message
          : 'Could not generate a password. Try again.',
      );
    }
  }

  return (
    <form className="generator-form" onSubmit={generate} onChange={clear}>
      <label className="length-field">
        Length (12–128)
        <input
          type="number"
          name="length"
          min={generatorLimits.min}
          max={generatorLimits.max}
          defaultValue={generatorLimits.default}
          required
        />
      </label>
      <fieldset className="generator-groups">
        <legend>Characters</legend>
        {generatorGroups.map((group) => (
          <label key={group}>
            <input type="checkbox" name="group" value={group} defaultChecked />
            {group.charAt(0).toUpperCase() + group.slice(1)}
          </label>
        ))}
      </fieldset>
      <label className="check-label">
        <input type="checkbox" name="excludeAmbiguous" defaultChecked />
        Exclude similar-looking characters
      </label>
      <div className="site-actions">
        <button className="primary" type="submit">
          Generate password
        </button>
      </div>
      <div className="generator-result" hidden={!hasResult}>
        <label htmlFor="generated-password">Generated password</label>
        <input
          id="generated-password"
          ref={result}
          type={visible ? 'text' : 'password'}
          autoComplete="off"
          spellCheck={false}
          readOnly
        />
        <div className="site-actions">
          <button type="button" onClick={() => setVisible(!visible)}>
            {visible ? 'Hide password' : 'Show password'}
          </button>
          <button type="button" onClick={clear}>
            Clear
          </button>
        </div>
      </div>
      <p className="site-notice" role="status">
        {message}
      </p>
    </form>
  );
}

export function GeneratorPanel() {
  const [open, setOpen] = useState(false);
  return (
    <details
      className="site-panel generator-panel"
      onToggle={(event) => setOpen(event.currentTarget.open)}
    >
      <summary>Password generator</summary>
      {open && <GeneratorForm />}
    </details>
  );
}
