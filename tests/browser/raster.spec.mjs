import { createHash, randomUUID } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { expect, test } from '@playwright/test';
import AxeBuilder from '@axe-core/playwright';

test('uploads directly to object storage, converts and downloads checksummed variants', async ({ page }) => {
  await page.goto('/en');
  await page.getByRole('button', { name: 'Use sample image' }).click();
  await page.getByRole('checkbox', { name: /^JPEG/ }).check();
  await page.getByRole('radio', { name: '640 px' }).check();
  const storageRequest = page.waitForRequest((request) => request.method() === 'PUT' && new URL(request.url()).port === '4210');
  await page.getByRole('button', { name: 'Convert batch', exact: true }).click();
  expect((await storageRequest).url()).toContain('content-length');
  const row = page.locator('.job').filter({ hasText: 'alpine-lake.jpg' });
  await expect(row.getByText('Ready', { exact: true })).toBeVisible({ timeout: 25_000 });
  await expect(row.getByText('640 × 360', { exact: false }).first()).toBeVisible();
  await row.getByText('Checksums').click();
  const checksum = await row.locator('code').first().textContent();
  expect(checksum).toMatch(/^[a-f0-9]{64}$/);
  const downloadEvent = page.waitForEvent('download');
  await row.getByRole('link', { name: 'WEBP · Download' }).click();
  const download = await downloadEvent;
  expect(download.suggestedFilename()).toBe('alpine-lake-640x360.webp');
  expect(createHash('sha256').update(await readFile(await download.path())).digest('hex')).toBe(checksum);
  await page.getByRole('link', { name: /Türkçe/ }).click();
  await expect(page.getByRole('heading', { name: 'İş geçmişi' })).toBeVisible();
  await expect(row.getByText('Hazır', { exact: true })).toBeVisible();
  await page.reload();
  await expect(page.locator('.job')).toHaveCount(1);
});

test('invalid image content fails cleanly and another workspace cannot access job metadata', async ({ page, browser }) => {
  const filename = 'invalid-' + randomUUID().slice(0, 8) + '.png';
  await page.goto('/en');
  await page.locator('#source-files').setInputFiles({ name: filename, mimeType: 'image/png', buffer: Buffer.from('no raster pixels') });
  await page.getByRole('button', { name: 'Convert batch', exact: true }).click();
  const row = page.locator('.job').filter({ hasText: filename });
  await expect(row.getByText('Failed', { exact: true })).toBeVisible({ timeout: 25_000 });
  await expect(row.getByText('The source could not be opened as JPG, PNG or WebP.')).toBeVisible();
  const id = await row.getAttribute('data-job');
  const stranger = await browser.newContext();
  try {
    const viewer = await stranger.newPage();
    await viewer.goto('/en');
    await expect(viewer.getByText('No conversion jobs yet.')).toBeVisible();
    const response = await viewer.request.post('/api/jobs/' + id + '/queue', { data: {}, headers: { 'X-Raster-Workspace': '1' } });
    expect(response.status()).toBe(404);
  } finally { await stranger.close(); }
});

test('the object store rejects a size that differs from the signed ticket', async ({ page }) => {
  await page.goto('/en');
  await expect(page.getByText('No conversion jobs yet.')).toBeVisible();
  const result = await page.request.post('/api/jobs', {
    headers: { 'X-Raster-Workspace': '1' },
    data: { files: [{ name: 'fixed-size.png', bytes: 8 }], edge: 640, formats: ['png'] },
  });
  expect(result.status()).toBe(201);
  const [ticket] = await result.json();
  const upload = await page.request.put(ticket.upload_url, { data: Buffer.alloc(9) });
  expect(upload.status()).toBe(403);
});

test('Turkish mobile controls support keyboard navigation and automated accessibility', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/tr');
  await expect(page.getByRole('heading', { level: 1, name: 'Toplu görsel dönüştürme' })).toBeVisible();
  await page.keyboard.press('Tab');
  await expect(page.getByRole('link', { name: 'İçeriğe geç' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('main')).toBeFocused();
  await page.getByRole('button', { name: 'Örnek görseli kullan' }).click();
  await expect(page.getByText('alpine-lake.jpg')).toBeVisible();
  await page.getByRole('link', { name: /English/ }).click();
  await expect(page.getByText('alpine-lake.jpg')).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  const report = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa']).analyze();
  expect(report.violations).toEqual([]);
});
