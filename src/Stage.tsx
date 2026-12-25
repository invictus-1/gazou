import React, { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { api } from './api';
import { Icon } from './ui';
import { t } from './words';
import { adjustParams, Adjust } from './edit';

/** Breathing room around a fitted image, per side. */
const PAD = 16;
export const MIN_ZOOM = 0.02;
export const MAX_ZOOM = 32;

export type Shown = { src: string; w: number; h: number; el: HTMLImageElement };
export type ImageRect = { left: number; top: number; width: number; height: number };

type Props = {
  src: string | null;
  /** The picture's name, for screen readers. */
  name: string;
  error?: string | null;
  /** null = fit to window (scaled up or down); a number = multiple of natural size. */
  zoom: number | null;
  onZoom: (z: number | null) => void;
  /** Visual-only quarter turns, shown while a rotation is being written to disk. */
  turns: number;
  adjust: Adjust;
  transparent: boolean;
  insetTop: number;
  onScale: (scale: number) => void;
  onShown: (s: Shown | null) => void;
  onPrev: () => void;
  onNext: () => void;
  atStart: boolean;
  atEnd: boolean;
  onContextMenu: (e: React.MouseEvent) => void;
  overlay?: (rect: ImageRect) => React.ReactNode;
  panLocked?: boolean;
  /** Fit enlarges images smaller than the window (otherwise they stay at 100%). */
  enlarge?: boolean;
  /** The wheel moves to the next / previous image; Ctrl+wheel still zooms. */
  wheelNavigates?: boolean;
  /** Colour picker: a magnifier follows the cursor; a click reports the colour under it. */
  picker?: boolean;
  onPick?: (hex: string) => void;
  /** Dragging an image that fits the window starts dragging its file out to other apps. */
  onDragOut?: () => void;
  children?: React.ReactNode;
};

export function Stage(p: Props) {
  const ref = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState({ w: 0, h: 0 });
  const [shown, setShown] = useState<Shown | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  const [offset, setOffset] = useState({ x: 0, y: 0 });
  const drag = useRef<{ x: number; y: number; ox: number; oy: number } | null>(null);
  const wanted = useRef<string | null>(null);

  useLayoutEffect(() => {
    const el = ref.current!;
    const measure = () => setBox({ w: el.clientWidth, h: el.clientHeight });
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // Decode off-screen, then swap: the previous image stays up until the next one is ready.
  useEffect(() => {
    wanted.current = p.src;
    setFailed(null);
    if (!p.src) { setShown(null); p.onShown(null); return; }
    const im = new Image();
    im.decoding = 'async';
    im.crossOrigin = 'anonymous'; // keeps the pixels readable for editing and saving
    im.src = p.src;
    const done = () => {
      if (wanted.current !== p.src) return;
      performance.mark('gz-shown');
      const s = { src: p.src!, w: im.naturalWidth || 800, h: im.naturalHeight || 600, el: im };
      setShown(s);
      setOffset({ x: 0, y: 0 });
      p.onShown(s);
    };
    im.decode().then(done, () => {
      if (im.complete && im.naturalWidth) done();
      else if (wanted.current === p.src) { setFailed(t("Can't open this file. It may be damaged.")); setShown(null); p.onShown(null); api.notShown(); }
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [p.src]);

  const quarter = ((p.turns % 2) + 2) % 2 === 1;
  const availW = box.w - 2 * PAD, availH = box.h - p.insetTop - 2 * PAD;
  const iw = shown ? (quarter ? shown.h : shown.w) : 1;
  const ih = shown ? (quarter ? shown.w : shown.h) : 1;
  const fitAll = Math.min(availW / iw, availH / ih);
  const fit = shown && box.w ? Math.max(MIN_ZOOM, p.enlarge === false ? Math.min(1, fitAll) : fitAll) : 1;
  const scale = p.zoom ?? fit;
  useEffect(() => { if (shown) p.onScale(scale); }, [scale, shown]); // eslint-disable-line react-hooks/exhaustive-deps

  // Displayed (rotated) size and the pan limits that keep the image on screen.
  const dw = iw * scale, dh = ih * scale;
  const limit = (o: { x: number; y: number }) => ({
    x: dw <= box.w ? 0 : Math.max(-(dw - box.w) / 2, Math.min((dw - box.w) / 2, o.x)),
    y: dh <= box.h - p.insetTop ? 0 : Math.max(-(dh - box.h + p.insetTop) / 2, Math.min((dh - box.h + p.insetTop) / 2, o.y)),
  });
  const off = limit(offset);
  useEffect(() => { if (p.zoom == null) setOffset({ x: 0, y: 0 }); }, [p.zoom]);

  /** Zooms so the point under (clientX, clientY) stays put. */
  function zoomAt(next: number, clientX?: number, clientY?: number) {
    const z = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, next));
    const r = ref.current!.getBoundingClientRect();
    const cx = r.left + r.width / 2, cy = r.top + p.insetTop / 2 + r.height / 2;
    const px = (clientX ?? cx) - cx, py = (clientY ?? cy) - cy;
    const k = z / scale;
    setOffset({ x: px - (px - off.x) * k, y: py - (py - off.y) * k });
    p.onZoom(z);
  }

  const wheelNav = useRef({ acc: 0, until: 0 });
  function onWheel(e: React.WheelEvent) {
    if (p.wheelNavigates && !e.ctrlKey) {
      // One notch (or a short trackpad swipe) = one image, with a short pause between steps.
      const w = wheelNav.current, now = performance.now();
      w.acc += e.deltaMode === 1 ? e.deltaY * 40 : e.deltaY;
      if (now < w.until || Math.abs(w.acc) < 60) return;
      if (w.acc > 0 && !p.atEnd) p.onNext(); else if (w.acc < 0 && !p.atStart) p.onPrev();
      w.acc = 0; w.until = now + 180;
      return;
    }
    if (!shown) return;
    const factor = Math.exp(-e.deltaY * (e.deltaMode === 1 ? 0.05 : 0.0015));
    zoomAt(scale * factor, e.clientX, e.clientY);
  }

  const canPan = dw > box.w + 0.5 || dh > box.h - p.insetTop + 0.5;
  const outDrag = useRef<{ x: number; y: number } | null>(null);
  function onPointerDown(e: React.PointerEvent) {
    if ((e.target as HTMLElement).closest('button, .gz-toolbar, .app-crop, .app-markbar, input')) return;
    if (p.picker && e.button === 0 && shown) {
      const hex = colourAt(e.clientX, e.clientY);
      if (hex) p.onPick?.(hex);
      return;
    }
    // The middle button pans even while drawing or cropping.
    const pan = (e.button === 0 && !p.panLocked) || e.button === 1;
    if (!pan) return;
    if (!canPan) {
      if (e.button === 0 && shown && p.onDragOut) outDrag.current = { x: e.clientX, y: e.clientY };
      return;
    }
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, y: e.clientY, ox: off.x, oy: off.y };
  }
  function onPointerMove(e: React.PointerEvent) {
    if (p.picker) setLoupe({ x: e.clientX, y: e.clientY });
    const o = outDrag.current;
    if (o && Math.hypot(e.clientX - o.x, e.clientY - o.y) > 8) { outDrag.current = null; p.onDragOut?.(); return; }
    const d = drag.current;
    if (!d) return;
    setOffset(limit({ x: d.ox + e.clientX - d.x, y: d.oy + e.clientY - d.y }));
  }
  const endDrag = () => { drag.current = null; outDrag.current = null; };

  /* ---------- colour picker ---------- */
  const [loupe, setLoupe] = useState<{ x: number; y: number } | null>(null);
  useEffect(() => { if (!p.picker) setLoupe(null); }, [p.picker]);
  /** The image pixel under a point on screen, or null off the image. */
  function pixelAt(clientX: number, clientY: number) {
    if (!shown) return null;
    const r = ref.current!.getBoundingClientRect();
    let x = clientX - r.left - cx, y = clientY - r.top - cy;
    // Undo the on-screen rotation, then the scale.
    const t = ((p.turns % 4) + 4) % 4;
    for (let i = 0; i < t; i++) [x, y] = [y, -x];
    const px = Math.floor(x / scale + shown.w / 2), py = Math.floor(y / scale + shown.h / 2);
    return px >= 0 && py >= 0 && px < shown.w && py < shown.h ? { x: px, y: py } : null;
  }
  const sampler = useRef<CanvasRenderingContext2D | null>(null);
  function colourAt(clientX: number, clientY: number) {
    const at = pixelAt(clientX, clientY);
    if (!at || !shown) return null;
    if (!sampler.current) {
      const c = document.createElement('canvas');
      c.width = c.height = 1;
      sampler.current = c.getContext('2d', { willReadFrequently: true });
    }
    const g = sampler.current!;
    g.clearRect(0, 0, 1, 1);
    g.drawImage(shown.el, at.x, at.y, 1, 1, 0, 0, 1, 1);
    const [r, gr, b] = g.getImageData(0, 0, 1, 1).data;
    return '#' + [r, gr, b].map((v) => v.toString(16).padStart(2, '0')).join('');
  }


  function onDoubleClick(e: React.MouseEvent) {
    // Two quick clicks on a button are just that.
    if (!shown || p.panLocked || (e.target as Element).closest('.app-topbar, .app-markbar')) return;
    if (p.zoom == null || Math.abs(scale - fit) < 0.001) zoomAt(1, e.clientX, e.clientY);
    else p.onZoom(null);
  }

  const filterId = 'gz-adjust';
  const a = adjustParams(p.adjust);
  const adjusting = p.adjust.b || p.adjust.c || p.adjust.s || p.adjust.w;

  // The <img> is laid out at its natural orientation; rotation happens around its centre.
  const w = (shown?.w ?? 0) * scale, h = (shown?.h ?? 0) * scale;
  const cx = box.w / 2 + off.x, cy = p.insetTop + (box.h - p.insetTop) / 2 + off.y;
  const loupeRef = useRef<HTMLCanvasElement>(null);
  const loupeAt = loupe && pixelAt(loupe.x, loupe.y);
  const loupeHex = loupe && loupeAt ? colourAt(loupe.x, loupe.y) : null;
  useEffect(() => {
    const c = loupeRef.current;
    if (!c || !loupeAt || !shown) return;
    const g = c.getContext('2d')!;
    g.imageSmoothingEnabled = false;
    g.clearRect(0, 0, c.width, c.height);
    const n = 11, cell = c.width / n;
    g.save();
    g.translate(c.width / 2, c.height / 2);
    g.rotate((p.turns * Math.PI) / 2);
    g.drawImage(shown.el, loupeAt.x - 5, loupeAt.y - 5, n, n, -c.width / 2, -c.height / 2, c.width, c.height);
    g.restore();
    g.strokeStyle = '#fff'; g.lineWidth = 2;
    g.strokeRect(5 * cell, 5 * cell, cell, cell);
    g.strokeStyle = '#000'; g.lineWidth = 1;
    g.strokeRect(5 * cell - 1.5, 5 * cell - 1.5, cell + 3, cell + 3);
  });
  const imgStyle: React.CSSProperties = {
    width: w, height: h, left: cx - w / 2, top: cy - h / 2,
    transform: p.turns ? `rotate(${p.turns * 90}deg)` : undefined,
    filter: adjusting ? `url(#${filterId})` : undefined,
    imageRendering: p.zoom != null && scale > 2 ? 'pixelated' : 'auto', // smooth when fit enlarges a small image
    cursor: p.picker ? 'crosshair' : p.panLocked ? 'default' : canPan ? (drag.current ? 'grabbing' : 'grab') : 'default',
  };
  const rect: ImageRect = { left: cx - dw / 2, top: cy - dh / 2, width: dw, height: dh };
  const error = p.error ?? failed;

  return (
    <div ref={ref} className="gz-stage app-stage" onWheel={onWheel} onContextMenu={p.onContextMenu} onDoubleClick={onDoubleClick}
      onPointerDown={onPointerDown} onPointerMove={onPointerMove} onPointerUp={endDrag} onPointerCancel={endDrag}
      onPointerLeave={() => setLoupe(null)} onMouseDown={(e) => { if (e.button === 1) e.preventDefault(); }}>
      <svg width="0" height="0" style={{ position: 'absolute' }} aria-hidden>
        <filter id={filterId} colorInterpolationFilters="sRGB">
          <feColorMatrix type="saturate" values={String(a.sat)} />
          <feComponentTransfer>
            <feFuncR type="linear" slope={a.r.slope} intercept={a.r.intercept} />
            <feFuncG type="linear" slope={a.g.slope} intercept={a.g.intercept} />
            <feFuncB type="linear" slope={a.b.slope} intercept={a.b.intercept} />
          </feComponentTransfer>
        </filter>
      </svg>
      {error ? (
        <div className="gz-stage-error" role="status">
          <Icon name="alert" size={28} />
          <strong>{error}</strong>
          <span>{t('Press → to keep going.')}</span>
        </div>
      ) : shown ? (
        <img className={'app-img' + (p.transparent ? ' gz-stage-checker' : '')} src={shown.src} crossOrigin="anonymous" alt={p.name} draggable={false} style={imgStyle} />
      ) : null}
      {shown && !error && p.overlay?.(rect)}
      {p.picker && loupe && loupeAt && (() => {
        const r = ref.current!.getBoundingClientRect();
        const lx = loupe.x - r.left, ly = loupe.y - r.top;
        const flip = lx + 170 > box.w, below = ly < 170;
        return (
          <div className="app-loupe" style={{ left: flip ? lx - 156 : lx + 24, top: below ? ly + 24 : ly - 156 }}>
            <canvas ref={loupeRef} width={132} height={132} />
            <span className="app-loupe-hex"><span className="app-loupe-chip" style={{ background: loupeHex ?? 'transparent' }} />{loupeHex} · {t('click to copy||the colour, beside its code')}</span>
          </div>
        );
      })()}
      <button type="button" className="gz-stage-nav gz-stage-prev" aria-label={t('Previous image (←)')} onClick={p.onPrev} disabled={p.atStart}
        onDoubleClick={(e) => e.stopPropagation()}><Icon name="chevron-left" size={22} /></button>
      <button type="button" className="gz-stage-nav gz-stage-next" aria-label={t('Next image (→)')} onClick={p.onNext} disabled={p.atEnd}
        onDoubleClick={(e) => e.stopPropagation()}><Icon name="chevron-right" size={22} /></button>
      {p.children}
    </div>
  );
}
