import { browser } from 'wxt/browser';
import {
  type EnrollmentRequest,
  enrollmentPortName,
  hasKeys,
  isPublicChain,
  type Offer,
  type Review,
  readEnrollmentReply,
} from '../../native-fixture/protocol';
import '../popup/popup.css';
import './enrollment.css';

function element<ElementType extends HTMLElement>(id: string) {
  const field = document.getElementById(id);
  if (!field) throw new Error('Missing fixture enrollment control');
  return field as ElementType;
}

const connect = element<HTMLButtonElement>('connect');
const importCertificates = element<HTMLButtonElement>('import');
const approve = element<HTMLButtonElement>('approve');
const cancel = element<HTMLButtonElement>('cancel');
const status = element<HTMLButtonElement>('status');
const adapterPem = element<HTMLTextAreaElement>('adapter-pem');
const servicePem = element<HTMLTextAreaElement>('service-pem');
const feedback = element<HTMLParagraphElement>('feedback');

let port: ReturnType<typeof browser.runtime.connect> | undefined;
let offer: Offer | undefined;
let review: Review | undefined;
let approved = false;
let pending: EnrollmentRequest['op'] | 'status' | undefined;

function showIdentity(
  role: 'adapter' | 'service',
  identity: Offer | Review | undefined,
) {
  for (const name of ['leaf', 'issuer'] as const) {
    const field = element(`${role}-${name}`);
    field.textContent =
      identity?.[name] ??
      (role === 'adapter'
        ? 'Waiting for a connection'
        : 'Waiting for an import');
    field.toggleAttribute('data-fingerprint', !!identity);
  }
}

function render() {
  const canRequest = !!port && !!offer && !pending;
  connect.disabled = !!port;
  servicePem.disabled = !canRequest || approved;
  importCertificates.disabled =
    servicePem.disabled || !isPublicChain(servicePem.value);
  approve.disabled = !canRequest || !review || approved;
  cancel.disabled = !canRequest;
  status.disabled = !canRequest || !approved;
  adapterPem.value = offer?.pem ?? '';
  showIdentity('adapter', offer);
  showIdentity('service', review);
}

function report(kind: string, text: string) {
  feedback.dataset.kind = kind;
  feedback.dataset.replies = String(Number(feedback.dataset.replies ?? 0) + 1);
  feedback.textContent = text;
}

function reset() {
  const previous = port;
  port = undefined;
  offer = undefined;
  review = undefined;
  approved = false;
  pending = undefined;
  servicePem.value = '';
  previous?.disconnect();
  render();
}

function receive(message: unknown) {
  const op = pending;
  pending = undefined;
  if (hasKeys(message, 'kind') && message.kind === 'closed') {
    reset();
    report('closed', 'Connection closed. Open a new connection to try again.');
  } else if (op === 'status' && hasKeys(message, 'kind')) {
    if (message.kind === 'unlocked')
      report('unlocked', 'The synthetic vault is unlocked.');
    else if (message.kind === 'locked')
      report('locked', 'Unlock the synthetic vault in the desktop fixture.');
    else
      report('denied', 'The desktop fixture did not return its vault status.');
  } else if (op && op !== 'status') {
    const reply = readEnrollmentReply(message, op);
    switch (reply?.kind) {
      case 'offer':
        offer = reply;
        report(
          'offer',
          'Transfer the public chains and compare the fingerprints.',
        );
        break;
      case 'review':
        review = reply;
        report(
          'review',
          'Approve only if all fingerprints match the other display.',
        );
        break;
      case 'approved':
        approved = true;
        report('approved', 'Browser approval recorded for this connection.');
        break;
      case 'cancelled':
        reset();
        report('cancelled', 'Connection cancelled.');
        break;
      case 'denied':
        report(
          'denied',
          op === 'import'
            ? 'Certificate chain rejected. Check the desktop chain and try again.'
            : 'The desktop fixture did not authorize this request.',
        );
        break;
      default:
        reset();
        report(
          'error',
          'Unexpected fixture response. Open a new connection to try again.',
        );
    }
  } else {
    reset();
    report(
      'error',
      'Unexpected fixture response. Open a new connection to try again.',
    );
  }
  render();
}

function request(message: EnrollmentRequest | { op: 'status' }) {
  if (!port || pending) return;
  pending = message.op;
  render();
  try {
    port.postMessage(message);
  } catch {
    reset();
    report('closed', 'Connection closed. Open a new connection to try again.');
  }
}

connect.addEventListener('click', (event) => {
  if (!event.isTrusted || port) return;
  try {
    const opened = browser.runtime.connect({ name: enrollmentPortName });
    port = opened;
    opened.onMessage.addListener((message) => {
      if (port === opened) receive(message);
    });
    opened.onDisconnect.addListener(() => {
      void browser.runtime.lastError;
      if (port !== opened) return;
      reset();
      report(
        'closed',
        'Connection closed. Open a new connection to try again.',
      );
    });
    feedback.textContent = 'Opening a connection to the desktop fixture.';
    request({ op: 'offer' });
  } catch {
    reset();
    report(
      'closed',
      'Could not open the desktop fixture. Try opening a new connection.',
    );
  }
});

servicePem.addEventListener('input', () => {
  review = undefined;
  render();
});
importCertificates.addEventListener('click', (event) => {
  if (!event.isTrusted || !isPublicChain(servicePem.value)) return;
  review = undefined;
  request({ op: 'import', pem: servicePem.value });
});
approve.addEventListener('click', (event) => {
  if (event.isTrusted && review)
    request({ op: 'approve', leaf: review.leaf, issuer: review.issuer });
});
cancel.addEventListener('click', (event) => {
  if (event.isTrusted) request({ op: 'cancel' });
});
status.addEventListener('click', (event) => {
  if (event.isTrusted) request({ op: 'status' });
});

render();
