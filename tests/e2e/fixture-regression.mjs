import assert from 'node:assert/strict';

const launcher = '[data-synthetic-password-launcher]';

export const launcherPoint = `(() => {
  const node = document.querySelector(${JSON.stringify(launcher)});
  if (!node || getComputedStyle(node).visibility !== 'visible') return;
  const rect = node.getBoundingClientRect();
  const x = rect.left + rect.width / 2;
  const y = rect.top + rect.height / 2;
  if (document.elementFromPoint(x, y) === node) return { x, y };
})()`;

const detectionProbe = `(() => {
  let ready;
  globalThis.fixtureDetection = new Promise(resolve => {
    const observe = new MutationObserver(() => {
      if (ready === undefined && document.querySelector('form input[type=password]')) {
        ready = performance.now();
      }
      if (ready === undefined) return;
      const launcher = document.querySelector('[data-synthetic-password-launcher]');
      if (!launcher || getComputedStyle(launcher).visibility !== 'visible') return;
      observe.disconnect();
      resolve(performance.now() - ready);
    });
    observe.observe(document, {subtree:true, childList:true, attributes:true, attributeFilter:['style']});
  });
})()`;

async function measureDetection(page, reload, waitFor) {
  await page.call('Page.enable');
  const { identifier } = await page.call(
    'Page.addScriptToEvaluateOnNewDocument',
    {
      source: detectionProbe,
    },
  );
  try {
    const samples = [];
    for (let trial = 0; trial < 20; trial += 1) {
      await reload();
      await waitFor(
        () => page.evalJs('globalThis.fixtureDetection instanceof Promise'),
        'timing observer installed in the reloaded document',
        2000,
      );
      const elapsed = await page.evalJs('globalThis.fixtureDetection');
      assert.ok(
        Number.isFinite(elapsed) && elapsed >= 0,
        'Valid in-page timing',
      );
      samples.push(elapsed);
    }
    return samples;
  } finally {
    await page.call('Page.removeScriptToEvaluateOnNewDocument', { identifier });
  }
}

