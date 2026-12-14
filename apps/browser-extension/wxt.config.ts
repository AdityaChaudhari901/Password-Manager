import { type ConfigEnv, defineConfig } from 'wxt';
import { FIXTURE_MATCHES, FIXTURE_PERMISSION } from './site-access';

declare const process: {
  env: { PASSWORD_MANAGER_NATIVE_FIXTURE_HOST?: string };
};

function fixtureHost(env: ConfigEnv) {
  if (env.command !== 'build' || env.mode !== 'development') return '';
  const host = process.env.PASSWORD_MANAGER_NATIVE_FIXTURE_HOST;
  if (host === undefined) return '';
  if (
    !/^dev\.localfirst\.passwordmanager\.fill_[a-f0-9]{32}$/.test(host) ||
    host.trim() !== host ||
    !['chrome', 'edge'].includes(env.browser) ||
    env.manifestVersion !== 3
  )
    throw new Error(
      'Use a fresh synthetic native host name and a Chromium MV3 build.',
    );
  return host;
}

export default defineConfig({
  modules: ['@wxt-dev/module-react'],
  webExt: { disabled: true },
  vite: (env) => ({
    define: {
      'import.meta.env.PASSWORD_MANAGER_NATIVE_FIXTURE_HOST': JSON.stringify(
        fixtureHost(env),
      ),
    },
  }),
  manifest: (env) => ({
    name: 'Password Manager — Development',
    incognito: 'not_allowed',
    ...(env.mode === 'development' && {
      permissions: [
        'storage',
        'scripting',
        ...(fixtureHost(env) ? ['nativeMessaging'] : []),
      ],
      optional_host_permissions: FIXTURE_PERMISSION.origins,
    }),
  }),
  hooks: {
    'config:resolved': ({ config }) => {
      if (fixtureHost(config))
        config.outDir = config.outDir.replace(
          /([\\/])[^\\/]+$/,
          `$1native-fixture$1${config.browser}-mv3`,
        );
    },
    'build:manifestGenerated': ({ config }, manifest) => {
      if (config.mode !== 'development') return;
      // WXT infers required hosts for runtime scripts. The fixture uses the popup grant.
      const remaining = manifest.host_permissions?.filter(
        (host: string) => !FIXTURE_MATCHES.includes(host),
      );
      if (remaining?.length) manifest.host_permissions = remaining;
      else delete manifest.host_permissions;
    },
    'entrypoints:found': ({ config }, entries) => {
      const includeEnrollment = fixtureHost(config);
      for (let i = entries.length - 1; i >= 0; i -= 1) {
        const inputPath = entries[i]?.inputPath ?? '';
        if (
          (!includeEnrollment &&
            /(?:^|[\\/])fixture-enrollment\.html$/.test(inputPath)) ||
          (includeEnrollment && entries[i]?.type === 'options') ||
          (config.mode !== 'development' &&
            (entries[i]?.type === 'options' ||
              /(?:^|[\\/])(?:background|fixture\.content)\.ts$/.test(
                inputPath,
              )))
        ) {
          entries.splice(i, 1);
        }
      }
    },
  },
});
