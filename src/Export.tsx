import { useEffect, useMemo, useState } from 'react';
import { save as saveDialog } from '@tauri-apps/plugin-dialog';
import { Keep, formatBytes, inDir } from './api';
import { editedSize, encode, Edits } from './edit';
import { Prefs } from './prefs';
import { Button, Dialog, SegmentedControl, Slider } from './ui';
import { t } from './words';

type Format = Prefs['exportFormat'];
const LONG_EDGES = [3840, 2560, 1920, 1280, 800];

/**
 * Save a copy for sharing: another format, a smaller size, a lower quality, with or without the
 * photo's information. Shows how big the file will be before you save it.
 */
export function ExportDialog(p: {
  src: HTMLImageElement; edits: Edits; path: string; defaultDir: string;
  prefs: Prefs; onPrefs: (p: Prefs) => void;
  onExport: (to: string, bytes: Uint8Array, keep: Keep) => Promise<boolean>; onClose: () => void;
}) {
  const full = useMemo(() => editedSize(p.src, p.edits), [p.src, p.edits]);
  const [format, setFormat] = useState<Format>(p.prefs.exportFormat);
  const [quality, setQuality] = useState(p.prefs.exportQuality);
  const [keep, setKeep] = useState<Keep>(p.prefs.exportKeep);
  const [long, setLong] = useState<number | 'original'>('original');
  const [estimate, setEstimate] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);

  const longest = Math.max(full.w, full.h);
  const k = long === 'original' || long >= longest ? 1 : long / longest;
  const size = { w: Math.max(1, Math.round(full.w * k)), h: Math.max(1, Math.round(full.h * k)) };
  const lossy = format !== 'png';
  const opts = { width: size.w, height: size.h, quality: lossy ? quality / 100 : undefined };

  // The real encoder, a moment after the settings stop changing, for the file size.
  useEffect(() => {
    let live = true;
    setEstimate(null);
    const t = window.setTimeout(() => {
      encode(p.src, p.edits, format, opts).then((b) => live && setEstimate(b.length), () => {});
    }, 350);
    return () => { live = false; clearTimeout(t); };
  }, [format, quality, size.w, size.h]); // eslint-disable-line react-hooks/exhaustive-deps

  async function go() {
    const name = p.path.split(/[\\/]/).pop()!.replace(/\.[^.]+$/, '');
    const suffix = k < 1 ? `-${size.w}px` : '-export';
    const to = await saveDialog({
      defaultPath: inDir(p.defaultDir, `${name}${suffix}.${format}`),
      filters: [{ name: { jpg: 'JPEG', png: 'PNG', webp: 'WebP' }[format], extensions: [format] }],
    });
    if (!to) return;
    setBusy(true);
    p.onPrefs({ ...p.prefs, exportFormat: format, exportQuality: quality, exportKeep: keep });
    try {
      const bytes = await encode(p.src, p.edits, to.split('.').pop()!.toLowerCase(), opts);
      if (await p.onExport(to, bytes, keep)) p.onClose();
    } finally { setBusy(false); }
  }

  return (
    <Dialog title={t('Export a copy')} onCancel={p.onClose} actions={<>
      <span className="app-export-estimate">{estimate == null ? t('Working out the size…') : t('About {size}', { size: formatBytes(estimate) })}</span>
      <span className="gz-spacer" />
      <Button variant="ghost" onClick={p.onClose}>{t('Cancel')}</Button>
      <Button variant="primary" icon="export" disabled={busy} onClick={go}>{busy ? t('Exporting…') : t('Export…')}</Button>
    </>}>
      <div className="app-export">
        <div className="app-export-row">
          <span>{t('Format')}</span>
          <SegmentedControl<Format> label={t('Format')} value={format} onChange={setFormat}
            options={[{ value: 'jpg', label: 'JPEG' }, { value: 'png', label: 'PNG' }, { value: 'webp', label: 'WebP' }]} />
        </div>
        {lossy && (
          <div className="app-export-row app-export-slider">
            <Slider label={t('Quality')} min={40} max={100} defaultValue={85} value={quality} onChange={setQuality} />
          </div>
        )}
        <div className="app-export-row">
          <span>{t('Size||of a picture, in pixels')}</span>
          <SegmentedControl<string> label={t('Size||of a picture, in pixels')} value={String(long)} onChange={(v) => setLong(v === 'original' ? 'original' : Number(v))}
            options={[{ value: 'original', label: t('Original||size') }, ...LONG_EDGES.filter((e) => e < longest).map((e) => ({ value: String(e), label: String(e) }))]} />
        </div>
        <div className="app-export-dims">{k < 1 ? t('{w} × {h} pixels (longest side {long})', { ...size, long: Math.max(size.w, size.h) }) : t('{w} × {h} pixels', size)}</div>
        <div className="app-export-row">
          <span>{t('Photo info')}</span>
          <SegmentedControl<Keep> label={t('Photo info')} value={keep} onChange={setKeep}
            options={[{ value: 'all', label: t('Keep all||what a photo says about itself') }, { value: 'nolocation', label: t('No location||only leave out where a photo was taken') }, { value: 'none', label: t('Remove all||what a photo says about itself') }]} />
        </div>
        <p className="app-export-note">
          {format === 'jpg'
            ? keep === 'all' ? t('Camera, date taken and location stay in the copy.') : keep === 'nolocation' ? t('Camera and date taken stay; where it was taken is removed.') : t('The copy has no camera, date or location information.')
            : t('PNG and WebP copies are saved without photo information.')}
        </p>
      </div>
    </Dialog>
  );
}
