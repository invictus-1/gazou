import { useCallback, useEffect, useRef, useState } from 'react';
import { api, ProblemLog } from './api';
import { Button, Dialog } from './ui';
import { Switch } from './Settings';
import { language, t, tn } from './words';

/** "2026-12-12 16:40" as "12 Dec 16:40". */
function told(when: string) {
  const [y, m, d] = when.split(/\D/).map(Number);
  if (language() !== 'en') return new Date(when.replace(' ', 'T')).toLocaleString(language(), { day: 'numeric', month: 'short', hour: 'numeric', minute: '2-digit' });
  return `${new Date(y, m - 1, d).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' })} ${when.slice(11)}`;
}

/** The problem log (src-tauri/src/problems.rs): what it holds, the report to copy, and switching it off. */
export function ProblemsDialog({ onClose }: { onClose: () => void }) {
  const [log, setLog] = useState<ProblemLog | null>(null);
  const [said, setSaid] = useState('');
  /** The file couldn't be emptied or switched off, so it would be wrong to act as if it was. */
  const [stuck, setStuck] = useState(false);
  const status = useRef<HTMLSpanElement>(null);
  const read = useCallback(() => api.problemLog().then(setLog).catch(() => {}), []);
  useEffect(() => { read(); }, [read]);

  const change = async (asked: Promise<boolean>, after: string, leaves = false) => {
    const worked = await asked.catch(() => false);
    await read();
    setStuck(!worked);
    setSaid(worked ? after : '');
    if (leaves) status.current?.focus(); // the button is gone with the list
  };
  const copy = async () => {
    // What is on the screen, not what may have been added since.
    setSaid(await navigator.clipboard.writeText(log!.report).then(() => t('Copied.'), () => t("Couldn't copy it. Select the report instead.")));
  };

  const here = log?.keeper === 'here', some = !!log?.list.length;
  return (
    <Dialog title={t('Problems')} onCancel={onClose} actions={<>
      {some && <Button onClick={() => change(api.clearProblems(), t('Deleted.'), true)}>{t('Delete all')}</Button>}
      {some && <Button icon="copy" onClick={copy}>{t('Copy report')}</Button>}
      <span className="app-problems-said" role="status" tabIndex={-1} ref={status}>{said}</span>
      <span className="gz-spacer" />
      <Button variant="primary" autoFocus onClick={onClose}>{t('Done')}</Button>
    </>}>
      <div className="app-problems" tabIndex={0} role="group" aria-label={t('Problems')}>
        {stuck && <p className="app-set-bad" role="alert">{t("That didn't work, so nothing has changed. Another program may be using the file with the list. Wait a moment and try again.")}</p>}
        <p className="app-set-desc">{t("When something goes wrong, Gazou writes down what, in which part of it, and when, so it's easier to fix. It never writes down names of files or folders, what kind of picture it was or what it shows, or anything you type. The list stays on this PC, and Gazou removes entries older than 30 days. The same problem is written down only once in a few days, even if it happens more often.")}</p>
        {log && !some && (
          <p className="app-problems-none">{log.keeper === 'another' ? t('Another open Gazou window keeps the list. Look there, or close that window and open this page again.')
            : !here ? t("This Gazou writes nothing down. It runs as administrator, or can't write to its own folder in AppData.")
            : log.on ? t('The list is empty.') : t('Recording is off.')}</p>
        )}
        {some && (
          <>
            <ul className="app-problems-list">
              {log!.list.map((p, i) => (
                <li key={i}>
                  <div className="app-problems-head"><strong>{p.place}</strong><span>{told(p.when)}{p.times > 1 ? ` · ${tn(p.times, '{n} time||how often it happened', '{n} times||how often it happened')}` : ''}</span></div>
                  <p>{p.what}</p>
                  <p className="app-set-desc">{p.fix}</p>
                  <span className="app-problems-code">{[t('code {n}||the number of a problem', { n: p.code }), p.detail, p.spot, `Gazou ${p.version}`].filter(Boolean).join(' · ')}</span>
                </li>
              ))}
            </ul>
            <div>
              <div className="app-set-label">{t('Report')}</div>
              <div className="app-set-desc">{t('This is all that gets copied. Gazou never sends it: paste it wherever you ask for help.')}</div>
            </div>
            <pre className="app-problems-report" tabIndex={0} aria-label={t('The report')}>{log!.report}</pre>
          </>
        )}
        {here && (
          <div className="app-set-row">
            <div className="app-set-text">
              <div className="app-set-label">{t('Keep a list of problems')}</div>
              <div className="app-set-desc">{t('Turning it off also deletes the list.')}</div>
            </div>
            <div className="app-set-control"><Switch label={t('Keep a list of problems')} checked={log!.on} onChange={(v) => change(api.recordProblems(v), v ? t('Recording is on.') : t('Recording is off.'))} /></div>
          </div>
        )}
      </div>
    </Dialog>
  );
}
