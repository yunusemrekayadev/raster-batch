import { describe, expect, it } from 'vitest';
import { canSelect, maxBytes, readableBytes } from './model';
import { errorText, t } from './i18n';

describe('batch selection', () => {
  const jpeg = { name: 'lake.jpg', size: maxBytes, type: 'image/jpeg' };

  it('accepts supported files and the maximum batch size', () => {
    expect(canSelect([jpeg], 7)).toBe(true);
    expect(canSelect([{ ...jpeg, type: '' }], 0)).toBe(true);
  });

  it('rejects oversize files, empty files and unsupported formats', () => {
    expect(canSelect([jpeg], 8)).toBe(false);
    expect(canSelect([{ ...jpeg, size: maxBytes + 1 }], 0)).toBe(false);
    expect(canSelect([{ ...jpeg, size: 0 }], 0)).toBe(false);
    expect(canSelect([{ name: 'a.gif', size: 100, type: 'image/gif' }], 0)).toBe(false);
  });

  it('localizes sizes, job state and unrecognized service errors', () => {
    expect(readableBytes(1536, 'en')).toBe('1.5 KiB');
    expect(readableBytes(1536, 'tr')).toBe('1,5 KiB');
    expect(t('tr', 'ready')).toBe('Hazır');
    expect(errorText('en', 'unknown')).toBe(t('en', 'unavailable'));
  });
});
