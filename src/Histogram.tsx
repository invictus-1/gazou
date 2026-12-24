import { useMemo } from 'react';
import { t } from './words';

/** Red, green, blue and brightness histograms of an image, from a scaled-down copy. */
export function Histogram({ img }: { img: HTMLImageElement }) {
  const paths = useMemo(() => {
    const k = Math.min(1, 300 / Math.max(img.naturalWidth, img.naturalHeight));
    const w = Math.max(1, Math.round(img.naturalWidth * k)), h = Math.max(1, Math.round(img.naturalHeight * k));
    const c = document.createElement('canvas');
    c.width = w; c.height = h;
    const g = c.getContext('2d', { willReadFrequently: true })!;
    g.drawImage(img, 0, 0, w, h);
    let data: Uint8ClampedArray;
    try { data = g.getImageData(0, 0, w, h).data; } catch { return null; }
    const bins = [new Float64Array(256), new Float64Array(256), new Float64Array(256), new Float64Array(256)];
    for (let i = 0; i < data.length; i += 4) {
      if (data[i + 3] < 8) continue;
      const r = data[i], gr = data[i + 1], b = data[i + 2];
      bins[0][r]++; bins[1][gr]++; bins[2][b]++;
      bins[3][Math.round(0.2126 * r + 0.7152 * gr + 0.0722 * b)]++;
    }
    // Scale to the tallest bin, ignoring the two ends (clipped pixels would flatten the rest).
    let max = 1;
    for (const b of bins) for (let i = 1; i < 255; i++) max = Math.max(max, b[i]);
    return bins.map((b) => {
      let d = 'M0 100';
      for (let i = 0; i < 256; i++) d += `L${(i / 255) * 256} ${100 - Math.min(100, (b[i] / max) * 100)}`;
      return d + 'L256 100Z';
    });
  }, [img]);
  if (!paths) return null;
  return (
    <svg className="app-histogram" viewBox="0 0 256 100" preserveAspectRatio="none" role="img" aria-label={t('Histogram')}>
      <path d={paths[0]} fill="rgba(255,69,58,.55)" />
      <path d={paths[1]} fill="rgba(48,209,88,.5)" />
      <path d={paths[2]} fill="rgba(10,132,255,.55)" />
      <path d={paths[3]} fill="none" stroke="var(--ink-muted)" strokeWidth="1" vectorEffect="non-scaling-stroke" />
    </svg>
  );
}
