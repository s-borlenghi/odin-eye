import type { Section } from '../api.ts';
import { Card } from '../components/Card.tsx';
import { chooseLesson } from '../guide/progress.ts';
import { buildDate, count, hex, size } from '../lib/format.ts';
import { useProgram } from '../workspace.ts';

const LEVELS = { warning: 'Warning', look: 'Look closer', note: 'Good to know' };

export function OverviewPage() {
  const { overview, full, goTo, chooseFile, show } = useProgram();
  const { signs, sections, problems, start } = overview;
  const explainSigns = () => {
    chooseLesson('signs');
    show({ page: 'guide' });
  };
  return (
    <div className="scroll">
      {problems.map((problem) => <div key={problem} className="notice">{problem}</div>)}
      <Card title={overview.name} action={
        <div className="buttons">
          <button title="Ctrl+O" onClick={() => void chooseFile()}>Open another</button>
          {start !== null && <button className="main" onClick={() => void goTo(start)}>Show the start</button>}
        </div>}>
        <div className="stats">
          <Stat value={overview.machine} label={`${overview.addressSize * 8}-bit ${overview.isLibrary ? 'library' : 'program'}`} />
          <Stat value={size(overview.size)} label="file size" />
          <Stat value={count(overview.functions)} label="functions" />
          <Stat value={count(overview.imports)} label={`imports from ${overview.libraries} libraries`} />
        </div>
        <dl>
          <dt>Path</dt><dd>{overview.path}</dd>
          <dt>SHA-256</dt><dd className="mono">{overview.sha256}</dd>
          <dt>Built</dt><dd>{buildDate(overview.time)}</dd>
          <dt>Image base</dt><dd className="mono">{full(0)}</dd>
          <dt>Start address</dt><dd className="mono">{start === null ? 'none' : full(start)}</dd>
        </dl>
      </Card>
      <Card title="Signs" action={<button onClick={explainSigns}>What does this mean?</button>}>
        <p className="muted">Reasons to look closer, not proof. Honest programs do many of these things too.</p>
        {signs.length === 0 && <p>Nothing unusual was found. That does not mean that the file is safe.</p>}
        <ul className="signs">
          {signs.map((sign) => (
            <li key={sign.title} className={sign.level}>
              <span className="tag">{LEVELS[sign.level]}</span>
              <div>
                <strong>{sign.title}</strong>
                <p className="muted">{sign.reason}</p>
                <p className="mono">{sign.found.join(', ')}</p>
              </div>
            </li>
          ))}
        </ul>
      </Card>
      <Card title="Sections">
        <table>
          <thead><tr><th>Name</th><th>Address</th><th>In memory</th><th>In the file</th><th>Rights</th><th>Randomness</th></tr></thead>
          <tbody>{sections.map((section, place) => <SectionRow key={place} section={section} />)}</tbody>
        </table>
      </Card>
    </div>
  );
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
        onClick={() => show({ page: 'bytes', position: filePosition })}>{name || '(no name)'}</button></td>
      <td>{full(address)}</td>
      <td>{hex(memorySize)}</td>
      <td>{hex(fileSize)}</td>
      <td className={rights.includes('w') && rights.includes('x') ? 'bad' : ''}>{rights}</td>
      <td title="Close to 8 means packed or encrypted">
        {randomness === null ? 'not read' : <>
          <meter min={0} max={8} high={7.2} value={randomness} /> {randomness.toFixed(1)}
        </>}
      </td>
    </tr>
  );
}