export async function checkFixtureRegression(page, reload, waitFor) {
  const failures = [];
  const count = (number) =>
    page.evalJs(
      `document.querySelectorAll(${JSON.stringify(launcher)}).length === ${number}`,
    );
  async function check(name, run) {
    try {
      await run();
      console.log(`Verified ${name}.`);
    } catch (error) {
      failures.push(`${name}: ${error.message}`);
      console.log(`Failed ${name}: ${error.message}`);
    } finally {
      await reload();
    }
  }

  await check('same-document route departure and Back', async () => {
    await page.evalJs(
      'globalThis.sameFixtureDocument = true;history.pushState({}, "", "/outside-fixtures")',
    );
    await waitFor(() => count(0), 'launcher removed on unsupported route');
    await page.evalJs('history.back()');
    await waitFor(
      () =>
        page.evalJs(
          'location.pathname==="/login"&&globalThis.sameFixtureDocument===true',
        ),
      'same-document Back',
    );
    await waitFor(
      () => page.evalJs(launcherPoint),
      'launcher restored after Back',
    );
  });

  await check('field replacement and visibility changes', async () => {
    await page.evalJs(`(() => {
      const previous = document.querySelector('input[type=password]');
      globalThis.oldLauncher = document.querySelector('${launcher}');
      const replacement = previous.cloneNode();
      replacement.hidden = true;
      previous.replaceWith(replacement);
    })()`);
    await waitFor(() => count(0), 'hidden replacement excludes launcher');
    assert.ok(await page.evalJs('!globalThis.oldLauncher.isConnected'));
    await page.evalJs(
      'document.querySelector("input[type=password]").hidden=false',
    );
    await waitFor(
      () => page.evalJs(launcherPoint),
      'replacement field gets launcher',
    );
    assert.ok(await count(1));
    await page.evalJs('document.forms[0].remove()');
    await waitFor(() => count(0), 'detached form cleans up launcher');
  });

  await check('a password relabelled without replacing the input', async () => {
    await page.evalJs(`(() => {
      const password = document.querySelector('input[type=password]');
      password.removeAttribute('autocomplete');
      password.setAttribute('aria-label', 'Payment passcode');
    })()`);
    await waitFor(() => count(0), 'unrelated field excludes launcher');
    await page.evalJs('new Promise(resolve=>setTimeout(resolve,200))');
    await page.evalJs(
      'document.querySelector("input[type=password]").setAttribute("aria-label","Password")',
    );
    await waitFor(
      () => page.evalJs(launcherPoint),
      'launcher after changing aria-label only',
      1500,
    );
  });

  await check('opening and closing a native modal', async () => {
    await page.evalJs(`(() => {
      const modal = document.createElement('dialog');
      modal.append(document.forms[0]);
      document.body.append(modal);
    })()`);
    await waitFor(() => count(0), 'closed modal excludes launcher');
    await page.evalJs('document.querySelector("dialog").showModal()');
    await waitFor(
      () => page.evalJs(launcherPoint),
      'clickable launcher in modal',
      1500,
    );
    assert.ok(
      await page.evalJs(
        `document.querySelector('dialog ${launcher}') !== null`,
      ),
    );
    await page.evalJs('document.querySelector("dialog").close()');
    await waitFor(() => count(0), 'closed modal cleans up launcher');
  });

  await check('iframe and shadow-root forms stay unsupported', async () => {
    await page.evalJs(`(() => {
      const fixture = document.forms[0];
      const frame = document.createElement('iframe');
      document.body.append(frame);
      frame.contentDocument.body.append(fixture.cloneNode(true));
      globalThis.fixtureShadowRoots = ['open', 'closed'].map(mode => {
        const host = document.createElement('div');
        const root = host.attachShadow({mode});
        root.append(fixture.cloneNode(true));
        document.body.append(host);
        return root;
      });
      fixture.remove();
    })()`);
    await waitFor(
      () => count(0),
      'no top-level launcher in unsupported contexts',
    );
    assert.ok(
      await page.evalJs(`document.querySelector('iframe').contentDocument.forms.length === 1 &&
      !document.querySelector('iframe').contentDocument.querySelector('${launcher}') &&
      globalThis.fixtureShadowRoots.every(root => root.querySelector('form') && !root.querySelector('${launcher}'))`),
    );
  });

  try {
    const samples = await measureDetection(page, reload, waitFor);
    samples.sort((left, right) => left - right);
    const p95 = samples[Math.ceil(samples.length * 0.95) - 1];
    const max = samples.at(-1);
    console.log(
      `DOM-to-visible-launcher over ${samples.length} reloads: p95 ${p95.toFixed(1)} ms, max ${max.toFixed(1)} ms (target p95 <= 200 ms).`,
    );
    if (p95 > 200)
      failures.push(`Detection p95: ${p95.toFixed(1)} ms exceeds 200 ms`);
  } catch (error) {
    failures.push(`Detection timing: ${error.message}`);
  }
  return failures;
}

export async function pressKey(page, key, windowsVirtualKeyCode) {
  for (const type of ['keyDown', 'keyUp']) {
    await page.call('Input.dispatchKeyEvent', {
      type,
      key,
      code: key,
      windowsVirtualKeyCode,
    });
  }
}

function luminance(hex) {
  const digits =
    hex.length === 4
      ? [...hex.slice(1)].map((part) => part.repeat(2))
      : hex.slice(1).match(/../g);
  assert.equal(digits?.length, 3, 'Expected an sRGB CSS token');
  const [red, green, blue] = digits.map((part) => {
    const channel = Number.parseInt(part, 16) / 255;
    return channel <= 0.04045
      ? channel / 12.92
      : ((channel + 0.055) / 1.055) ** 2.4;
  });
  return red * 0.2126 + green * 0.7152 + blue * 0.0722;
}

function contrast(first, second) {
  const levels = [luminance(first), luminance(second)].sort(
    (left, right) => right - left,
  );
  return (levels[0] + 0.05) / (levels[1] + 0.05);
}

