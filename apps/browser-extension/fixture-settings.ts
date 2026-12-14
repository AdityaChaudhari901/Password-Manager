import { browser } from 'wxt/browser';
import { type FixturePreferences, readScenario } from './fixture-preview';
import { FIXTURE_PERMISSION, type SiteAccess } from './site-access';

export const fixtureModeKey = 'syntheticSiteMode';
export const fixtureScenarioKey = 'syntheticPreviewScenario';
export const savePromptsKey = 'syntheticSavePrompts';

export const fixtureAccess: SiteAccess = {
  async read() {
    const values = await browser.storage.local.get(fixtureModeKey);
    return values[fixtureModeKey];
  },
  write: (mode) => browser.storage.local.set({ [fixtureModeKey]: mode }),
  hasGrant: () => browser.permissions.contains(FIXTURE_PERMISSION),
  requestGrant: () => browser.permissions.request(FIXTURE_PERMISSION),
  removeGrant: () => browser.permissions.remove(FIXTURE_PERMISSION),
  serialize: (change) => navigator.locks.request(fixtureModeKey, change),
};

export async function readFixturePreferences(): Promise<FixturePreferences> {
  const settings = await browser.storage.local.get([
    fixtureScenarioKey,
    savePromptsKey,
  ]);
  return {
    scenario: readScenario(settings[fixtureScenarioKey]),
    savePrompts:
      settings[savePromptsKey] === undefined ||
      settings[savePromptsKey] === true,
  };
}

export function writeFixturePreferences(
  changes: Partial<FixturePreferences>,
): Promise<FixturePreferences> {
  return fixtureAccess.serialize(async () => {
    const settings = {
      ...(changes.scenario !== undefined && {
        [fixtureScenarioKey]: changes.scenario,
      }),
      ...(changes.savePrompts !== undefined && {
        [savePromptsKey]: changes.savePrompts,
      }),
    };
    if (Object.keys(settings).length) await browser.storage.local.set(settings);
    return readFixturePreferences();
  });
}

export async function setSavePrompts(enabled: boolean): Promise<void> {
  await writeFixturePreferences({ savePrompts: enabled });
}
