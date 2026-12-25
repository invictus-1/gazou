import { useCallback, useEffect, useState } from 'react';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { getVersion } from '@tauri-apps/api/app';
import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { api, DefaultStatus, errText, SortBy, WindowMode } from './api';
import { Prefs } from './prefs';
import { key, LANGUAGES, t } from './words';
import { autoUpdateOn, setAutoUpdate } from './Updates';
import { bold, Button, Dialog, Icon, SegmentedControl } from './ui';

export type Theme = 'system' | 'dark' | 'light' | 'midnight' | 'oled' | 'forest' | 'plum' | 'nightshade' | 'paper' | 'rose';
type Named = Exclude<Theme, 'system'>;

/** Every colour theme, in picker order. Their colours are in styles/tokens.css and styles/themes.css. */
export const THEMES: Array<{ value: Named; label: string; light?: boolean }> = [
  { value: 'dark', label: key('Dark') },
  { value: 'light', label: key('Light'), light: true },
  { value: 'midnight', label: key('Midnight') },
  { value: 'oled', label: key('True black') },
  { value: 'forest', label: key('Forest') },
  { value: 'plum', label: key('Plum') },
  { value: 'nightshade', label: key('Nightshade') },
  { value: 'paper', label: key('Paper'), light: true },
  { value: 'rose', label: key('Rose'), light: true },
];
export const isTheme = (t: unknown): t is Theme => t === 'system' || THEMES.some((x) => x.value === t);
export const isLightTheme = (t: Named) => !!THEMES.find((x) => x.value === t)?.light;

export const SORTS: Array<[SortBy, string]> = [
  ['windows', key('Same as File Explorer')], ['name', key('Name')], ['taken', key('Date taken')], ['modified', key('Date modified')], ['size', key('Size')], ['type', key('Type')],
];

/** Swatches drawn in each theme's own colours: a toolbar, a photo and the accent. */
function ThemePicker({ value, onChange }: { value: Theme; onChange: (t: Theme) => void }) {
  const option = (v: Theme, label: string, swatch: React.ReactNode) => (
    <button key={v} type="button" role="radio" aria-checked={value === v} className="app-theme" onClick={() => onChange(v)}>
      {swatch}
      <span className="app-theme-name">{value === v && <Icon name="check" />}{label}</span>
    </button>
  );
  const swatch = (t: Named) => <span className="app-theme-swatch" data-theme={t}><span className="app-theme-photo" /></span>;
  return (
    <div className="app-themes" role="radiogroup" aria-label={t('Theme')}>
      {option('system', t('Match Windows'), (
        <span className="app-theme-swatch app-theme-split" data-theme="dark">
          <span className="app-theme-half" data-theme="light" />
          <span className="app-theme-photo" />
        </span>
      ))}
      {THEMES.map((x) => option(x.value, t(x.label), swatch(x.value)))}
    </div>
  );
}

export function Switch({ checked, onChange, label }: { checked: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button type="button" role="switch" aria-checked={checked} aria-label={label} className="app-switch" onClick={() => onChange(!checked)}>
      <span className="app-switch-knob" />
    </button>
  );
}

function Row({ label, desc, children }: { label: string; desc?: React.ReactNode; children: React.ReactNode }) {
  return (
    <div className="app-set-row">
      <div className="app-set-text">
        <div className="app-set-label">{label}</div>
        {desc && <div className="app-set-desc">{desc}</div>}
      </div>
      <div className="app-set-control">{children}</div>
    </div>
  );
}

/** Where Pick or Reject moves images: a folder named `fallback` next to each image, or one chosen. */
function FolderChoice({ value, fallback, onChange }: { value: string; fallback: string; onChange: (v: string) => void }) {
  const choose = async () => {
    const dir = await openDialog({ directory: true, title: fallback === 'Picks' ? t('Move picks to') : t('Move rejects to'), defaultPath: value || undefined });
    if (typeof dir === 'string') onChange(dir);
  };
  return (
    <div className="app-set-folder">
      <span className="app-set-folder-path" title={value || undefined}>{value || bold(t('A **{name}** folder next to the image', { name: fallback }))}</span>
      <Button icon="folder-open" onClick={choose}>{t('Choose…')}</Button>
      {value && <Button variant="ghost" onClick={() => onChange('')}>{t('Reset')}</Button>}
    </div>
  );
}