export async function auditPopup(page) {
  const textContrasts = [];
  const focusContrasts = [];
  try {
    for (const scheme of ['light', 'dark']) {
      await page.call('Emulation.setEmulatedMedia', {
        features: [{ name: 'prefers-color-scheme', value: scheme }],
      });
      const colors = await page.evalJs(`(() => {
        const css = getComputedStyle(document.documentElement);
        return Object.fromEntries(['canvas','text','muted','accent','on-accent','focus'].map(name =>
          [name, css.getPropertyValue('--' + name).trim()]));
      })()`);
      textContrasts.push(
        contrast(colors.text, colors.canvas),
        contrast(colors.muted, colors.canvas),
        contrast(colors['on-accent'], colors.accent),
      );
      focusContrasts.push(contrast(colors.focus, colors.canvas));
    }
    assert.ok(
      Math.min(...textContrasts) >= 4.5,
      'Text token contrast meets 4.5:1',
    );
    assert.ok(
      Math.min(...focusContrasts) >= 3,
      'Focus token contrast meets 3:1',
    );
    await page.call('Emulation.setDeviceMetricsOverride', {
      width: 280,
      height: 700,
      deviceScaleFactor: 1,
      mobile: false,
    });
    assert.ok(
      await page.evalJs('document.documentElement.scrollWidth<=innerWidth'),
      'Popup reflows at 280 CSS px',
    );
    await page.evalJs('document.documentElement.style.fontSize="28px"');
    assert.ok(
      await page.evalJs('document.documentElement.scrollWidth<=innerWidth'),
      'Popup reflows at 200% text size',
    );
    await page.call('Emulation.setEmulatedMedia', {
      features: [
        { name: 'prefers-reduced-motion', value: 'reduce' },
        { name: 'forced-colors', value: 'active' },
      ],
    });
    await page.evalJs('document.activeElement?.blur()');
    await pressKey(page, 'Tab', 9);
    const focus = await page.evalJs(`(() => {
      const control = document.activeElement;
      const style = getComputedStyle(control);
      return {
        node: control.tagName, label: control.tagName === 'BUTTON' ? control.textContent.trim() : '',
        outline: style.outlineStyle, width: parseFloat(style.outlineWidth),
        motion: style.animationName, forcedColors: matchMedia('(forced-colors: active)').matches,
        hasFocus: document.hasFocus(),
      };
    })()`);
    assert.ok(
      focus.label === 'Options' &&
        focus.outline === 'solid' &&
        focus.width > 0 &&
        focus.motion === 'none' &&
        focus.forcedColors,
      `Options retains visible focus in forced colors and reduced motion: ${JSON.stringify(focus)}`,
    );
    const { nodes } = await page.call('Accessibility.getFullAXTree');
    assert.ok(
      nodes.some(
        (node) =>
          node.role?.value === 'heading' &&
          node.name?.value === 'Password Manager',
      ),
    );
    assert.ok(nodes.some((node) => node.role?.value === 'status'));
    assert.ok(
      nodes.some(
        (node) =>
          node.role?.value === 'button' && node.name?.value === 'Options',
      ),
    );
  } finally {
    await page.evalJs(
      'document.documentElement.style.removeProperty("font-size")',
    );
    await page.call('Emulation.clearDeviceMetricsOverride');
    await page.call('Emulation.setEmulatedMedia', { features: [] });
  }
  console.log(
    `Popup accessibility sample: text contrast ≥${Math.min(...textContrasts).toFixed(2)}:1, focus ≥${Math.min(...focusContrasts).toFixed(2)}:1; reflow, keyboard focus and accessibility roles passed.`,
  );
}

export async function openWithKeyboard(page) {
  await page.evalJs('document.activeElement?.blur()');
  for (const selector of [
    'input[autocomplete=username]',
    'input[type=password]',
    'button[type=submit]',
    launcher,
  ]) {
    await pressKey(page, 'Tab', 9);
    assert.ok(
      await page.evalJs(
        `document.activeElement.matches(${JSON.stringify(selector)})`,
      ),
      `Tab reached ${selector}`,
    );
  }
  const { nodes } = await page.call('Accessibility.getFullAXTree');
  const button = nodes.find(
    (node) =>
      node.role?.value === 'button' &&
      node.name?.value === 'Open password manager',
  );
  assert.ok(
    button?.properties?.some(
      ({ name, value }) => name === 'focused' && value.value === true,
    ),
    'Launcher has an accessible name, role and focus',
  );
  assert.ok(
    await page.evalJs(`(() => {
    const {width,height}=document.querySelector('${launcher}').getBoundingClientRect();
    return width>=24 && height>=24;
  })()`),
  );
  await pressKey(page, 'Enter', 13);
}
