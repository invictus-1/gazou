import { useEffect, useRef } from 'react';
import { api, Damaged, formatDate } from './api';
import { Button, Dialog } from './ui';

/** Says that a file with picks and stars was damaged, and where it is kept. Only OK counts as read: a click
 *  beside it does nothing, and Esc (the page's key handler) only puts it off until Gazou is opened again. */
export function DamagedDialog({ files, onRead, onError }: { files: Damaged[]; onRead: () => void; onError: (e: unknown) => void }) {
  // No button has the focus, so a key meant for the picture behind can't press one.
  const text = useRef<HTMLDivElement>(null);
  useEffect(() => { text.current?.focus(); }, []);
  const many = files.length > 1;
  return (
    <Dialog title={many ? 'Some of your picks and stars were damaged' : 'Your picks and stars were damaged'} onCancel={() => {}} actions={<>
      <Button variant="ghost" icon="folder" onClick={() => api.showInFolder(files[files.length - 1].path).catch(onError)}>{many ? 'Show the newest' : 'Show the file'}</Button>
      <span className="gz-spacer" />
      <Button variant="primary" onClick={onRead}>OK</Button>
    </>}>
      <div ref={text} tabIndex={-1} className="app-damaged">
        <p>Gazou couldn't read the file they were in, so it began a new one. Picks and stars from before that aren't shown any more. Your pictures are as they were.</p>
        <p>{many ? 'The damaged files are kept.' : 'The damaged file is kept.'} Whoever helps you with Gazou may be able to get something back from {many ? 'them' : 'it'}:</p>
        {files.map((d) => (
          <p key={d.path}>
            <span className="app-damaged-path">{d.path}</span>
            {d.written > 0 && <span className="app-damaged-date">Last saved {formatDate(d.written)}</span>}
          </p>
        ))}
      </div>
    </Dialog>
  );
}
