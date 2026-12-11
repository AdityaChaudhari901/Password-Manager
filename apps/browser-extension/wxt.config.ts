import { defineConfig } from 'wxt';
import { FIXTURE_MATCHES, FIXTURE_PERMISSION } from './site-access';

export default defineConfig({
  modules: ['@wxt-dev/module-react'],
  webExt: { disabled: true },
  manifest: ({ mode }) => ({
    name: 'Password Manager — Development',
    incognito: 'not_allowed',
    ...(mode === 'development' && {
      permissions: ['storage', 'scripting'],
      optional_host_permissions: FIXTURE_PERMISSION.origins,
    }),
  }),
  hooks: {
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
      if (config.mode === 'development') return;
      for (let i = entries.length - 1; i >= 0; i -= 1) {
        if (
          entries[i]?.type === 'options' ||
          /(?:^|[\\/])(?:background|fixture\.content)\.ts$/.test(
            entries[i]?.inputPath ?? '',
          )
        ) {
          entries.splice(i, 1);
        }
      }
    },
  },
});