/** Which image types open in Gazou, and the way to change it in Windows. */
function DefaultViewer() {
  const [status, setStatus] = useState<DefaultStatus | null>(null);
  const [opened, setOpened] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(() => { api.defaultStatus().then(setStatus).catch(() => {}); }, []);
  useEffect(() => {
    refresh();
    // Coming back from Windows Settings: show the new state.
    const un = getCurrentWindow().onFocusChanged(({ payload }) => { if (payload) refresh(); });
    return () => { un.then((f) => f()); };
  }, [refresh]);

  const all = !!status && status.types.every((t) => t.gazou);
  const none = !!status && status.types.every((t) => !t.gazou);
  const open = async () => {
    setError(null);
    try { await api.openDefaultApps(); setOpened(true); } catch (e) { setError(errText(e)); }
  };

  return (
    <section className="app-set-section">
      <h3>{t('Default viewer')}</h3>
      <div className="app-set-default">
        <div className={'app-set-default-head' + (all ? ' is-all' : '')}>
          <Icon name={all ? 'check' : 'image'} />
          <div>
            <strong>{!status ? t('Checking…') : all ? t('Gazou opens all your images') : none ? t("Gazou isn't your default viewer") : t('Gazou opens some image types')}</strong>
            <span>{all ? t('Double-click any image to open it here.') : t('Windows only lets you change this in its own Settings.')}</span>
          </div>
        </div>
        {status && (
          <div className="app-set-types">
            {status.types.map((t) => (
              <span key={t.label} className={'app-set-type' + (t.gazou ? ' is-on' : '')} title={t.exts.map((e) => '.' + e).join(' ')}>
                {t.gazou && <Icon name="check" />}{t.label}
              </span>
            ))}
          </div>
        )}
        {status && !status.registered ? (
          <p className="app-set-note">
            {t("This copy of Gazou isn't registered with Windows, so it can't be picked as the default yet. Install it with Gazou Setup, then come back here.")}
            {' '}<button type="button" className="app-link" onClick={() => api.openRepoPage('https://github.com/invictus-1/gazou/releases/latest')}>{t('Get Gazou Setup')}</button>
          </p>
        ) : !all && (
          <>
            <div><Button variant="primary" icon="external" onClick={open}>{t('Make Gazou the default…')}</Button></div>
            <p className="app-set-note">
              {opened
                ? bold(t("In Windows Settings, click each file type that doesn't say Gazou (.png, .gif…) and choose **Gazou**. If there's a **Set default** button at the top, that does them all at once. This page updates when you come back."))
                : bold(t("Opens Windows Settings → Default apps on Gazou's page, where you pick Gazou for each file type. Or right-click an image → **Open with** → **Choose another app** → Gazou → **Always**."))}
            </p>
          </>
        )}
        {error && <p className="app-set-note app-set-bad">{error}</p>}
      </div>
    </section>
  );
}

