import { getFixtureLogin } from './fill-form';
import { approvalLifetime } from './fill-policy';

export function observeFixtureSubmission(
  publish: (
    op: 'fixture:submission-hint' | 'fixture:submission-clear',
    id: string,
  ) => void,
) {
  type Form = NonNullable<ReturnType<typeof submittedForm>>;
  const listening = new AbortController();
  let activation: Form | undefined;
  let offer: { id: string; form: Form; expires: number } | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let activationTimer: ReturnType<typeof setTimeout> | undefined;

  function submittedForm() {
    const fields = document.visibilityState === 'visible' && getFixtureLogin();
    const button = document.getElementById('fixture-sign-in');
    if (
      !fields ||
      !(button instanceof HTMLButtonElement) ||
      button.type !== 'submit' ||
      button.matches(':disabled') ||
      button.form !== fields.form ||
      !button.checkVisibility({
        visibilityProperty: true,
        opacityProperty: true,
      }) ||
      fields.form.getAttribute('method') !== 'post' ||
      fields.form.hasAttribute('target') ||
      button.hasAttribute('formaction') ||
      button.hasAttribute('formmethod') ||
      button.hasAttribute('formtarget') ||
      URL.parse(fields.form.getAttribute('action') ?? '', document.baseURI)
        ?.href !== location.href
    )
      return;
    return { ...fields, button };
  }

  function matches(previous: Form, current?: Form) {
    return (
      current?.form === previous.form &&
      current.button === previous.button &&
      current.username === previous.username &&
      current.password === previous.password
    );
  }

  function clear() {
    if (!offer) return;
    const { id } = offer;
    offer = undefined;
    clearTimeout(timer);
    observer.disconnect();
    publish('fixture:submission-clear', id);
  }

  function current(id: string) {
    if (offer?.id !== id) return false;
    if (
      performance.now() < offer.expires &&
      matches(offer.form, submittedForm())
    )
      return true;
    clear();
    return false;
  }

  const observer = new MutationObserver(() => {
    if (offer) current(offer.id);
  });
  const options = { capture: true, signal: listening.signal };
  document.addEventListener(
    'click',
    (event) => {
      if (!event.isTrusted || event.defaultPrevented) return;
      const form = submittedForm();
      if (!form || event.target !== form.button) return;
      activation = form;
      clearTimeout(activationTimer);
      activationTimer = setTimeout(() => {
        activation = undefined;
      }, 0);
    },
    options,
  );
  document.addEventListener(
    'submit',
    (event) => {
      const activated = activation;
      activation = undefined;
      if (
        !activated ||
        !event.isTrusted ||
        event.target !== activated.form ||
        event.submitter !== activated.button ||
        !matches(activated, submittedForm())
      )
        return;
      // The disposable fixture has no authentication endpoint.
      event.preventDefault();
      clear();
      const id = crypto.randomUUID();
      offer = {
        id,
        form: activated,
        expires: performance.now() + approvalLifetime,
      };
      timer = setTimeout(clear, approvalLifetime);
      observer.observe(document.documentElement, {
        childList: true,
        subtree: true,
        attributes: true,
      });
      publish('fixture:submission-hint', id);
    },
    options,
  );

  function onEdit(event: Event) {
    if (
      event.target === offer?.form.username ||
      event.target === offer?.form.password
    )
      clear();
  }
  document.addEventListener('input', onEdit, options);
  document.addEventListener('change', onEdit, options);
  document.addEventListener(
    'visibilitychange',
    () => {
      if (document.visibilityState === 'hidden') clear();
    },
    options,
  );

  return {
    current,
    clear,
    stop() {
      listening.abort();
      clearTimeout(activationTimer);
      clear();
    },
  };
}
