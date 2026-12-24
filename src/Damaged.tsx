import { useEffect, useRef } from 'react';
import { api, Damaged, formatDate } from './api';
import { Button, Dialog } from './ui';
import { t } from './words';

/** Says that a file with picks and stars was damaged, and where it is kept. Only OK counts as read: a click
 *  beside it does nothing, and Esc (the page's key handler) only puts it off until Gazou is opened again. */
export function DamagedDialog({ files, onRead, onError }: { files: Damaged[]; onRead: () => void; onError: (e: unknown) => void }) {
  // No button has the focus, so a key meant for the picture behind can't press one.
  const text = useRef<HTMLDivElement>(null);
  useEffect(() => { text.current?.focus(); }, []);
  const many = files.length > 1;
  return (
    <Dialog title={many ? t('Some of your picks and stars were damaged') : t('Your picks and stars were damaged')} onCancel={() => {}} actions={<>
      <Button variant="ghost" icon="folder" onClick={() => api.showInFolder(files[files.length - 1].path).catch(onError)}>{many ? t('Show the newest') : t('Show the file')}</Button>
      <span className="gz-spacer" />
      <Button variant="primary" onClick={onRead}>{t('OK')}</Button>
    </>}>
      <div ref={text} tabIndex={-1} className="app-damaged">
        <p>{t("Gazou couldn't read the file they were in, so it began a new one. Picks and stars from before that aren't shown any more. Your pictures are as they were.")}</p>
        <p>{many ? t('The damaged files are kept. Whoever helps you with Gazou may be able to get something back from them:') : t('The damaged file is kept. Whoever helps you with Gazou may be able to get something back from it:')}</p>
        {files.map((d) => (
          <p key={d.path}>
            <span className="app-damaged-path">{d.path}</span>
            {d.written > 0 && <span className="app-damaged-date">{t('Last saved {date}', { date: formatDate(d.written) })}</span>}
          </p>
        ))}
      </div>
    </Dialog>
  );
}
