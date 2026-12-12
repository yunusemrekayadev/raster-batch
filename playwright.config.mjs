import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: 'tests/browser',
  outputDir: 'test-results/browser',
  workers: 1,
  forbidOnly: Boolean(process.env.CI),
  use: {
    baseURL: process.env.RASTER_TEST_URL ?? 'http://127.0.0.1:4209',
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
  },
});
