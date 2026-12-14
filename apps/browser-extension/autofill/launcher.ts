import { findPasswordFields } from './detector';

const styles = new CSSStyleSheet();
styles.replaceSync(`
  :host { all: initial; position: fixed; z-index: 2147483646; color-scheme: light dark; }
  button { display: grid; place-items: center; inline-size: 28px; block-size: 28px;
    background: #e8f3ed; color: #135d49; border: 1px solid #537f69; border-radius: 9px;
    padding: 0; cursor: pointer; }
  button:hover { background: #deeee5; }
  button:focus-visible { outline: 2px solid #096b57; outline-offset: 2px; }
  span { position: relative; inline-size: 8px; block-size: 8px; border: 2px solid currentColor;
    border-radius: 50%; transform: translateX(-3px); }
  span::after { content: ''; position: absolute; inset-inline-start: 7px; inset-block-start: 3px;
    inline-size: 7px; block-size: 2px; background: currentColor; border-radius: 1px; }
  @media (prefers-color-scheme: dark) {
    button { background: #20332b; color: #a5e8d2; border-color: #78a692; }
    button:hover { background: #2b473b; }
    button:focus-visible { outline-color: #a5e8d2; }
  }
`);

export function observeForms(
  openSelector: () => Promise<boolean>,
  findFields = findPasswordFields,
): () => void {
  const launchers = new Map<HTMLInputElement, HTMLElement>();
  const owned = new WeakSet<Node>();
  let scanTimer = 0;
  let frame = 0;

  function place() {
    frame = 0;
    for (const [input, launcher] of launchers) {
      const rect = input.getBoundingClientRect();
      const view = document.documentElement;
      const right = rect.right + 5;
      const left = rect.left - 33;
      const x = right + 28 <= view.clientWidth ? right : Math.max(0, left);
      const y =
        left < 0 && right + 28 > view.clientWidth
          ? rect.bottom + 5
          : rect.top + (rect.height - 28) / 2;
      const visible =
        input.isConnected &&
        rect.width > 0 &&
        rect.height > 0 &&
        rect.bottom > 0 &&
        rect.top < view.clientHeight &&
        rect.right > 0 &&
        rect.left < view.clientWidth &&
        y + 28 <= view.clientHeight;
      launcher.style.visibility = visible ? 'visible' : 'hidden';
      launcher.style.transform = `translate(${x}px, ${Math.max(0, y)}px)`;
    }
  }

  function reposition() {
    if (!frame) frame = requestAnimationFrame(place);
  }

  function scan() {
    const found = new Set(findFields(document));
    for (const [input, launcher] of launchers) {
      if (!found.has(input) || !launcher.isConnected) {
        launcher.remove();
        launchers.delete(input);
      }
    }
    for (const input of found) {
      const container = input.closest('dialog[open]') ?? document.body;
      const current = launchers.get(input);
      if (current) {
        if (current.parentElement !== container) container.append(current);
        continue;
      }
      const host = document.createElement('span');
      owned.add(host);
      host.dataset.syntheticPasswordLauncher = '';
      host.style.inset = '0 auto auto 0';
      host.style.visibility = 'hidden';
      const shadow = host.attachShadow({ mode: 'closed' });
      shadow.adoptedStyleSheets = [styles];
      const button = document.createElement('button');
      button.type = 'button';
      button.setAttribute('aria-label', 'Open password manager');
      button.title = 'Open password manager';
      button.append(document.createElement('span'));
      button.addEventListener('click', (event) => {
        if (!event.isTrusted || !findFields(document).includes(input)) return;
        void openSelector().then((opened) => {
          if (!opened)
            button.title = 'Open Password Manager from the browser toolbar';
        });
      });
      shadow.append(button);
      launchers.set(input, host);
      container.append(host);
    }
    reposition();
  }

  const observer = new MutationObserver((records) => {
    if (records.every((record) => owned.has(record.target))) return;
    clearTimeout(scanTimer);
    scanTimer = window.setTimeout(scan, 70);
  });
  observer.observe(document.body, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: [
      'autocomplete',
      'type',
      'aria-label',
      'id',
      'name',
      'for',
      'form',
      'open',
      'style',
      'class',
      'aria-hidden',
      'aria-disabled',
      'hidden',
      'readonly',
      'disabled',
      'inert',
    ],
  });
  window.addEventListener('scroll', reposition, {
    capture: true,
    passive: true,
  });
  window.addEventListener('resize', reposition);
  scan();
  return () => {
    observer.disconnect();
    clearTimeout(scanTimer);
    cancelAnimationFrame(frame);
    window.removeEventListener('scroll', reposition, true);
    window.removeEventListener('resize', reposition);
    for (const launcher of launchers.values()) launcher.remove();
    launchers.clear();
  };
}
