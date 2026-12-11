import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

export default defineConfig(({ command, isPreview }) => ({
  plugins: [react()],
  define: { __DESKTOP_PREVIEW__: command === 'serve' && !isPreview },
  server: { host: '127.0.0.1', port: 1420, strictPort: true },
}));
