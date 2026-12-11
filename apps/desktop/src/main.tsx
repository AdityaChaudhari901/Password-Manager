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
    app.render(
      <main>
        <h1>Password Manager</h1>
        <p>Desktop app development build · Synthetic testing only</p>
      </main>,
    );
  }
}
