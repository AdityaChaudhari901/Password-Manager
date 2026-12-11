import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  preferenceChanges,
  readScenario,
  reviewAction,
} from '../../apps/browser-extension/fixture-preview.ts';
import { generatePassword } from '../../apps/browser-extension/generator.ts';

test('generates requested length and includes every enabled group', () => {
  for (const length of [12, 20, 128]) {
    const result = generatePassword({
      length,
      groups: ['lowercase', 'uppercase', 'digits', 'symbols'],
      excludeAmbiguous: true,
    });
    assert.equal(result.length, length);
    for (const category of [/[a-z]/, /[A-Z]/, /[0-9]/, /[^a-zA-Z0-9]/])
      assert.match(result, category);
    assert.doesNotMatch(result, /[Il1O0o]/);
  }
});

test('rejects invalid constraints before drawing randomness', () => {
  const options = { length: 20, groups: ['digits'], excludeAmbiguous: false };
  for (const invalid of [
    { length: 11 },
    { length: 129 },
    { length: 12.5 },
    { length: NaN },
    { groups: [] },
    { groups: ['unknown'] },
  ]) {
    let draws = 0;
    assert.throws(() =>
      generatePassword({ ...options, ...invalid }, () => {
        draws++;
        return 0;
      }),
    );
    assert.equal(draws, 0);
  }
});

test('rejects out-of-range random words before mapping to the alphabet', () => {
  const draws = [
    0xffffffff,
    ...Array.from({ length: 12 }, (_, index) => index),
  ];
  const result = generatePassword(
    { length: 12, groups: ['digits'], excludeAmbiguous: false },
    () => {
      assert.ok(draws.length, 'the supplied sample should suffice');
      return draws.shift();
    },
  );
  assert.equal(result, '012345678901');
  assert.equal(draws.length, 0);
});

test('does not return a candidate missing a selected group', () => {
  const draws = [...Array(12).fill(0), 26, ...Array(11).fill(0)];
  const result = generatePassword(
    { length: 12, groups: ['uppercase', 'digits'], excludeAmbiguous: false },
    () => {
      assert.ok(draws.length, 'the supplied sample should suffice');
      return draws.shift();
    },
  );
  assert.equal(result, '0AAAAAAAAAAA');
});

test('defaults only an unset preview to ready and fails closed on an invalid scenario', () => {
  assert.equal(readScenario(undefined), 'ready');
  for (const scenario of [
    'ready',
    'locked',
    'host-incompatible',
    'host-unavailable',
  ])
    assert.equal(readScenario(scenario), scenario);
  assert.equal(readScenario('unknown'), 'host-unavailable');
  assert.equal(readScenario(null), 'host-unavailable');
});

test('save and update require a pending, unexpired synthetic review', () => {
  assert.equal(reviewAction(100, false, 99), 'save');
  assert.equal(reviewAction(100, true, 99), 'update');
  assert.equal(reviewAction(undefined, false, 99), undefined);
  assert.equal(reviewAction(100, false, 100), undefined);
  assert.equal(reviewAction(100, true, 101), undefined);
});

test('saves only edited options so a stale tab cannot undo Never for this site', () => {
  const previous = { scenario: 'ready', savePrompts: true };
  const current = { scenario: 'ready', savePrompts: false };
  const edits = preferenceChanges(previous, {
    ...previous,
    scenario: 'locked',
  });
  assert.deepEqual(
    { ...current, ...edits },
    { scenario: 'locked', savePrompts: false },
  );
  assert.deepEqual(
    preferenceChanges(current, { ...current, savePrompts: true }),
    { savePrompts: true },
  );
});
