import { useEffect } from 'react';
import { ContextMenu } from './components/frame/ContextMenu.tsx';
import { PracticePanel } from './components/frame/PracticePanel.tsx';
import { Sidebar } from './components/frame/Sidebar.tsx';
import { StatusBar } from './components/frame/StatusBar.tsx';
import { Titlebar } from './components/frame/Titlebar.tsx';
import { t, tell } from './languages/index.ts';
import { isBrowserKey } from './lib/browser.ts';
import { showWidths } from './lib/panels.ts';
import { isShortcut, systemOf } from './lib/system.ts';
import { BytesPage } from './pages/BytesPage.tsx';
import { CodePage } from './pages/CodePage.tsx';
import { ComparePage } from './pages/ComparePage.tsx';
import { DebuggerPage } from './pages/DebuggerPage.tsx';
import { EmulatorPage } from './pages/EmulatorPage.tsx';
import { GuidePage } from './pages/GuidePage.tsx';
import { ListPage } from './pages/ListPage.tsx';
import { OverviewPage } from './pages/OverviewPage.tsx';
import { SearchPage } from './pages/SearchPage.tsx';
import { TutorialPage } from './pages/TutorialPage.tsx';
import { WelcomePage } from './pages/WelcomePage.tsx';
import { useNewWorkspace, type PageName, WorkspaceProvider } from './state/workspace.ts';

showWidths();
const SYSTEM = systemOf(navigator.userAgent);
const isFind = (event: KeyboardEvent) => isBrowserKey(event, SYSTEM) && isShortcut(event, 'f');

export function App() {
  const workspace = useNewWorkspace();
  const { overview, view, problem, goBack, goForward, chooseFile, report } = workspace;

  useEffect(() => {
    const isAsking = () => !!document.querySelector('dialog[open]');
    const onKey = (event: KeyboardEvent) => {
      if (isBrowserKey(event, SYSTEM)) event.preventDefault();
      // An open dialog comes first.
      if (isAsking()) return;
      if (event.altKey && event.key === 'ArrowLeft') goBack();
      else if (event.altKey && event.key === 'ArrowRight') goForward();
      else if (isShortcut(event, 'o')) void chooseFile();
      else if (isFind(event)) document.querySelector<HTMLInputElement>('.filter input')?.select();
      else return;
      event.preventDefault();
    };
    /** The two buttons at the side of many mice. */
    const onButton = (event: MouseEvent) => {
      if (isAsking() || (event.button !== 3 && event.button !== 4)) return;
      event.preventDefault();
      if (event.button === 3) goBack(); else goForward();
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('mouseup', onButton);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('mouseup', onButton);
    };
  }, [goBack, goForward, chooseFile]);

  return (
    <WorkspaceProvider value={workspace}>
      <Titlebar />
      <Sidebar />
      <main>
        {problem && <div className="notice error" role="alert">
          <span>{tell(problem)}</span>
          <button className="link" onClick={() => report('')}>{t('Close')}</button>
        </div>}
        {/* Another file means new pages: nothing of the old one may stay. */}
        {view.page === 'guide' ? <GuidePage /> : view.page === 'tutorial' ? <TutorialPage />
          : overview && view.page !== 'home' ? <Page key={overview.sha256} page={view.page} /> : <WelcomePage />}
        {workspace.practice.isOpen && view.page !== 'tutorial' && <PracticePanel />}
      </main>
      <StatusBar />
      <ContextMenu />
    </WorkspaceProvider>
  );
}

function Page({ page }: { page: Exclude<PageName, 'guide' | 'tutorial' | 'home'> }) {
  switch (page) {
    case 'overview': return <OverviewPage />;
    case 'code': return <CodePage />;
    case 'compare': return <ComparePage />;
    case 'emulator': return <EmulatorPage />;
    case 'debugger': return <DebuggerPage />;
    case 'texts': case 'imports': case 'exports': return <ListPage key={page} list={page} />;
    case 'search': return <SearchPage />;
    case 'bytes': return <BytesPage />;
  }
}
