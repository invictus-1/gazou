import { memo, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { convertFileSrc } from '@tauri-apps/api/core';
import { api, canView, Entry, Rating } from './api';
import { Icon } from './ui';
import { t } from './words';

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

// One observer for the whole strip: a folder can hold thousands of images.
const onSight = new WeakMap<Element, (visible: boolean) => void>();
let strip: { root: Element; io: IntersectionObserver } | null = null;
function watch(el: Element, see: (visible: boolean) => void) {
  const root = el.closest('.gz-film')!;
  if (strip?.root !== root) {
    strip?.io.disconnect();
    strip = { root, io: new IntersectionObserver((es) => { for (const e of es) onSight.get(e.target)?.(e.isIntersecting); }, { root, rootMargin: '0px 400px' }) };
  }
  const { io } = strip;
  onSight.set(el, see);
  io.observe(el);
  return () => io.unobserve(el);
}

const Thumb = memo(function Thumb({ entry, current, onSelect, index, flag, stars, onDragOut, total }: {
  entry: Entry; current: boolean; index: number; onSelect: (i: number) => void; flag: number; stars: number; onDragOut?: (path: string) => void; total?: number;
}) {
  const press = useRef<{ x: number; y: number; dragged: boolean } | null>(null);
  const ref = useRef<HTMLButtonElement>(null);
  const key = entry.path + '|' + entry.modified;
  const [url, setUrl] = useState<string | null>(() => cache.get(key) ?? null);
  const [visible, setVisible] = useState(false);

  useEffect(() => watch(ref.current!, setVisible), []);
  useEffect(() => {
    if (!visible || !canView(entry.path)) return;
    const hit = cache.get(key);
    if (hit) { setUrl(hit); return; }
    let live = true;
    const cancel = requestThumb(key, entry.path, (u) => { if (live) setUrl(u); });
    return () => { live = false; cancel(); };
  }, [visible, key]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (current && !total) ref.current?.scrollIntoView({ block: 'nearest', inline: 'center' });
  }, [current, total]);

  return (
    <button ref={ref} type="button" role="option" className={'gz-thumb app-thumb' + (flag === 2 ? ' is-rejected' : '')} aria-current={current} aria-selected={current}
      title={entry.name} tabIndex={-1} aria-posinset={total ? index + 1 : undefined} aria-setsize={total}
      style={total ? { width: SLOT - GAP } : undefined}
      onPointerDown={(e) => { if (e.button === 0) press.current = { x: e.clientX, y: e.clientY, dragged: false }; }}
      onPointerMove={(e) => {
        const pr = press.current;
        if (pr && !pr.dragged && onDragOut && Math.hypot(e.clientX - pr.x, e.clientY - pr.y) > 8) { pr.dragged = true; onDragOut(entry.path); }
      }}
      onClick={() => { if (!press.current?.dragged) onSelect(index); press.current = null; }}>
      {url ? <img src={url} alt="" draggable={false} /> : <span className="app-thumb-blank">{entry.name.split('.').pop()?.toUpperCase()}</span>}
      {(flag > 0 || stars > 0) && (
        <span className="app-thumb-badges">
          {flag === 1 && <Icon name="pick" className="app-flag-pick" />}
          {flag === 2 && <Icon name="reject" className="app-flag-reject" />}
          {stars > 0 && <span className="app-thumb-stars">★{stars}</span>}
        </span>
      )}
    </button>
  );
});

type Select = (i: number) => void;
type Ratings = Record<string, Rating>;

/** Part of the strip. Moving to the next image only draws the parts it leaves and enters again. */
const Group = memo(function Group({ files, from, current, onSelect, ratings, onDragOut }: {
  files: Entry[]; from: number; current: number; onSelect: Select; ratings: Ratings; onDragOut?: (path: string) => void;
}) {
  return (
    <>
      {files.slice(from, from + GROUP).map((f, i) => {
        const r = ratings[f.name.toLowerCase()];
        return <Thumb key={f.path} entry={f} index={from + i} current={i === current} onSelect={onSelect} flag={r?.flag ?? 0} stars={r?.stars ?? 0} onDragOut={onDragOut}
          total={files.length > LARGE ? files.length : undefined} />;
      })}
    </>
  );
});
const GROUP = 100;
const LARGE = 2000;
const GAP = 8, SLOT = 84 + GAP; // maximum thumbnail width and --space-2

const NONE: Ratings = {};

export function Filmstrip({ files, index, onSelect, ratings, onDragOut }: {
  files: Entry[]; index: number; onSelect: Select; ratings?: Ratings; onDragOut?: (path: string) => void;
}) {
  // The caller's function changes with every image; the thumbnails get one that doesn't.
  const latest = useRef(onSelect);
  latest.current = onSelect;
  const select = useCallback((i: number) => latest.current(i), []);
  const large = files.length > LARGE;
  const bar = useRef<HTMLDivElement>(null);
  const [range, setRange] = useState({ left: 0, width: 0 });
  const measure = useCallback(() => {
    const el = bar.current;
    if (el) setRange({ left: Math.floor(el.scrollLeft / SLOT / GROUP), width: Math.ceil(el.clientWidth / SLOT / GROUP) });
  }, []);
  useLayoutEffect(() => {
    const el = bar.current;
    if (!large || !el) return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [large, measure]);
  useLayoutEffect(() => {
    const el = bar.current;
    if (!large || !el) return;
    el.scrollLeft = (index + .5) * SLOT + 16 - el.clientWidth / 2;
    measure();
  }, [large, index, files.length, measure]);

  // Leave space for unseen groups. A jump moves the scrollbar before paint.
  const start = large ? Math.min(Math.floor((files.length - 1) / GROUP), Math.max(0, range.left - 1)) * GROUP : 0;
  const end = large ? Math.min(files.length, (range.left + range.width + 2) * GROUP) : files.length;
  const spacer = (count: number) => count > 0 && <span aria-hidden="true" style={{ flex: 'none', width: count * SLOT - GAP }} />;
  const groups = [];
  for (let from = start; from < end; from += GROUP) {
    const at = index - from;
    groups.push(<Group key={from} files={files} from={from} current={at >= 0 && at < GROUP ? at : -1} onSelect={select} ratings={ratings ?? NONE} onDragOut={onDragOut} />);
  }
  return (
    <div ref={bar} className="gz-film" role="listbox" aria-label={t('Images in folder')} aria-orientation="horizontal"
      onScroll={large ? measure : undefined}
      onWheel={(e) => { e.currentTarget.scrollLeft += e.deltaY + e.deltaX; }}>
      {spacer(start)}
      {groups}
      {spacer(files.length - end)}
    </div>
  );
}
