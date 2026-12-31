import { createRoot } from 'react-dom/client';
import { App } from './App.tsx';
import { firstLanguage, loadLanguage } from './languages/index.ts';
import './styles/theme.css';
import './styles/layout.css';
import './styles/parts.css';
import './styles/code.css';

await loadLanguage(firstLanguage());
createRoot(document.getElementById('root')!).render(<App />);
