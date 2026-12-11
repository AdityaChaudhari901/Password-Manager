export const fixtureScenarios = {
  ready: 'Ready',
  locked: 'Locked',
  'host-unavailable': 'Desktop host unavailable',
  'host-incompatible': 'Desktop host incompatible',
};

export type FixtureScenario = keyof typeof fixtureScenarios;

export interface FixturePreferences {
  scenario: FixtureScenario;
  savePrompts: boolean;
}

export function preferenceChanges(
  previous: FixturePreferences,
  next: FixturePreferences,
): Partial<FixturePreferences> {
  return {
    ...(previous.scenario !== next.scenario && { scenario: next.scenario }),
    ...(previous.savePrompts !== next.savePrompts && {
      savePrompts: next.savePrompts,
    }),
  };
}

export function readScenario(value: unknown): FixtureScenario {
  if (value === undefined) return 'ready';
  return typeof value === 'string' && Object.hasOwn(fixtureScenarios, value)
    ? (value as FixtureScenario)
    : 'host-unavailable';
}

export function reviewAction(
  expiresAt: number | undefined,
  hasSample: boolean,
  now: number,
): 'save' | 'update' | undefined {
  if (expiresAt === undefined || now >= expiresAt) return;
  return hasSample ? 'update' : 'save';
}
