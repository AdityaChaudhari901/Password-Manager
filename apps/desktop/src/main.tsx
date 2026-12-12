/// <reference types="vite/client" />
import { createRoot } from 'react-dom/client';

declare const __DESKTOP_PREVIEW__: boolean;

const root = document.getElementById('root');
if (root) {
  const app = createRoot(root);
  if (__DESKTOP_PREVIEW__) {
    import('./preview').then(({ DesktopPreview }) => {
      app.render(<DesktopPreview />);
    });
  } else {
    import('./sample-vault').then(({ SampleVault }) => {
      app.render(<SampleVault />);
    });
  }
}
