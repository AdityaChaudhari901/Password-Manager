import { createRoot } from 'react-dom/client';

const root = document.getElementById('root');
if (root) {
  createRoot(root).render(
    <main>
      <h1>Password Manager</h1>
      <p>Desktop app development build · Synthetic testing only</p>
    </main>,
  );
}
