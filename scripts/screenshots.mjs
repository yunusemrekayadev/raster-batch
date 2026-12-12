import { mkdir } from 'node:fs/promises';
import { chromium } from '@playwright/test';

await mkdir('docs/screenshots', { recursive: true });
const origin = process.env.RASTER_TEST_URL ?? 'http://127.0.0.1:4209';
const browser = await chromium.launch();
try {
  const desktop = await browser.newPage({ viewport: { width: 1440, height: 1040 } });
  await desktop.goto(origin + '/en');
  await desktop.getByText('No conversion jobs yet.').waitFor();
  await ready(desktop);
  await desktop.screenshot({ path: 'docs/screenshots/workspace-en.png', fullPage: true });

  await desktop.getByRole('button', { name: 'Use sample image' }).click();
  await desktop.getByRole('checkbox', { name: /^JPEG/ }).check();
  await desktop.getByRole('button', { name: 'Convert batch', exact: true }).click();
  await desktop.locator('.job').getByText('Ready', { exact: true }).waitFor();
  await desktop.screenshot({ path: 'docs/screenshots/results-en.png', fullPage: true });

  const mobile = await browser.newPage({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });
  await mobile.goto(origin + '/tr');
  await mobile.getByText('Henüz dönüştürme işi yok.').waitFor();
  await ready(mobile);
  await mobile.screenshot({ path: 'docs/screenshots/workspace-tr.png', fullPage: true });
} finally { await browser.close(); }

async function ready(page) {
  await page.evaluate(async () => { await document.fonts.ready; await document.querySelector('.sample img')?.decode(); });
}
