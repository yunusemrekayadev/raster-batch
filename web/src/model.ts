export const formats = ['webp', 'jpeg', 'png'] as const;
export const edges = [640, 1280, 1920] as const;
export const maxFiles = 8;
export const maxBytes = 8 * 1024 * 1024;
export type Format = typeof formats[number];
export type Edge = typeof edges[number];
export type Status = 'awaiting' | 'queued' | 'processing' | 'ready' | 'failed';

export interface Artifact {
  format: Format;
  width: number;
  height: number;
  bytes: number;
  sha256: string;
}

export interface Job {
  id: string;
  filename: string;
  source_bytes: number;
  edge: Edge;
  formats: Format[];
  status: Status;
  attempts: number;
  error: string | null;
  outputs: Artifact[];
}

export interface UploadTicket { id: string; upload_url: string }

export function canSelect(files: readonly Pick<File, 'name' | 'size' | 'type'>[], existing: number) {
  return files.length > 0 && files.length + existing <= maxFiles && files.every((file) =>
    file.size > 0 && file.size <= maxBytes && Array.from(file.name).length <= 120 &&
    (/^image\/(jpeg|png|webp)$/.test(file.type) || (!file.type && /\.(jpe?g|png|webp)$/i.test(file.name))));
}

export function readableBytes(bytes: number, locale: 'en' | 'tr') {
  const unit = bytes >= 1024 * 1024 ? 'MiB' : bytes >= 1024 ? 'KiB' : 'B';
  const scale = unit === 'MiB' ? 1024 * 1024 : unit === 'KiB' ? 1024 : 1;
  return new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(bytes / scale) + ' ' + unit;
}

export function isActive(job: Job) {
  return job.status === 'queued' || job.status === 'processing';
}

export class RequestError extends Error {}

export async function request<T>(path: string, body?: unknown): Promise<T> {
  const response = await fetch('/api' + path, body === undefined ? undefined : {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'X-Raster-Workspace': '1' },
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    const { error } = await response.json().catch(() => ({ error: 'unavailable' })) as { error?: string };
    throw new RequestError(error ?? 'unavailable');
  }
  return response.status === 204 ? undefined as T : response.json() as Promise<T>;
}

export async function upload(file: File, url: string) {
  const response = await fetch(url, { method: 'PUT', credentials: 'omit', body: file });
  if (!response.ok) throw new RequestError('upload_problem');
}

export function failure(error: unknown) { return error instanceof RequestError ? error.message : 'unavailable'; }
