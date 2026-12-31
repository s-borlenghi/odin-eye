import { useEffect } from 'react';
import { Sidebar } from './components/Sidebar.tsx';
import { StatusBar } from './components/StatusBar.tsx';
import { Titlebar } from './components/Titlebar.tsx';
import { tell } from './languages/index.ts';
import { isShortcut } from './lib/system.ts';
import { AssistantPage } from './pages/AssistantPage.tsx';
import { BytesPage } from './pages/BytesPage.tsx';
import { CodePage } from './pages/CodePage.tsx';
import { GuidePage } from './pages/GuidePage.tsx';
import { ListPage } from './pages/ListPage.tsx';
import { OverviewPage } from './pages/OverviewPage.tsx';
import { SearchPage } from './pages/SearchPage.tsx';
import { WelcomePage } from './pages/WelcomePage.tsx';
import { useNewWorkspace, type PageName, WorkspaceProvider } from './workspace.ts';

export function App() {
  const workspace = useNewWorkspace();
  const { overview, view, problem, goBack, goForward, chooseFile } = workspace;

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.altKey && event.key === 'ArrowLeft') goBack();
      else if (event.altKey && event.key === 'ArrowRight') goForward();
      else if (isShortcut(event, 'o')) void chooseFile();
      else return;
      event.preventDefault();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [goBack, goForward, chooseFile]);

  return (
    <WorkspaceProvider value={workspace}>
      <Titlebar />
      <Sidebar />
      <main>
        {problem && <div className="notice error" role="alert">{tell(problem)}</div>}
        {/* Another file means new pages: nothing of the old one may stay. */}
        {view.page === 'guide' ? <GuidePage />
          : overview ? <Page key={overview.sha256} page={view.page} /> : <WelcomePage />}
      </main>
      <StatusBar />
    </WorkspaceProvider>
  );
}

function Page({ page }: { page: Exclude<PageName, 'guide'> }) {
  switch (page) {
    case 'overview': return <OverviewPage />;
    case 'code': return <CodePage />;
    case 'texts': case 'imports': case 'exports': return <ListPage key={page} list={page} />;
    case 'search': return <SearchPage />;
    case 'bytes': return <BytesPage />;
    case 'assistant': return <AssistantPage />;
  }
}
