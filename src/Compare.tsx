import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Entry, Rating, viewUrl } from './api';
import { MAX_ZOOM, MIN_ZOOM } from './Stage';
import { Icon } from './ui';
import { t } from './words';

/**
 * Two images side by side, zoomed and panned together so the same spot of each is in view.
 * The left one stays put; ← and → change the right one.
 */
export function Compare(p: {
  left: Entry; right: Entry; leftRating?: Rating; rightRating?: Rating; insetTop: number; onSwap: () => void;
}) {
  // null: each fits its half; a number: both at that multiple of their natural size.
  const [zoom, setZoom] = useState<number | null>(null);
  // The point of each image at the centre of its half, as a fraction of the image (0.5 = middle).
  const [focus, setFocus] = useState({ x: 0.5, y: 0.5 });
  useEffect(() => { setZoom(null); setFocus({ x: 0.5, y: 0.5 }); }, [p.left.path]);
  const shared = { zoom, setZoom, focus, setFocus, insetTop: p.insetTop };
  return (
    <div className="app-compare">
      <Pane entry={p.left} rating={p.leftRating} label={t('Kept in place')} {...shared} />
      <button type="button" className="app-compare-swap" onClick={p.onSwap} title={t('Swap sides')}><Icon name="compare" /></button>
      <Pane entry={p.right} rating={p.rightRating} label={t('← → to change')} {...shared} active />
    </div>
  );
}

function Pane(p: {
  entry: Entry; rating?: Rating; label: string; active?: boolean; insetTop: number;
  zoom: number | null; setZoom: (z: number | null) => void; focus: { x: number; y: number }; setFocus: (f: { x: number; y: number }) => void;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ w: 0, h: 0 });
  const [img, setImg] = useState<{ src: string; w: number; h: number } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const drag = useRef<{ x: number; y: number; f: { x: number; y: number } } | null>(null);

  useLayoutEffect(() => {
    const el = ref.current!;
    const measure = () => setBox({ w: el.clientWidth, h: el.clientHeight });
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    let live = true;
    setError(null);
    viewUrl(p.entry).then((src) => {
      const im = new Image();
      im.crossOrigin = 'anonymous';
      im.src = src;
      im.decode().then(() => live && setImg({ src, w: im.naturalWidth, h: im.naturalHeight }), () => live && setError(t("Can't open this file.")));
    }, (e) => live && setError(String(e)));
    return () => { live = false; };
  }, [p.entry.path, p.entry.modified]); // eslint-disable-line react-hooks/exhaustive-deps

  const availW = box.w - 24, availH = box.h - p.insetTop - 24;
  const fit = img ? Math.min(availW / img.w, availH / img.h, 1e9) : 1;
  const scale = p.zoom ?? fit;
  const w = (img?.w ?? 0) * scale, h = (img?.h ?? 0) * scale;
  // Keep the image covering its half when zoomed in: the focus can't go past the edges.
  const clampF = (f: { x: number; y: number }) => ({
    x: w <= box.w ? 0.5 : Math.max(box.w / 2 / w, Math.min(1 - box.w / 2 / w, f.x)),
    y: h <= box.h - p.insetTop ? 0.5 : Math.max((box.h - p.insetTop) / 2 / h, Math.min(1 - (box.h - p.insetTop) / 2 / h, f.y)),
  });
  const f = clampF(p.zoom == null ? { x: 0.5, y: 0.5 } : p.focus);
  const cx = box.w / 2, cy = p.insetTop + (box.h - p.insetTop) / 2;
  const left = cx - f.x * w, top = cy - f.y * h;

  function onWheel(e: React.WheelEvent) {
    if (!img) return;
    const r = ref.current!.getBoundingClientRect();
    const px = e.clientX - r.left, py = e.clientY - r.top;
    // The image point under the cursor stays under it.
    const ix = (px - left) / w, iy = (py - top) / h;
    const next = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, scale * Math.exp(-e.deltaY * (e.deltaMode === 1 ? 0.05 : 0.0015))));
    const nw = img.w * next, nh = img.h * next;
    p.setZoom(next);
    p.setFocus({ x: ix + (cx - px) / nw, y: iy + (cy - py) / nh });
  }
  function down(e: React.PointerEvent) {
    if (e.button !== 0 || p.zoom == null) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, y: e.clientY, f };
  }
  function moveP(e: React.PointerEvent) {
    const d = drag.current;
    if (!d || !w) return;
    p.setFocus(clampF({ x: d.f.x - (e.clientX - d.x) / w, y: d.f.y - (e.clientY - d.y) / h }));
  }
  function dbl(e: React.MouseEvent) {
    if (!img) return;
    if (p.zoom == null) {
      const r = ref.current!.getBoundingClientRect();
      p.setZoom(1);
      p.setFocus({ x: (e.clientX - r.left - left) / w, y: (e.clientY - r.top - top) / h });
    } else p.setZoom(null);
  }

  const r = p.rating;
  return (
    <div ref={ref} className={'app-compare-pane' + (p.active ? ' is-active' : '')} onWheel={onWheel} onPointerDown={down} onPointerMove={moveP}
      onPointerUp={() => { drag.current = null; }} onDoubleClick={dbl} style={{ cursor: p.zoom != null ? 'grab' : 'default' }}>
      {error ? <div className="gz-stage-error"><Icon name="alert" size={28} /><strong>{error}</strong></div>
        : img && <img className="app-img" src={img.src} alt="" draggable={false} crossOrigin="anonymous" style={{ left, top, width: w, height: h }} />}
      <div className="app-compare-label">
        <span className="app-compare-name">{p.entry.name}</span>
        {r && r.flag === 1 && <Icon name="pick" className="app-flag-pick" />}
        {r && r.flag === 2 && <Icon name="reject" className="app-flag-reject" />}
        {r && r.stars > 0 && <span className="app-compare-stars">{'★'.repeat(r.stars)}</span>}
        <span className="app-compare-hint">{p.label}</span>
      </div>
    </div>
  );
}
