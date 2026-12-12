import { Icon } from './icons';
import { t, errorText, type Locale } from './i18n';
import { readableBytes, type Job } from './model';

interface Props {
  locale: Locale;
  jobs: Job[];
  booted: boolean;
  sending?: string;
  busy: boolean;
  refresh(): void;
  changeJob(id: string, command: 'queue' | 'discard' | 'retry'): void;
}

export function Queue({ locale, jobs, booted, sending, busy, refresh, changeJob }: Props) {
  return <section id="jobs" className="panel queue" aria-labelledby="jobs-title">
    <div className="panel-heading queue-heading">
      <div><h2 id="jobs-title">{t(locale, 'history')}</h2><p>{t(locale, 'historyHelp')}</p></div>
      <button className="icon-button" type="button" aria-label={t(locale, 'refresh')} title={t(locale, 'refresh')} onClick={refresh}>
        <Icon name="refresh" />
      </button>
    </div>
    {jobs.length > 0 ? <>
      <div className="job-header" aria-hidden="true"><span>{t(locale, 'source')}</span><span>{t(locale, 'state')}</span><span>{t(locale, 'outputs')}</span></div>
      <ul className="job-list">
        {jobs.map((job) => {
          const status = sending === job.id && job.status === 'awaiting' ? 'uploading' : job.status;
          const retryable = job.status === 'failed' && ['temporary', 'interrupted'].includes(job.error ?? '');
          return <li className="job" key={job.id} data-job={job.id}>
            <div className="job-file">
              <span className="file-icon"><Icon name="image" /></span>
              <div className="file-name"><strong>{job.filename}</strong><small>{readableBytes(job.source_bytes, locale)} · {job.edge} px</small></div>
            </div>
            <div>
              <span className={'status ' + status}>{t(locale, status)}</span>
              {job.attempts > 1 && <small className="attempts">{t(locale, 'attempts')} {job.attempts}</small>}
            </div>
            <div className="job-results">
              {job.outputs.map((output) => <div className="result" key={output.format}>
                <a className="button download" href={'/api/jobs/' + job.id + '/outputs/' + output.format}
                  aria-label={output.format.toUpperCase() + ' · ' + t(locale, 'download')}><Icon name="download" /> {output.format.toUpperCase()}</a>
                <small>{output.width} × {output.height} · {readableBytes(output.bytes, locale)}</small>
              </div>)}
              {job.outputs.length > 0 && <details className="checksums">
                <summary>{t(locale, 'verify')}</summary>
                {job.outputs.map((output) => <div className="checksum" key={output.format}><strong>{output.format.toUpperCase()} · SHA-256</strong>
                  <code>{output.sha256}</code></div>)}
              </details>}
              {job.status === 'failed' && job.error && <small className="row-error">{errorText(locale, job.error)}</small>}
              {retryable && <button className="button" type="button" disabled={busy} onClick={() => changeJob(job.id, 'retry')}>{t(locale, 'retry')}</button>}
              {status === 'awaiting' && <div className="job-actions">
                <button className="button" type="button" disabled={busy} onClick={() => changeJob(job.id, 'queue')}>{t(locale, 'complete')}</button>
                <button className="button" type="button" disabled={busy} onClick={() => changeJob(job.id, 'discard')}>{t(locale, 'discard')}</button>
              </div>}
            </div>
          </li>;
        })}
      </ul>
      <p className="queue-footer" aria-live="polite">{t(locale, 'jobsShown')} · {jobs.length}</p>
    </> : <div className="empty" role="status"><Icon name="image" /><p>{t(locale, booted ? 'empty' : 'loading')}</p></div>}
  </section>;
}
