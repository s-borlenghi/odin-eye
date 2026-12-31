import { useWorkspace } from '../workspace.ts';

const HELP: Partial<Record<string, string>> = {
  code: 'Enter follow · Space next view · N name · ; comment · Alt+Left back',
  bytes: 'Go to an address with Ctrl+G',
};

/** The bar below every page: what is going on, and which file is open. */
export function StatusBar() {
  const { overview, busy, view } = useWorkspace();
  return (
    <footer>
      <p role="status">{busy || (overview ? overview.name : 'No file is open.')}</p>
      {busy ? <div className="bar"><div /></div> : overview && <>
        <span>{HELP[view.page]}</span>
        <span className="tag">{overview.machine}</span>
      </>}
      <span className="tag safe" title="The file is only read. Nothing in it is run.">read only</span>
    </footer>
  );
}
