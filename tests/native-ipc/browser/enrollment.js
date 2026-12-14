(() => {
  const connect = document.getElementById('connect');
  const importButton = document.getElementById('import');
  const approve = document.getElementById('approve');
  const cancel = document.getElementById('cancel');
  const status = document.getElementById('status');
  const ping = document.getElementById('ping');
  const adapterPem = document.getElementById('adapter-pem');
  const servicePem = document.getElementById('service-pem');
  const feedback = document.getElementById('feedback');

  let port;
  let offer;
  let review;
  let pending;
  let approved = false;
  let replies = 0;

  function showIdentity(role, identity, emptyText) {
    for (const name of ['leaf', 'issuer']) {
      const field = document.getElementById(`${role}-${name}`);
      field.textContent = identity?.[name] ?? emptyText;
      field.toggleAttribute('data-fingerprint', Boolean(identity));
    }
  }

  function render() {
    const canRequest = Boolean(port && offer && !pending);
    connect.disabled = Boolean(port);
    servicePem.disabled = !canRequest || approved;
    const importLength = new TextEncoder().encode(servicePem.value).length;
    importButton.disabled = servicePem.disabled || importLength === 0 || importLength > 4096;
    approve.disabled = !canRequest || !review || approved;
    cancel.disabled = !canRequest;
    status.disabled = !canRequest;
    ping.disabled = !canRequest;
    adapterPem.value = offer?.pem ?? '';
    showIdentity('adapter', offer, 'Waiting for a connection');
    showIdentity('service', review, 'Waiting for an import');
  }

  function record(kind, description, result = '') {
    replies += 1;
    feedback.dataset.replies = String(replies);
    feedback.dataset.kind = kind;
    feedback.dataset.result = result;
    feedback.textContent = description;
  }

  function clearConnection() {
    const previous = port;
    port = undefined;
    offer = undefined;
    review = undefined;
    pending = undefined;
    approved = false;
    servicePem.value = '';
    previous?.disconnect();
    render();
  }

  function hasIdentity(message, role) {
    return message.role === role && [message.leaf, message.issuer].every(
      (value) => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value),
    );
  }

  function receive(message) {
    if (message?.kind === 'result') {
      feedback.dataset.results = String(Number(feedback.dataset.results ?? 0) + 1);
    }
    const operation = pending;
    pending = undefined;

    if (
      operation === 'offer' &&
      message?.kind === 'offer' &&
      hasIdentity(message, 'adapter') &&
      typeof message.pem === 'string' &&
      message.pem.length > 0 &&
      message.pem.length <= 4096
    ) {
      offer = message;
      record('offer', 'Transfer the public chains and compare the fingerprints.');
    } else if (operation === 'import' && message?.kind === 'review' && hasIdentity(message, 'service')) {
      review = message;
      record('review', 'Approve only if all fingerprints match the other display.');
    } else if (operation === 'approve' && message?.kind === 'approved') {
      approved = true;
      record('approved', 'Browser approval recorded for this connection.');
    } else if (operation === 'cancel' && message?.kind === 'cancelled') {
      clearConnection();
      record('cancelled', 'Connection cancelled.');
    } else if (operation === 'status' && message?.kind === 'locked') {
      record('locked', 'The synthetic vault is locked. Unlock it in the desktop fixture.');
    } else if (operation && message?.kind === 'denied') {
      record('denied', operation === 'import'
        ? 'Certificate chain rejected. Check the desktop chain and try again.'
        : 'The connection did not authorize this request.');
    } else if (
      message?.kind === 'result' &&
      ((operation === 'ping' && message.result === 'pong') ||
        (operation === 'status' && message.result === 'synthetic'))
    ) {
      record('result', `Test response: ${message.result}`, message.result);
    } else {
      clearConnection();
      record('error', 'Unexpected fixture response. Open a new connection to try again.');
    }
    render();
  }

  function request(message) {
    pending = message.op;
    render();
    try {
      port.postMessage(message);
    } catch {
      clearConnection();
      record('closed', 'Connection closed. Open a new connection to try again.');
    }
  }

  connect.addEventListener('click', () => {
    const connection = chrome.runtime.connectNative('__NATIVE_HOST_NAME__');
    port = connection;
    connection.onMessage.addListener((message) => {
      if (port === connection) receive(message);
    });
    connection.onDisconnect.addListener(() => {
      const unavailable = Boolean(chrome.runtime.lastError);
      if (port !== connection) return;
      const opening = pending === 'offer';
      clearConnection();
      record('closed', opening && unavailable
        ? 'The synthetic native host is unavailable. Check its test registration.'
        : 'Connection closed. Open a new connection to try again.');
    });
    request({ op: 'offer' });
  });

  servicePem.addEventListener('input', () => {
    review = undefined;
    render();
  });
  importButton.addEventListener('click', () => {
    review = undefined;
    request({ op: 'import', pem: servicePem.value });
  });
  approve.addEventListener('click', (event) => {
    if (event.isTrusted && !approve.disabled && review) {
      request({ op: 'approve', leaf: review.leaf, issuer: review.issuer });
    }
  });
  cancel.addEventListener('click', () => request({ op: 'cancel' }));
  ping.addEventListener('click', () => request({ op: 'ping' }));
  status.addEventListener('click', () => request({ op: 'status' }));
  window.addEventListener('pagehide', clearConnection);
  render();
})();
