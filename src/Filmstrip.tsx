import { memo, useEffect, useRef, useState } from 'react';
import { convertFileSrc } from '@tauri-apps/api/core';
import { api, canView, Entry } from './api';

// Thumbnails are made by the backend (cached on disk). Newest requests go first, so whatever
// is on screen now loads before what was scrolled past; at most 3 decode at once.
const cache = new Map<string, string>();
const queue: Array<{ key: string; path: string; done: (u: string | null) => void }> = [];
let active = 0;
// Held back until the first image is on screen, so making thumbnails doesn't slow it down.
let held = true;
export function releaseThumbs() {
  if (!held) return;
  held = false;
  pump();
}
setTimeout(releaseThumbs, 2000); // in case nothing is ever shown
function pump() {
  while (!held && active < 3 && queue.length) {
    const job = queue.pop()!;
    active++;
    api.thumbnail(job.path)
      .then((p) => { const u = convertFileSrc(p); cache.set(job.key, u); job.done(u); })
      .catch(() => job.done(null))
      .finally(() => { active--; pump(); });
  }
}
function requestThumb(key: string, path: string, done: (u: string | null) => void) {
  const hit = cache.get(key);
  if (hit) { done(hit); return () => {}; }
  const job = { key, path, done };
  queue.push(job);
  pump();
  return () => { const i = queue.indexOf(job); if (i >= 0) queue.splice(i, 1); };
}

const Thumb = memo(function Thumb({ entry, current, onSelect, index }: { entry: Entry; current: boolean; index: number; onSelect: (i: number) => void }) {
  const ref = useRef<HTMLButtonElement>(null);
  const key = entry.path + '|' + entry.modified;
  const [url, setUrl] = useState<string | null>(() => cache.get(key) ?? null);
  const [visible, setVisible] = useState(false);

  useEffect(() => {
    const el = ref.current!;
    const io = new IntersectionObserver(([e]) => setVisible(e.isIntersecting), { root: el.parentElement, rootMargin: '0px 400px' });
    io.observe(el);
    return () => io.disconnect();
  }, []);
  useEffect(() => {
    if (!visible || !canView(entry.path)) return;
    const hit = cache.get(key);
    if (hit) { setUrl(hit); return; }
    let live = true;
    const cancel = requestThumb(key, entry.path, (u) => { if (live) setUrl(u); });
    return () => { live = false; cancel(); };
  }, [visible, key]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (current) ref.current?.scrollIntoView({ block: 'nearest', inline: 'center' });
  }, [current]);

  return (
    <button ref={ref} type="button" role="option" className="gz-thumb app-thumb" aria-current={current} aria-selected={current}
      title={entry.name} tabIndex={-1} onClick={() => onSelect(index)}>
      {url ? <img src={url} alt="" draggable={false} /> : <span className="app-thumb-blank">{entry.name.split('.').pop()?.toUpperCase()}</span>}
    </button>
  );
});

export function Filmstrip({ files, index, onSelect }: { files: Entry[]; index: number; onSelect: (i: number) => void }) {
  return (
    <div className="gz-film" role="listbox" aria-label="Images in folder" aria-orientation="horizontal"
      onWheel={(e) => { e.currentTarget.scrollLeft += e.deltaY + e.deltaX; }}>
      {files.map((f, i) => <Thumb key={f.path} entry={f} index={i} current={i === index} onSelect={onSelect} />)}
    </div>
  );
}
