import { useEffect, useRef, useState } from 'react';
import { type Language, LANGUAGES, t } from '../../languages/index.ts';
import { useWorkspace } from '../../state/workspace.ts';
import { Flag } from './Flag.tsx';

const ALL = Object.keys(LANGUAGES) as Language[];

/** The choice of the language, with a flag. Each one also has its own name, so everybody finds theirs. */
export function LanguageMenu() {
  const { language, setLanguage } = useWorkspace();
  const [isOpen, setIsOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!isOpen) return;
    box.current?.querySelector<HTMLElement>('[aria-checked=true]')?.focus();
    const onPress = (event: PointerEvent) => {
      if (!box.current?.contains(event.target as Node)) setIsOpen(false);
    };
    window.addEventListener('pointerdown', onPress);
    return () => window.removeEventListener('pointerdown', onPress);
  }, [isOpen]);

  const close = () => {
    setIsOpen(false);
    button.current?.focus();
  };
  const onKey = (event: React.KeyboardEvent) => {
    if (!isOpen) return;
    const items = [...box.current!.querySelectorAll<HTMLElement>('[role=menuitemradio]')];
    const now = items.indexOf(document.activeElement as HTMLElement);
    if (event.key === 'Escape') close();
    else if (event.key === 'Tab') return setIsOpen(false);
    else if (event.key === 'ArrowDown') items[(now + 1) % items.length]!.focus();
    else if (event.key === 'ArrowUp') items[(now + items.length - 1) % items.length]!.focus();
    else return;
    event.preventDefault();
  };

  return (
    <div className="languages" ref={box} onKeyDown={onKey}>
      <button ref={button} className="now" aria-haspopup="menu" aria-expanded={isOpen}
        aria-label={`${t('Language')}: ${t(LANGUAGES[language].title)}`} onClick={() => setIsOpen(!isOpen)}>
        <Flag language={language} />{LANGUAGES[language].own}
        <svg viewBox="0 0 8 5" width="8" height="5" aria-hidden="true"><path d="M.5.5 4 4 7.5.5" /></svg>
      </button>
      {isOpen && (
        <div className="menu" role="menu" aria-label={t('Language')}>
          {ALL.map((id) => {
            const { own, title } = LANGUAGES[id];
            return (
              <button key={id} role="menuitemradio" aria-checked={id === language} tabIndex={-1}
                onClick={() => { close(); void setLanguage(id); }}>
                <Flag language={id} /><span>{t(title)}</span>{t(title) !== own && <small lang={id}>{own}</small>}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
