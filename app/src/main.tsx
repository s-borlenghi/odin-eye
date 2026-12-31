import { createRoot } from 'react-dom/client';
import { App } from './App.tsx';
import './styles/theme.css';
import './styles/layout.css';
import './styles/parts.css';
import './styles/code.css';

createRoot(document.getElementById('root')!).render(<App />);
