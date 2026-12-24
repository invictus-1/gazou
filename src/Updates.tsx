import { useCallback, useEffect, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { getVersion } from '@tauri-apps/api/app';
import { api, errText, formatBytes, UpdateInfo } from './api';
import { Button, Dialog, Icon } from './ui';
import { language, t } from './words';

const AUTO_KEY = 'gazou.autoUpdate';
const LAST_KEY = 'gazou.lastUpdateCheck';
const DAY = 24 * 60 * 60 * 1000;

export const autoUpdateOn = () => localStorage.getItem(AUTO_KEY) !== 'false';
export const setAutoUpdate = (on: boolean) => localStorage.setItem(AUTO_KEY, String(on));

type Phase =
  | { kind: 'checking' }
  | { kind: 'error'; text: string }
  | { kind: 'result'; info: UpdateInfo }
  | { kind: 'downloading'; info: UpdateInfo; done: number; total: number }
  | { kind: 'installing'; info: UpdateInfo }
  | { kind: 'failed'; info: UpdateInfo; text: string };

/** Release notes are Markdown; show them as tidy plain text. */
function plainNotes(md: string) {
  return md
    .replace(/\r/g, '')
    .split('\n')
    .map((l) => l.replace(/^#{1,6}\s*/, '').replace(/^\s*[-*]\s+/, '• ').replace(/\*\*(.+?)\*\*/g, '$1').replace(/`([^`]+)`/g, '$1'))
    .join('\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

function released(iso: string | null) {
  if (!iso) return '';
  const d = new Date(iso);
  return isNaN(+d) ? '' : d.toLocaleDateString(language() === 'en' ? undefined : language(), { year: 'numeric', month: 'short', day: 'numeric' });
}

/**
 * The "Check for updates" page. `beforeInstall` lets the app ask about unsaved edits first;
 * it calls `go` only if it is fine for Gazou to close.
 */
export function UpdatesDialog({ onClose, beforeInstall }: { onClose: () => void; beforeInstall: (go: () => void) => void }) {
  const [phase, setPhase] = useState<Phase>({ kind: 'checking' });
  const [version, setVersion] = useState('');
  const [auto, setAuto] = useState(autoUpdateOn);
  const live = useRef(true);
  useEffect(() => () => { live.current = false; }, []);

  const check = useCallback(async () => {
    setPhase({ kind: 'checking' });
    try {
      const info = await api.checkUpdate();
      localStorage.setItem(LAST_KEY, String(Date.now()));
      if (live.current) setPhase({ kind: 'result', info });
    } catch (e) {
      if (live.current) setPhase({ kind: 'error', text: errText(e) });
    }
  }, []);

  useEffect(() => { getVersion().then(setVersion).catch(() => {}); check(); }, [check]);

  async function download(info: UpdateInfo) {
    if (!info.asset) return;
    setPhase({ kind: 'downloading', info, done: 0, total: info.asset.size });
    const stop = await listen<{ done: number; total: number }>('update-progress', (e) => {
      if (live.current) setPhase((p) => (p.kind === 'downloading' ? { ...p, done: e.payload.done, total: e.payload.total || p.total } : p));
    });
    try {
      const path = await api.downloadUpdate(info.asset.url, info.asset.name);
      stop();
      if (!live.current) return;
      beforeInstall(async () => {
        setPhase({ kind: 'installing', info });
        try { await api.installUpdate(path); } catch (e) { setPhase({ kind: 'failed', info, text: errText(e) }); }
      });
    } catch (e) {
      stop();
      if (live.current) setPhase({ kind: 'failed', info, text: errText(e) });
    }
  }

  const toggleAuto = () => {
    const next = !auto;
    setAuto(next);
    setAutoUpdate(next);
  };

  const busy = phase.kind === 'downloading' || phase.kind === 'installing';
  const info = 'info' in phase ? phase.info : null;
  const newer = !!info?.newer;

  let body: React.ReactNode;
  if (phase.kind === 'checking') {
    body = <div className="app-update-status"><span className="app-update-spin" />{t('Checking GitHub for a newer version…')}</div>;
  } else if (phase.kind === 'error') {
    body = <div className="app-update-status app-update-bad"><Icon name="alert" />{phase.text}</div>;
  } else if (info && !newer) {
    body = (
      <div className="app-update-status app-update-good">
        <Icon name="check" />
        <div><strong>{t("You're up to date.")}</strong><br />{info.latest ? t('Gazou {version} is the newest version.', { version: info.current }) : t('No releases have been published yet.')}</div>
      </div>
    );
  } else if (info) {
    const notes = plainNotes(info.notes);
    body = (
      <>
        <div className="app-update-head">
          <strong>{t('Gazou {version} is available', { version: info.latest! })}</strong>
          <span>{released(info.published) ? t('You have {version} · released {date}||the date is the one of the newer version', { version: info.current, date: released(info.published) }) : t('You have {version}', { version: info.current })}</span>
        </div>
        {notes && <div className="app-update-notes">{notes}</div>}
        {!info.asset && <div className="app-update-status app-update-bad"><Icon name="alert" />{t('This release has no installer attached. Get it from GitHub instead.')}</div>}
        {phase.kind === 'downloading' && (
          <div className="app-update-meter">
            <div className="app-update-track"><div className="app-update-fill" style={{ width: `${phase.total ? Math.min(100, (phase.done / phase.total) * 100) : 0}%` }} /></div>
            <span>{t('{done} of {total}||how much is downloaded', { done: formatBytes(phase.done), total: formatBytes(phase.total) })}</span>
          </div>
        )}
        {phase.kind === 'installing' && <div className="app-update-status"><span className="app-update-spin" />{t('Starting the update. Gazou will close and reopen.')}</div>}
        {phase.kind === 'failed' && <div className="app-update-status app-update-bad"><Icon name="alert" />{phase.text}</div>}
      </>
    );
  }

  return (
    <Dialog title={t('Updates')} onCancel={() => { if (!busy) onClose(); }} actions={<>
      <label className="app-update-auto">
        <input type="checkbox" checked={auto} onChange={toggleAuto} />
        {t('Check automatically')}
      </label>
      <span className="gz-spacer" />
      {info && <Button variant="ghost" icon="external" disabled={busy} onClick={() => api.openRepoPage(info.page)}>GitHub</Button>}
      {newer && info?.asset ? (
        <Button variant="primary" icon="download" autoFocus disabled={busy} onClick={() => download(info)}>
          {phase.kind === 'failed' ? t('Try again') : phase.kind === 'downloading' ? t('Downloading…') : t('Install {version}', { version: info.latest! })}
        </Button>
      ) : phase.kind === 'error' ? (
        <Button variant="primary" autoFocus onClick={check}>{t('Try again')}</Button>
      ) : (
        <Button variant="primary" autoFocus disabled={phase.kind === 'checking'} onClick={onClose}>{t('Done')}</Button>
      )}
    </>}>
      <div className="app-update">
        <div className="app-update-version">Gazou {version || '…'}</div>
        {body}
      </div>
    </Dialog>
  );
}

/** Once a day, quietly checks for a newer release and calls `found` if there is one. */
export function useAutoUpdateCheck(found: (latest: string) => void) {
  useEffect(() => {
    if (!autoUpdateOn()) return;
    const last = Number(localStorage.getItem(LAST_KEY) || 0);
    if (Date.now() - last < DAY) return;
    const t = window.setTimeout(async () => {
      try {
        const info = await api.checkUpdate();
        localStorage.setItem(LAST_KEY, String(Date.now()));
        if (info.newer && info.latest) found(info.latest);
      } catch { /* offline: try again next launch */ }
    }, 4000);
    return () => clearTimeout(t);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
}