export function SettingsDialog(p: {
  onClose: () => void;
  theme: Theme; onTheme: (t: Theme) => void;
  film: boolean; onFilm: (v: boolean) => void;
  prefs: Prefs; onPrefs: (p: Prefs) => void;
  onCheckUpdates: () => void;
  onProblems: () => void;
  onLanguage: (lang: string) => void;
}) {
  const [version, setVersion] = useState('');
  const [auto, setAuto] = useState(autoUpdateOn);
  const [winMode, setWinMode] = useState<WindowMode | null>(null);
  useEffect(() => {
    getVersion().then(setVersion).catch(() => {});
    api.windowMode().then(setWinMode).catch(() => {});
  }, []);
  const [choice, setChoice] = useState<string | null>(null);
  const [notKept, setNotKept] = useState('');
  useEffect(() => { api.language().then((l) => setChoice(l.choice)).catch(() => {}); }, []);
  const changeLanguage = (v: string) => api.setLanguage(v).then((l) => { setNotKept(''); setChoice(l.choice); p.onLanguage(l.lang); }, (e) => setNotKept(errText(e)));
  const changeWinMode = (m: WindowMode) => { setWinMode(m); api.setWindowMode(m).catch(() => {}); };
  const set = <K extends keyof Prefs>(k: K) => (v: Prefs[K]) => p.onPrefs({ ...p.prefs, [k]: v });

  return (
    <Dialog title={t('Settings')} onCancel={p.onClose} actions={<><span className="gz-spacer" /><Button variant="primary" autoFocus onClick={p.onClose}>{t('Done')}</Button></>}>
      <div className="app-settings">
        <DefaultViewer />

        <section className="app-set-section">
          <h3>{t('Appearance')}</h3>
          {choice != null && (
            <Row label={t('Language')} desc={notKept || undefined}>
              <select className="app-select" aria-label={t('Language')} value={choice} onChange={(e) => changeLanguage(e.target.value)}>
                <option value="">{t('Same as Windows')}</option>
                {LANGUAGES.map(([v, name]) => <option key={v} value={v} lang={v}>{name}</option>)}
              </select>
            </Row>
          )}
          <div className="app-set-block">
            <div className="app-set-label">{t('Theme')}</div>
            <ThemePicker value={p.theme} onChange={p.onTheme} />
          </div>
          {winMode && (
            <Row label={t('Open Gazou')} desc={winMode === 'last'
              ? t('The way you left it: same size and place, maximized or fullscreen. The first time, maximized.')
              : winMode === 'maximized' ? t('Always maximized, whatever you did last time.') : t('Always fullscreen. Esc leaves it.')}>
              <SegmentedControl<WindowMode> label={t('Open Gazou')} value={winMode} onChange={changeWinMode}
                options={[{ value: 'last', label: t('As I left it') }, { value: 'maximized', label: t('Maximized') }, { value: 'fullscreen', label: t('Fullscreen') }]} />
            </Row>
          )}
          <Row label={t('Filmstrip')} desc={t('Thumbnails of the folder along the bottom. T shows or hides it.')}>
            <Switch label={t('Filmstrip')} checked={p.film} onChange={p.onFilm} />
          </Row>
        </section>

        <section className="app-set-section">
          <h3>{t('Viewing')}</h3>
          <Row label={t('Enlarge small images')} desc={t('Fit small images to the window too. Off: they open at their real size.')}>
            <Switch label={t('Enlarge small images')} checked={p.prefs.enlargeSmall} onChange={set('enlargeSmall')} />
          </Row>
          <Row label={t('Mouse wheel')} desc={t('Ctrl + wheel always zooms.')}>
            <SegmentedControl<Prefs['wheel']> label={t('Mouse wheel')} value={p.prefs.wheel} onChange={set('wheel')}
              options={[{ value: 'zoom', label: t('Zoom||what the mouse wheel does') }, { value: 'navigate', label: t('Next / previous||image: what the mouse wheel does') }]} />
          </Row>
          <Row label={t('Slideshow speed')}>
            <SegmentedControl<string> label={t('Slideshow speed')} value={String(p.prefs.slideshowSeconds)} onChange={(v) => set('slideshowSeconds')(Number(v))}
              options={[2, 4, 6, 10].map((s) => ({ value: String(s), label: t('{n} s||seconds', { n: s }) }))} />
          </Row>
        </section>

        <section className="app-set-section">
          <h3>{t('Folder')}</h3>
          <Row label={t('Sort images by')} desc={p.prefs.sortBy === 'windows'
            ? t('In the order the File Explorer window showing the folder uses, whatever you sorted it by there. With no window open, by name like Explorer.')
            : t('The order ← and → go through the folder.')}>
            <select className="app-select" aria-label={t('Sort images by')} value={p.prefs.sortBy} onChange={(e) => set('sortBy')(e.target.value as SortBy)}>
              {SORTS.map(([v, l]) => <option key={v} value={v}>{t(l)}</option>)}
            </select>
          </Row>
          {p.prefs.sortBy !== 'windows' && (
            <Row label={t('Reverse order')} desc={t('Newest, largest or Z first.')}>
              <Switch label={t('Reverse order')} checked={p.prefs.sortDesc} onChange={set('sortDesc')} />
            </Row>
          )}
        </section>

        <section className="app-set-section">
          <h3>{t('Pick and reject')}</h3>
          <Row label={t('Pick and reject')} desc={t("For sorting through a shoot: P picks, X rejects, Ctrl+1 to 5 gives stars, and the Sort and filter menu shows only picks, rejects or a rating. Marks are kept by Gazou; your files aren't changed unless you choose a move below.")}>
            <Switch label={t('Pick and reject')} checked={p.prefs.culling} onChange={set('culling')} />
          </Row>
          {p.prefs.culling && (
            <>
              <Row label={t('Move on after Pick or Reject')} desc={t('Go to the next image straight away.')}>
                <Switch label={t('Move on after Pick or Reject')} checked={p.prefs.advanceOnFlag} onChange={set('advanceOnFlag')} />
              </Row>
              <Row label={t('When you pick')} desc={p.prefs.pickAction === 'move' ? t('The image moves into the folder below, still marked as a pick. Ctrl+Z moves it back.') : t('The image is marked as a pick and stays where it is.')}>
                <select className="app-select" aria-label={t('When you pick')} value={p.prefs.pickAction} onChange={(e) => set('pickAction')(e.target.value as Prefs['pickAction'])}>
                  <option value="mark">{t('Just mark it')}</option>
                  <option value="move">{t('Move it to a folder')}</option>
                </select>
              </Row>
              {p.prefs.pickAction === 'move' && <FolderChoice value={p.prefs.pickFolder} fallback="Picks" onChange={set('pickFolder')} />}
              <Row label={t('When you reject')} desc={p.prefs.rejectAction === 'recycle' ? t('The image goes straight to the Recycle Bin. Ctrl+Z brings it back.')
                : p.prefs.rejectAction === 'move' ? t('The image moves into the folder below, still marked as a reject. Ctrl+Z moves it back.')
                : t('The image is marked and dimmed. Sort and filter → Move rejects to Recycle Bin clears them all at once.')}>
                <select className="app-select" aria-label={t('When you reject')} value={p.prefs.rejectAction} onChange={(e) => set('rejectAction')(e.target.value as Prefs['rejectAction'])}>
                  <option value="mark">{t('Just mark it')}</option>
                  <option value="recycle">{t('Move it to the Recycle Bin')}</option>
                  <option value="move">{t('Move it to a folder')}</option>
                </select>
              </Row>
              {p.prefs.rejectAction === 'move' && <FolderChoice value={p.prefs.rejectFolder} fallback="Rejects" onChange={set('rejectFolder')} />}
            </>
          )}
        </section>

        <section className="app-set-section">
          <h3>{t('Editing and files')}</h3>
          <Row label={t('Save rotations automatically')} desc={t('R writes the rotation to the file right away, losslessly for JPEG, with Undo. Off: rotate, then Save.')}>
            <Switch label={t('Save rotations automatically')} checked={p.prefs.autoSaveRotation} onChange={set('autoSaveRotation')} />
          </Row>
          <Row label={t('Ask before deleting')} desc={t('Deleted images go to the Recycle Bin either way.')}>
            <Switch label={t('Ask before deleting')} checked={p.prefs.confirmDelete} onChange={set('confirmDelete')} />
          </Row>
        </section>

        <section className="app-set-section">
          <h3>{t('Updates')}</h3>
          <Row label={t('Check for updates automatically')} desc={t("Once a day, from Gazou's GitHub releases.")}>
            <Switch label={t('Check for updates automatically')} checked={auto} onChange={(v) => { setAuto(v); setAutoUpdate(v); }} />
          </Row>
          <Row label={`Gazou ${version}`} desc={t('Free and open source (GPLv3). If you paid for it, you were scammed.')}>
            <Button icon="download" onClick={p.onCheckUpdates}>{t('Check now')}</Button>
          </Row>
        </section>

        <section className="app-set-section">
          <h3>{t('Problems')}</h3>
          <Row label={t('List of problems')} desc={t('What went wrong lately, to copy when you ask for help. No names of your files, and Gazou never sends it.')}>
            <Button icon="alert" onClick={p.onProblems}>{t('Look||button: opens the list of problems')}</Button>
          </Row>
        </section>
      </div>
    </Dialog>
  );
}
