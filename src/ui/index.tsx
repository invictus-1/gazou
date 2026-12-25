// Gazou UI components, ported from the design system (window.Gazou bundle) to typed React.
import React, { useLayoutEffect, useRef, useState } from 'react';
import { key, t } from '../words';

const cx = (...c: Array<string | false | null | undefined>) => c.filter(Boolean).join(' ');

/** A text with its `**bold**` parts bold. */
export const bold = (text: string) => text.split('**').map((s, i) => (i % 2 ? <b key={i}>{s}</b> : s));

/* ---------- Icon ---------- */
const C = (x: number, y: number, r: number) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0`;
const ICONS = {
  'chevron-left': ['M14.5 5.5 8 12l6.5 6.5'],
  'chevron-right': ['M9.5 5.5 16 12l-6.5 6.5'],
  'rotate-left': ['M4.5 4.5v4.5H9', 'M4.9 9A7.75 7.75 0 1 1 4.6 14.6'],
  'rotate-right': ['M19.5 4.5v4.5H15', 'M19.1 9A7.75 7.75 0 1 0 19.4 14.6'],
  'flip-horizontal': ['M12 3.5v17', 'M9 7 4 17h5z', 'M15 7l5 10h-5z'],
  'flip-vertical': ['M3.5 12h17', 'M7 9 17 4v5z', 'M7 15l10 5v-5z'],
  crop: ['M7 3v14h14', 'M3 7h14v14'],
  adjust: ['M4 7h8.5M17.5 7H20M4 17h2.5M11.5 17H20', C(15, 7, 2.25), C(9, 17, 2.25)],
  'zoom-in': [C(10.5, 10.5, 6.5), 'M15.3 15.3 20 20', 'M10.5 8v5M8 10.5h5'],
  'zoom-out': [C(10.5, 10.5, 6.5), 'M15.3 15.3 20 20', 'M8 10.5h5'],
  fit: ['M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5'],
  'actual-size': ['M3.5 5.5h17v13h-17z', 'M8 10v5M16 10v5M12 10.5v.01M12 14.5v.01'],
  fullscreen: ['M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5'],
  info: [C(12, 12, 8.5), 'M12 11v5.5M12 7.75v.01'],
  trash: ['M4.5 7h15M9.5 7V4.5h5V7M6.5 7l1 13h9l1-13M10 11v5M14 11v5'],
  'folder-open': ['M3.5 18.5V6a1 1 0 0 1 1-1h4.25l2 2H17a1 1 0 0 1 1 1v2.5', 'M3.5 18.5 6.5 10.5h14.5l-3 8z'],
  save: ['M5 4h11l3 3v12a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1z', 'M8.5 4v4.5h6V4', 'M8 20v-6h8v6'],
  copy: ['M9 9h11v11H9z', 'M5.5 15H4V4h11v1.5'],
  more: ['F:' + C(6, 12, 1.5), 'F:' + C(12, 12, 1.5), 'F:' + C(18, 12, 1.5)],
  close: ['M6.5 6.5l11 11M17.5 6.5l-11 11'],
  check: ['M5 12.5l4.5 4.5L19 7.5'],
  undo: ['M9 14 4.5 9.5 9 5', 'M4.5 9.5H15a4.75 4.75 0 0 1 0 9.5h-3.5'],
  redo: ['M15 14l4.5-4.5L15 5', 'M19.5 9.5H9a4.75 4.75 0 0 0 0 9.5h3.5'],
  play: ['M8 5.5v13l10.5-6.5z'],
  pause: ['M8.5 5.5v13M15.5 5.5v13'],
  image: ['M4 5h16v14H4z', 'M4 16l4.5-4.5L12 15l2.5-2.5L20 18', C(15.5, 9, 1.5)],
  grid: ['M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z'],
  'open-with': ['M14 4h6v6M20 4l-8.5 8.5', 'M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5'],
  folder: ['M3.5 18V6a1 1 0 0 1 1-1h4.25l2 2h8.75a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1h-15a1 1 0 0 1-1-1z'],
  brightness: [C(12, 12, 3.75), 'M12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6 7 7M17 17l1.4 1.4M5.6 18.4 7 17M17 7l1.4-1.4'],
  contrast: [C(12, 12, 8.5), 'F:M12 3.5a8.5 8.5 0 0 1 0 17z'],
  saturation: ['M12 3.5s6.25 6.6 6.25 10.75a6.25 6.25 0 0 1-12.5 0C5.75 10.1 12 3.5 12 3.5z'],
  temperature: ['M10 13.5V5a2 2 0 1 1 4 0v8.5a4 4 0 1 1-4 0z', 'M12 9v6.5'],
  alert: ['M12 4 2.75 19.5h18.5z', 'M12 10v4.5M12 17v.01'],
  keyboard: ['M3 6.5h18v11H3z', 'M7 10h.01M10.5 10h.01M14 10h.01M17.5 10h.01M8 14h8'],
  wallpaper: ['M3.5 5h17v11h-17z', 'M9 20h6M12 16v4'],
  link: ['M10 14a4 4 0 0 0 5.66 0l3-3a4 4 0 0 0-5.66-5.66l-1 1', 'M14 10a4 4 0 0 0-5.66 0l-3 3a4 4 0 0 0 5.66 5.66l1-1'],
  film: ['M3.5 15.5h17v4h-17z', 'M3.5 4.5h17v8h-17z'],
  settings: [C(12, 12, 3), 'M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z'],
  download: ['M12 4v11', 'M7.5 10.5 12 15l4.5-4.5', 'M5 19.5h14'],
  external: ['M14 4h6v6M20 4l-8.5 8.5', 'M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5'],
  markup: ['M4 20l1-4.5L15.5 5a2.1 2.1 0 0 1 3 3L8 18.5z', 'M13.5 7l3 3', 'M13 20h7'],
  pen: ['M4 20l1-4.5L15.5 5a2.1 2.1 0 0 1 3 3L8 18.5z', 'M13.5 7l3 3'],
  highlighter: ['M9 15l-2.5 2.5V20h3l2.5-2.5', 'M9 15l7.5-10.5 4 3L13 17.5z', 'M4 20h16'],
  arrow: ['M5 19 18 6', 'M10 6h8v8'],
  square: ['M5 5h14v14H5z'],
  circle: [C(12, 12, 7.5)],
  text: ['M5 6.5V5h14v1.5', 'M12 5v14', 'M9.5 19h5'],
  blur: ['F:' + C(7, 7, 1.25), 'F:' + C(12, 7, 1.25), 'F:' + C(17, 7, 1.25), 'F:' + C(7, 12, 1.25), 'F:' + C(12, 12, 1.25), 'F:' + C(17, 12, 1.25), 'F:' + C(7, 17, 1.25), 'F:' + C(12, 17, 1.25), 'F:' + C(17, 17, 1.25)],
  eraser: ['M8.5 19.5h11', 'M4.6 14.6l9.5-9.5a2 2 0 0 1 2.8 0l2 2a2 2 0 0 1 0 2.8l-9.4 9.6H8.6z', 'M9.5 9.5l5 5'],
  pick: [C(12, 12, 8.5), 'M8.25 12.25l2.5 2.5 5-5.25'],
  reject: [C(12, 12, 8.5), 'M9 9l6 6M15 9l-6 6'],
  star: ['M12 3.75l2.5 5.3 5.75.7-4.25 4 1.1 5.75L12 16.7l-5.1 2.8 1.1-5.75-4.25-4 5.75-.7z'],
  'star-filled': ['F:M12 3.75l2.5 5.3 5.75.7-4.25 4 1.1 5.75L12 16.7l-5.1 2.8 1.1-5.75-4.25-4 5.75-.7z'],
  filter: ['M4 5.5h16l-6.25 7.25V18.5l-3.5 1.5v-7.25z'],
  compare: ['M3.5 5h7.5v14H3.5zM13 5h7.5v14H13z'],
  eyedropper: ['M14.5 4.5l5 5', 'M17 7l2-2a1.4 1.4 0 0 0-2-2l-2 2', 'M15.5 8.5 7 17l-3 1 1-3 8.5-8.5'],
  paste: ['M9 4.5h6v3H9z', 'M15 5.5h2.5a1 1 0 0 1 1 1V20a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1V6.5a1 1 0 0 1 1-1H9'],
  export: ['M12 15V4', 'M7.5 8.5 12 4l4.5 4.5', 'M5 13v6.5h14V13'],
  pin: ['M9 4h6', 'M10 4v6l-3 3.5h10L14 10V4', 'M12 13.5V20'],
  blank: [],
} as const;
export type IconName = keyof typeof ICONS;

export function Icon({ name, size, label, className }: { name: IconName; size?: number; label?: string; className?: string }) {
  const paths = ICONS[name] ?? ICONS.image;
  return (
    <svg className={cx('gz-icon', className)} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.75}
      strokeLinecap="round" strokeLinejoin="round" style={size ? { width: size, height: size } : undefined}
      aria-hidden={label ? undefined : true} role={label ? 'img' : undefined} aria-label={label}>
      {paths.map((d, i) => (d.startsWith('F:') ? <path key={i} d={d.slice(2)} fill="currentColor" stroke="none" /> : <path key={i} d={d} />))}
    </svg>
  );
}

/* ---------- Kbd ---------- */
/** What is printed on a key. */
const KEYS: Record<string, string> = {
  Ctrl: key('Ctrl||printed on the key'), Shift: key('Shift||printed on the key'), Esc: key('Esc||printed on the key'), Enter: key('Enter||printed on the key'),
  Delete: key('Delete||printed on the key'), Home: key('Home||printed on the key'), End: key('End||printed on the key'),
};
export const keyName = (k: string) => (KEYS[k] ? t(KEYS[k]) : k);
export function Kbd({ keys, children }: { keys?: string; children?: React.ReactNode }) {
  if (keys == null) return <kbd className="gz-kbd">{children}</kbd>;
  const parts = keys === '+' ? ['+'] : keys.split(/\+(?!$)/);
  return (
    <span className="gz-kbds">
      {parts.map((k, i) => (
        <React.Fragment key={i}>
          {i > 0 && <span className="gz-kbds-plus" aria-hidden>+</span>}
          <kbd className="gz-kbd">{keyName(k)}</kbd>
        </React.Fragment>
      ))}
    </span>
  );
}

/* ---------- IconButton ---------- */
type IconButtonProps = Omit<React.ButtonHTMLAttributes<HTMLButtonElement>, 'children'> & {
  icon: IconName; label: string; shortcut?: string; active?: boolean; tone?: 'danger'; tipPlacement?: 'top' | 'bottom';
};
export function IconButton({ icon, label, shortcut, active, tone, tipPlacement, className, ...rest }: IconButtonProps) {
  return (
    <button {...rest} type="button" className={cx('gz-iconbtn', tone === 'danger' && 'gz-iconbtn-danger', tipPlacement === 'top' && 'gz-tip-up', className)}
      aria-label={label} aria-pressed={active == null ? undefined : !!active} aria-keyshortcuts={shortcut}>
      <Icon name={icon} />
      <span className="gz-tip" role="presentation">{label}{shortcut && <Kbd keys={shortcut} />}</span>
    </button>
  );
}

/* ---------- Button ---------- */
type ButtonProps = React.ButtonHTMLAttributes<HTMLButtonElement> & { variant?: 'primary' | 'quiet' | 'ghost' | 'danger'; icon?: IconName; pending?: boolean };
export function Button({ variant = 'quiet', icon, pending, className, children, type, ...rest }: ButtonProps) {
  return (
    <button {...rest} type={type ?? 'button'} className={cx('gz-btn', 'gz-btn-' + variant, className)}>
      {icon && <Icon name={icon} />}
      {children}
      {pending && <span className="gz-btn-dot" aria-label={t('Unsaved changes')} />}
    </button>
  );
}

/* ---------- Toolbar ---------- */
export function Toolbar({ children, docked, label, className, style }: { children?: React.ReactNode; docked?: boolean; label?: string; className?: string; style?: React.CSSProperties }) {
  return <div role="toolbar" aria-label={label ?? t('Image tools')} className={cx('gz-toolbar', docked && 'gz-toolbar-docked', className)} style={style}>{children}</div>;
}
export const ToolbarDivider = () => <span className="gz-divider" role="separator" />;

export function FileTitle({ name, index, total }: { name: string; index?: number; total?: number }) {
  const dot = name.lastIndexOf('.');
  const stem = dot > 0 ? name.slice(0, dot) : name;
  const ext = dot > 0 ? name.slice(dot) : '';
  return (
    // Said by a screen reader when the next picture comes.
    <span className="gz-filetitle" title={name} aria-live="polite" aria-atomic="true">
      <span className="gz-filetitle-file"><span className="gz-filetitle-name">{stem}</span>{ext && <span className="gz-filetitle-ext">{ext}</span>}</span>
      {total ? <span className="gz-counter">{index} / {total}</span> : null}
    </span>
  );
}

/* ---------- ZoomControl ---------- */
export function ZoomControl(p: {
  zoom: number; mode: 'fit' | 'actual' | 'custom'; onZoomIn: () => void; onZoomOut: () => void; onFit: () => void; onActual: () => void;
}) {
  const pct = Math.round(p.zoom * 100) + '%';
  return (
    <div className="gz-zoom" role="group" aria-label={t('Zoom||the buttons that zoom')}>
      <IconButton icon="zoom-out" label={t('Zoom out')} shortcut="−" onClick={p.onZoomOut} />
      <button type="button" className="gz-zoom-value gz-focusable" onClick={p.onFit} title={t('Click to fit (0)')} aria-label={t('Zoom {percent}, click to fit', { percent: pct })}>{pct}</button>
      <IconButton icon="zoom-in" label={t('Zoom in')} shortcut="+" onClick={p.onZoomIn} />
      <IconButton icon="fit" label={t('Fit to window')} shortcut="0" active={p.mode === 'fit'} onClick={p.onFit} />
      <IconButton icon="actual-size" label={t('Actual size')} shortcut="1" active={p.mode === 'actual'} onClick={p.onActual} />
    </div>
  );
}

/* ---------- SegmentedControl ---------- */
export function SegmentedControl<T extends string>(p: {
  options: Array<{ value: T; label?: string; icon?: IconName; title?: string }>; value: T; onChange: (v: T) => void; label?: string; fullWidth?: boolean;
}) {
  return (
    <div className={cx('gz-seg', p.fullWidth && 'gz-seg-full')} role="radiogroup" aria-label={p.label}>
      {p.options.map((o) => (
        <button key={o.value} type="button" role="radio" aria-checked={o.value === p.value} title={o.title} onClick={() => p.onChange(o.value)}>
          {o.icon && <Icon name={o.icon} />}{o.label}
        </button>
      ))}
    </div>
  );
}

/* ---------- Slider: ←/→ belong to image navigation, so the slider steps with ↑/↓ ---------- */
export function Slider(p: { label: string; icon?: IconName; min?: number; max?: number; value: number; defaultValue?: number; onChange: (v: number) => void }) {
  const min = p.min ?? -100, max = p.max ?? 100, def = p.defaultValue ?? 0;
  const shown = (p.value > 0 && min < 0 ? '+' : '') + p.value;
  return (
    <label className="gz-slider">
      <span className="gz-slider-label" onDoubleClick={(e) => { e.preventDefault(); p.onChange(def); }} title={t('Double-click to reset')}>
        {p.icon && <Icon name={p.icon} />}{p.label}
      </span>
      <span className={cx('gz-slider-value', p.value !== def && 'gz-slider-value-changed')}>{shown}</span>
      <input type="range" min={min} max={max} step={1} value={p.value}
        onChange={(e) => p.onChange(Number(e.target.value))}
        onDoubleClick={() => p.onChange(def)}
        onKeyDown={(e) => {
          if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { e.preventDefault(); (e.target as HTMLInputElement).blur(); }
        }} />
    </label>
  );
}

/* ---------- Panels ---------- */
export function PanelSection({ title, action, children }: { title?: string; action?: React.ReactNode; children?: React.ReactNode }) {
  return (
    <section className="gz-section" aria-label={title}>
      {title && <div className="gz-section-head"><span>{title}</span>{action}</div>}
      {children}
    </section>
  );
}
export function Panel({ title, onClose, footer, children }: { title: string; onClose?: () => void; footer?: React.ReactNode; children?: React.ReactNode }) {
  return (
    <aside className="gz-panel" aria-label={title}>
      <div className="gz-panel-head"><span className="gz-panel-title">{title}</span>{onClose && <IconButton icon="close" label={t('Close')} shortcut="Esc" onClick={onClose} />}</div>
      <div className="gz-panel-body">{children}</div>
      {footer && <div className="gz-panel-foot">{footer}</div>}
    </aside>
  );
}
export function MetaList({ rows }: { rows: Array<[string, React.ReactNode]> }) {
  return (
    <dl className="gz-meta">
      {rows.map(([k, v], i) => <React.Fragment key={i}><dt>{k}</dt><dd>{v}</dd></React.Fragment>)}
    </dl>
  );
}

/* ---------- The keyboard's way back ---------- */
// What had the keyboard before a menu or a question opened. One can lead to the next (More, Settings, Problems):
// closing the last one leads back to where the first was opened.
let opener: HTMLElement | null = null;
const opened = () => {
  const f = document.activeElement as HTMLElement | null;
  if (!f || f === document.body) opener = null; else if (!f.closest('.app-scrim, .gz-menu')) opener = f;
};
const giveBack = () => { if (opener?.isConnected) opener.focus({ preventScroll: true }); };

/** Only the question on top can be clicked, reached with Tab or read. A message that comes later stays, so that it's said. */
function onlyTop(scrim: HTMLElement, gone = false) {
  const all = [...(scrim.parentElement?.children ?? [])] as HTMLElement[];
  const top = all.filter((e) => e.classList.contains('app-scrim') && !(gone && e === scrim)).pop();
  for (const e of all) e.inert = !!top && e !== top;
}

/* ---------- ContextMenu ---------- */
export type MenuItem =
  | { icon: IconName; label: string; shortcut?: string; danger?: boolean; disabled?: boolean; checked?: boolean; keepOpen?: boolean; run: () => void }
  | { header: string }
  | '-';
export function ContextMenu({ items, style, onDone }: { items: MenuItem[]; style?: React.CSSProperties; onDone: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  useState(opened);
  useLayoutEffect(() => { const el = box.current; return () => { if (el?.contains(document.activeElement)) giveBack(); }; }, []);
  // Up and down go through it, as in every menu, and start again at the other end.
  const keys = (e: React.KeyboardEvent) => {
    if (e.ctrlKey || e.altKey || e.shiftKey || e.metaKey || !['ArrowDown', 'ArrowUp', 'Home', 'End'].includes(e.key)) return;
    const all = [...e.currentTarget.querySelectorAll<HTMLElement>('button:not(:disabled)')];
    const at = all.indexOf(document.activeElement as HTMLElement);
    const to = e.key === 'Home' ? 0 : e.key === 'End' ? all.length - 1 : e.key === 'ArrowDown' ? at + 1 : at < 0 ? all.length - 1 : at - 1;
    e.preventDefault(); e.stopPropagation();
    all[(to + all.length) % all.length]?.focus();
  };
  return (
    <div ref={box} className="gz-menu" role="menu" style={style} onKeyDown={keys} onContextMenu={(e) => e.preventDefault()}>
      {items.map((it, i) =>
        it === '-' ? <div key={i} className="gz-menu-sep" role="separator" /> : 'header' in it ? <div key={i} className="gz-menu-head">{it.header}</div> : (
          <button key={i} type="button" role={it.checked == null ? 'menuitem' : 'menuitemradio'} aria-checked={it.checked} disabled={it.disabled}
            className={cx('gz-menu-item', it.danger && 'gz-menu-item-danger')}
            onClick={() => { if (!it.keepOpen) onDone(); it.run(); }} autoFocus={i === 0 || (i === 1 && typeof items[0] === 'object' && 'header' in items[0])}>
            <Icon name={it.checked ? 'check' : it.icon} /><span className="gz-menu-item-label">{it.label}</span>{it.shortcut && <Kbd keys={it.shortcut} />}
          </button>
        ))}
    </div>
  );
}

/* ---------- Toast ---------- */
export function Toast(p: { tone?: 'success' | 'neutral' | 'danger'; icon?: IconName; children?: React.ReactNode; actionLabel?: string; onAction?: () => void; onClose?: () => void }) {
  const tone = p.tone ?? 'neutral';
  const icon = p.icon ?? (tone === 'success' ? 'check' : tone === 'danger' ? 'alert' : 'info');
  return (
    <div className={cx('gz-toast', 'gz-toast-' + tone)} role={tone === 'danger' ? 'alert' : 'status'}>
      <span className="gz-toast-icon"><Icon name={icon} /></span>
      <span className="gz-toast-text">{p.children}</span>
      {p.actionLabel && <button type="button" className="gz-toast-action" onClick={p.onAction}>{p.actionLabel}</button>}
      {p.onClose && <IconButton icon="close" label={t('Dismiss')} className="gz-toast-close" onClick={p.onClose} tipPlacement="top" />}
    </div>
  );
}

/* ---------- EmptyState ---------- */
export function EmptyState({ onOpen, over, recent, onOpenRecent }: { onOpen: () => void; over: boolean; recent: string[]; onOpenRecent: (p: string) => void }) {
  return (
    <div className="gz-empty" data-over={over ? 'true' : undefined}>
      <Icon name="image" className="gz-empty-icon" />
      <h1 className="gz-empty-title">{over ? t('Drop to open') : t('Drop an image here')}</h1>
      <p className="gz-empty-hint">{t('or||between dropping an image here and the button that opens one')} <Button variant="primary" icon="folder-open" onClick={onOpen}>{t('Open…')}</Button> <Kbd keys="Ctrl+O" /></p>
      {recent.length > 0 && (
        <div className="gz-empty-recent">
          <div className="gz-empty-recent-head">{t('Recent||folders opened lately')}</div>
          {recent.map((r) => (
            <button key={r} type="button" className="gz-menu-item" onClick={() => onOpenRecent(r)}>
              <Icon name="folder" /><span className="gz-menu-item-label">{r}</span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/* ---------- Dialog ---------- */
export function Dialog({ title, children, actions, onCancel }: { title: string; children?: React.ReactNode; actions: React.ReactNode; onCancel: () => void }) {
  // One question can take another's place under the mouse. The second click of a double click, or a key still held
  // down, belongs to the one before and presses nothing here.
  const own = useRef({ mouse: false, key: false });
  const scrim = useRef<HTMLDivElement>(null), box = useRef<HTMLDivElement>(null);
  useState(opened);
  useLayoutEffect(() => {
    const el = scrim.current;
    if (!el) return;
    onlyTop(el);
    if (!el.contains(document.activeElement)) box.current?.focus({ preventScroll: true });
    return () => { onlyTop(el, true); giveBack(); };
  }, []);
  return (
    <div ref={scrim} className="app-scrim"
      onMouseDownCapture={(e) => { if (e.detail <= 1) own.current.mouse = true; }}
      onClickCapture={(e) => { if (e.detail > 1 && !own.current.mouse) { e.preventDefault(); e.stopPropagation(); } }}
      onKeyDownCapture={(e) => { if (!e.repeat) own.current.key = true; else if (e.key === 'Enter' && !own.current.key) e.preventDefault(); }}
      onMouseDown={(e) => { if (e.target === e.currentTarget) onCancel(); }}>
      <div ref={box} tabIndex={-1} className="app-dialog" role="dialog" aria-modal="true" aria-label={title}>
        <div className="gz-panel-title">{title}</div>
        {children && <div className="app-dialog-body">{children}</div>}
        <div className="app-dialog-actions">{actions}</div>
      </div>
    </div>
  );
}

export function useToggle(initial = false) {
  const [v, set] = useState(initial);
  return [v, () => set((x) => !x), set] as const;
}
