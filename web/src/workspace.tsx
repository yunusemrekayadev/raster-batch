import { useCallback, useEffect, useRef, useState } from 'react';
import type { MouseEvent } from 'react';
import { Icon } from './icons';
import { errorText, t, type Locale } from './i18n';
import {
  canSelect, edges, failure, formats, isActive, readableBytes, request, upload,
  type Edge, type Format, type Job, type UploadTicket,
} from './model';
import { Queue } from './queue';

function routeLocale(): Locale { return location.pathname === '/tr' ? 'tr' : 'en'; }

export function Workspace() {
  const [locale, setLocale] = useState<Locale>(routeLocale);
  const [selected, setSelected] = useState<File[]>([]);
  const [formatsToUse, setFormats] = useState<Format[]>(['webp']);
  const [edge, setEdge] = useState<Edge>(1280);
  const [dragging, setDragging] = useState(false);
  const [jobs, setJobs] = useState<Job[]>([]);
  const [busy, setBusy] = useState(false);
  const [sampleBusy, setSampleBusy] = useState(false);
  const [jobAction, setJobAction] = useState<string>();
  const [sending, setSending] = useState<string>();
  const [booted, setBooted] = useState(false);
  const [loadError, setLoadError] = useState('');
  const [error, setError] = useState('');
  const [notice, setNotice] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const sequence = useRef(0);
  const other = locale === 'en' ? 'tr' : 'en';

  const refresh = useCallback(async () => {
    const id = ++sequence.current;
    try {
      const result = await request<Job[]>('/jobs');
      if (id === sequence.current) {
        setJobs(result);
        setBooted(true);
        setLoadError('');
      }
    } catch (cause) {
      if (id === sequence.current) setLoadError(failure(cause));
    }
  }, []);

  useEffect(() => { void refresh(); }, [refresh]);
  const active = jobs.some(isActive) || busy;
  useEffect(() => {
    const interval = window.setInterval(() => {
      if (document.visibilityState === 'visible') void refresh();
    }, active ? 1000 : 4500);
    return () => window.clearInterval(interval);
  }, [active, refresh]);

  useEffect(() => {
    const restore = () => setLocale(routeLocale());
    window.addEventListener('popstate', restore);
    return () => window.removeEventListener('popstate', restore);
  }, []);

  useEffect(() => { document.documentElement.lang = locale; }, [locale]);

  function changeLanguage(event: MouseEvent<HTMLAnchorElement>) {
    if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
    event.preventDefault();
    history.pushState(null, '', '/' + other + location.hash);
    setLocale(other);
  }

  function addFiles(files: File[]) {
    setNotice(false);
    if (!canSelect(files, selected.length)) {
      setError('invalid_files');
      return;
    }
    setError('');
    setSelected((current) => current.concat(files));
  }

  async function sample() {
    setSampleBusy(true);
    try {
      const response = await fetch('/media/alpine-lake.jpg');
      if (!response.ok) throw new Error('Sample unavailable');
      addFiles([new File([await response.blob()], 'alpine-lake.jpg', { type: 'image/jpeg' })]);
    } catch {
      setError('unavailable');
    } finally { setSampleBusy(false); }
  }

  async function start() {
    if (busy || !selected.length || !formatsToUse.length) return;
    setError('');
    setNotice(false);
    setBusy(true);
    try {
      const tickets = await request<UploadTicket[]>('/jobs', {
        files: selected.map((file) => ({ name: file.name, bytes: file.size })),
        formats: formatsToUse,
        edge,
      });
      void refresh();
      let complete = 0;
      for (const [index, ticket] of tickets.entries()) {
        const file = selected[index];
        if (!file) continue;
        setSending(ticket.id);
        try {
          await upload(file, ticket.upload_url);
          await request('/jobs/' + ticket.id + '/queue', {});
          complete++;
        } catch { setError('upload_problem'); }
      }
      setSelected([]);
      setNotice(complete === tickets.length);
    } catch (cause) { setError(failure(cause)); }
    finally { setSending(undefined); setBusy(false); await refresh(); }
  }

  async function changeJob(id: string, command: 'queue' | 'discard' | 'retry') {
    setJobAction(id);
    setError('');
    setNotice(false);
    try { await request('/jobs/' + id + '/' + command, {}); }
    catch (cause) { setError(failure(cause)); }
    finally { setJobAction(undefined); await refresh(); }
  }

  return <>
    <a href="#main" className="skip">{t(locale, 'skip')}</a>
    <header className="topbar">
      <div className="wrap topbar-inner">
        <a href="#main" className="brand"><img src="/media/mark.svg" width="40" height="40" alt="" />Raster Batch</a>
        <nav aria-label={t(locale, 'workspace')}>
          <a href="#main" aria-current="page">{t(locale, 'workspace')}</a>
          <a href="#jobs">{t(locale, 'history')}</a>
        </nav>
        <a href={'/' + other} onClick={changeLanguage} className="button language" lang={other}
          aria-label={other === 'en' ? 'EN · English' : 'TR · Türkçe'}><Icon name="globe" /> {other.toUpperCase()}</a>
      </div>
    </header>
    <main id="main" tabIndex={-1} className="wrap workspace">
      <div className="intro">
        <h1>{t(locale, 'title')}</h1>
        <p>{t(locale, 'subtitle')}</p>
      </div>
      {error && <p className="message error" role="alert">{errorText(locale, error)}</p>}
      {loadError && <p className="message error" role="alert">{errorText(locale, loadError)}</p>}
      {notice && <p className="message success" role="status">{t(locale, 'batchQueued')}</p>}
      <div className="main-grid">
        <div className="stack">
          <section className="panel upload-panel" aria-labelledby="upload-title">
            <div className="panel-heading">
              <h2 id="upload-title">{t(locale, 'uploads')}</h2>
              <p>{t(locale, 'uploadHelp')}</p>
            </div>
            <div className={'drop' + (dragging ? ' dragging' : '')}
              onDragEnter={(event) => { event.preventDefault(); if (!busy && !sampleBusy) setDragging(true); }}
              onDragOver={(event) => event.preventDefault()}
              onDragLeave={(event) => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDragging(false); }}
              onDrop={(event) => {
                event.preventDefault();
                setDragging(false);
                if (!busy && !sampleBusy) addFiles(Array.from(event.dataTransfer.files));
              }}>
              <span className="upload-icon"><Icon name="upload" /></span>
              <strong>{t(locale, 'drop')}</strong>
              <p>{t(locale, 'sizeLimit')}</p>
              <button type="button" className="button" onClick={() => input.current?.click()} disabled={busy || sampleBusy}>
                {t(locale, 'choose')}
              </button>
              <input type="file" id="source-files" ref={input} hidden accept="image/jpeg,image/png,image/webp,.jpg,.jpeg,.png,.webp"
                multiple onChange={(event) => {
                  const files = Array.from(event.currentTarget.files ?? []);
                  if (files.length) addFiles(files);
                  event.currentTarget.value = '';
                }} />
            </div>
            {selected.length > 0 && <ul className="selected" aria-label={t(locale, 'selected')}>
              {selected.map((file, index) => <li key={file.name + ':' + index}>
                <span className="file-icon"><Icon name="image" /></span>
                <span className="file-name"><strong>{file.name}</strong><small>{readableBytes(file.size, locale)}</small></span>
                <button className="icon-button" type="button" aria-label={t(locale, 'remove') + ' ' + file.name}
                  disabled={busy} onClick={() => setSelected((files) => files.filter((_, current) => current !== index))}><Icon name="close" /></button>
              </li>)}
            </ul>}
          </section>
          <Queue locale={locale} jobs={jobs} booted={booted} sending={sending} busy={busy || Boolean(jobAction)}
            refresh={() => void refresh()} changeJob={(id, command) => void changeJob(id, command)} />
        </div>
        <aside className="stack">
          <section className="panel settings" aria-labelledby="output-title">
            <div className="panel-heading alongside">
              <span className="feature-icon"><Icon name="sliders" /></span>
              <h2 id="output-title">{t(locale, 'output')}</h2>
            </div>
            <fieldset disabled={busy}>
              <legend>{t(locale, 'format')}</legend>
              {formats.map((format) => <label className="format-option" key={format}>
                <span><strong>{format.toUpperCase()}</strong><small>{t(locale, ({ webp: 'webpHelp', jpeg: 'jpegHelp', png: 'pngHelp' } as const)[format])}</small></span>
                <input type="checkbox" checked={formatsToUse.includes(format)} onChange={(event) =>
                  setFormats((current) => event.target.checked ? [...current, format] : current.filter((entry) => entry !== format))} />
              </label>)}
            </fieldset>
            <fieldset disabled={busy}>
              <legend>{t(locale, 'edge')}</legend>
              <div className="edge-options">
                {edges.map((value) => <label key={value} className="edge-option">
                  <input type="radio" name="output-edge" value={value} checked={value === edge} onChange={() => setEdge(value)} />
                  <span>{value} px</span>
                </label>)}
              </div>
              <p>{t(locale, 'edgeHelp')}</p>
            </fieldset>
            <button className="button accent" type="button" disabled={!booted || busy || sampleBusy || !selected.length || !formatsToUse.length}
              onClick={() => void start()}>{t(locale, busy ? 'sending' : 'start')} <Icon name="arrow" /></button>
          </section>
          <section className="panel sample" aria-labelledby="sample-title">
            <img src="/media/alpine-lake.jpg" width="1672" height="941" alt={t(locale, 'sampleAlt')} />
            <div className="sample-details">
              <div><h2 id="sample-title">{t(locale, 'sample')}</h2><p>{t(locale, 'sampleName')} · JPEG</p></div>
              <button className="button" type="button" onClick={() => void sample()} disabled={busy || sampleBusy}>
                {t(locale, 'useSample')}
              </button>
            </div>
          </section>
        </aside>
      </div>
    </main>
    <footer className="wrap footer"><strong>Raster Batch</strong><span>{t(locale, 'footer')}</span></footer>
  </>;
}
