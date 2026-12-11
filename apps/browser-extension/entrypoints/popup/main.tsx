import { createRoot } from 'react-dom/client';

const root = document.getElementById('root');
if (root) {
  const popup = createRoot(root);
  if (import.meta.env.MODE === 'development') {
    void import('./fixture-popup').then(({ FixturePopup }) => {
      popup.render(<FixturePopup />);
    });
  } else {
    popup.render(
      <main>
        <h1>Password Manager</h1>
        <p>Browser extension development build · Synthetic testing only</p>
      </main>,
    );
  }
}
