export const FIXTURE_ORIGIN = 'http://127.0.0.1:4174';
export const FIXTURE_PERMISSION = { origins: [`${FIXTURE_ORIGIN}/*`] };
const identifierPath = '/identifier';
export const FIXTURE_ROUTES = ['/login', '/signup', identifierPath];
export const FIXTURE_MATCHES = FIXTURE_ROUTES.map(
  (route) => FIXTURE_ORIGIN + route,
);

export type SiteMode = 'disabled' | 'enabled' | 'blocked';

export function isFixtureIdentifier(url: string): boolean {
  return url === FIXTURE_ORIGIN + identifierPath;
}

export interface SiteAccess {
  read(): Promise<unknown>;
  write(mode: SiteMode): Promise<void>;
  hasGrant(): Promise<boolean>;
  requestGrant(): Promise<boolean>;
  removeGrant(): Promise<boolean>;
  serialize<T>(change: () => Promise<T>): Promise<T>;
}

export function isEnabledFixture(
  url: string,
  mode: SiteMode,
  development: boolean,
): boolean {
  if (!development || mode !== 'enabled') return false;
  const target = URL.parse(url);
  return (
    !!target &&
    target.protocol === 'http:' &&
    target.origin === FIXTURE_ORIGIN &&
    !target.username &&
    !target.password &&
    !target.search &&
    FIXTURE_ROUTES.includes(target.pathname) &&
    (target.pathname !== identifierPath || isFixtureIdentifier(url))
  );
}

export async function readMode(access: SiteAccess): Promise<SiteMode> {
  const preference = await access.read();
  if (preference === 'blocked') return 'blocked';
  return preference === 'enabled' && (await access.hasGrant())
    ? 'enabled'
    : 'disabled';
}

export async function enableFixture(
  access: SiteAccess,
  current: SiteMode,
): Promise<boolean> {
  // Chromium requires this call to begin in the popup's user-gesture handler.
  if (current !== 'disabled' || !(await access.requestGrant())) return false;
  return access.serialize(async () => {
    let enabled = false;
    try {
      if ((await access.read()) === 'blocked' || !(await access.hasGrant()))
        return false;
      await access.write('enabled');
      enabled = true;
      return true;
    } finally {
      if (!enabled) await removeFixtureGrant(access);
    }
  });
}

export async function restrictFixture(
  access: SiteAccess,
  mode: 'blocked' | 'disabled',
): Promise<void> {
  await access.serialize(async () => {
    try {
      await access.write(mode);
    } finally {
      await removeFixtureGrant(access);
    }
  });
}

async function removeFixtureGrant(access: SiteAccess): Promise<void> {
  if (!(await access.removeGrant()) && (await access.hasGrant())) {
    throw new Error('The browser retained the fixture permission');
  }
}
