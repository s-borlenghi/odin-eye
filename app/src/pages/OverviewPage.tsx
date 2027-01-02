import type { Overview, Section } from '../api.ts';
import { Card } from '../components/shared/Card.tsx';
import { chooseLesson } from '../guide/progress.ts';
import { t, tell } from '../languages/index.ts';
import { buildDate, count, hex, size } from '../lib/format.ts';
import { useProgram } from '../state/workspace.ts';

const LEVELS = { warning: 'Warning', look: 'Look closer', note: 'Good to know' };

export function OverviewPage() {
  const { overview, full, goTo, chooseFile, show, exportNotes, importNotes } = useProgram();
  const { signs, sections, problems, start, main } = overview;
  // Nearly every program has some of these, so they do not stand in the way.
  const notes = signs.filter(({ level }) => level === 'note');
  const first = signs.filter(({ level }) => level !== 'note');
  const explainSigns = () => {
    chooseLesson('signs');
    show({ page: 'guide' });
  };
  return (
    <div className="scroll">
      {problems.map((problem) => <div key={problem} className="notice">{tell(problem)}</div>)}
      <Card title={overview.name} action={
        <div className="buttons">
          <button title="Ctrl+O" onClick={() => void chooseFile()}>{t('Open another')}</button>
          {main !== null
            ? <button className="main" onClick={() => void goTo(main)}>{t('Show main')}</button>
            : start !== null && <button className="main" onClick={() => void goTo(start)}>{t('Show the start')}</button>}
        </div>}>
        <div className="stats">
          <Stat value={overview.machine} label={t(overview.isLibrary ? '{bits}-bit library for {system}' : '{bits}-bit program for {system}', { bits: overview.addressSize * 8, system: overview.system })} />
          <Stat value={size(overview.size)} label={t('file size')} />
          <Stat value={count(overview.functions)} label={t('functions')} />
          <Stat value={count(overview.imports)} label={t('imports from {count} libraries', { count: overview.libraries })} />
        </div>
        <dl>
          <dt>{t('Path')}</dt><dd>{overview.path}</dd>
          <dt>SHA-256</dt><dd className="mono">{overview.sha256}</dd>
          {overview.system === 'Windows' && <><dt>{t('Signature')}</dt><dd>{signature(overview)}</dd>
            <dt>{t('Built')}</dt><dd>{buildDate(overview.time)}</dd></>}
          {start !== null && !overview.isLibrary && <>
            <dt>{t('Main function')}</dt>
            <dd>{main === null
              ? t('not found for certain: the code at the start leads to it')
              : <><span className="mono">{full(main)}</span> <span className="muted">{t('Here the code of the author starts. The compiler added what runs before.')}</span></>}</dd>
          </>}
          <dt>{t('Start address')}</dt>
          <dd className="mono">{start === null ? t('none') : <button className="link" onClick={() => void goTo(start)}>{full(start)}</button>}</dd>
          <dt>{t('Image base')}</dt><dd className="mono">{full(0)}</dd>
        </dl>
      </Card>
      <Card title={t('Signs')} action={<button onClick={explainSigns}>{t('What does this mean?')}</button>}>
        <p className="muted">{t('Reasons to look closer, not proof. Honest programs do many of these things too.')}</p>
        {first.length === 0 && <p>{t('Nothing unusual was found. That does not mean that the file is safe.')}</p>}
        <SignList signs={first} />
        {notes.length > 0 && <details>
          <summary>{t('Good to know')} <small>{count(notes.length)}</small></summary>
          <SignList signs={notes} />
        </details>}
      </Card>
      <Card title={t('Names and comments')} action={
        <div className="buttons">
          <button onClick={() => void importNotes()}>{t('Import…')}</button>
          <button onClick={() => void exportNotes()}>{t('Export…')}</button>
        </div>}>
        <p className="muted">{t('What you write is kept on this computer. Export it to have a copy or to give it to others: the file holds your names and comments and the SHA-256 of the program, but no file names or folders. An import adds to yours and replaces nothing.')}</p>
      </Card>
      <Card title={t('Sections')}>
        <table>
          <thead><tr><th>{t('Name')}</th><th>{t('Address')}</th><th>{t('In memory')}</th><th>{t('In the file')}</th><th>{t('Rights')}</th><th>{t('Randomness')}</th></tr></thead>
          <tbody>{sections.map((section, place) => <SectionRow key={place} section={section} />)}</tbody>
        </table>
      </Card>
    </div>
  );
}

function SignList({ signs }: { signs: Overview['signs'] }) {
  if (signs.length === 0) return null;
  return (
    <ul className="signs">
      {signs.map((sign) => (
        <li key={sign.title} className={sign.level}>
          <span className="tag">{t(LEVELS[sign.level])}</span>
          <div>
            <strong>{t(sign.title)}</strong>
            <p className="muted">{t(sign.reason)}</p>
            <p className="mono">{sign.found.join(', ')}</p>
          </div>
        </li>
      ))}
    </ul>
  );
}

function signature({ isSigned, signer }: Overview) {
  if (!isSigned) return t('none in the file');
  if (signer === null) return t('the signer cannot be read');
  return t('{name} (not checked: anyone can copy a signature)', { name: signer });
}

function Stat({ value, label }: { value: string; label: string }) {
  return <div className="stat"><strong>{value}</strong><span>{label}</span></div>;
}

function SectionRow({ section }: { section: Section }) {
  const { full, show } = useProgram();
  const { name, address, memorySize, filePosition, fileSize, rights, randomness } = section;
  return (
    <tr>
      <td><button className="link" disabled={fileSize === 0}
        onClick={() => show({ page: 'bytes', position: filePosition })}>{name || t('(no name)')}</button></td>
      <td>{full(address)}</td>
      <td>{hex(memorySize)}</td>
      <td>{hex(fileSize)}</td>
      <td className={rights.includes('w') && rights.includes('x') ? 'bad' : ''}>{rights}</td>
      <td title={t('Close to 8 means packed or encrypted')}>
        {randomness === null ? t('not read') : <>
          <meter min={0} max={8} high={7.2} value={randomness} /> {randomness.toFixed(1)}
        </>}
      </td>
    </tr>
  );
}
