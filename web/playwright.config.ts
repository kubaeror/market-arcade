import { defineConfig, devices } from '@playwright/test'

const API_PORT = process.env.E2E_API_PORT ?? '8080'
const API_URL = (process.env.E2E_API_URL ?? `http://127.0.0.1:${API_PORT}`).replace(/\/$/, '')
const WEB_URL = process.env.E2E_WEB_URL ?? 'http://127.0.0.1:5173'
const WEB_PORT = new URL(WEB_URL).port || '5173'

/**
 * Deterministic E2E stack: a freshly started in-memory API server
 * (`TEST_HELPERS=1`, fixed WORLD_SEED) plus the Vite dev server proxying
 * `/api` and `/images`. The single-world server means specs run serially
 * (`workers: 1`) and each test creates isolated profiles that are retired
 * afterwards.
 *
 * Optional overrides: E2E_API_PORT, E2E_API_URL, E2E_WEB_URL,
 * E2E_OPERATOR_KEY, E2E_SESSION_SECRET (all default to local loopback ports).
 */
export default defineConfig({
  testDir: './e2e',
  outputDir: './test-results',
  // Baselines are committed per Playwright project under e2e/__screenshots__
  // so intentional UI changes are reviewable PNG diffs in the PR.
  snapshotPathTemplate: '{testDir}/__screenshots__/{projectName}/{arg}{ext}',
  timeout: 90_000,
  expect: { timeout: 15_000 },
  fullyParallel: false,
  workers: 1,
  retries: process.env.CI ? 1 : 0,
  reporter: [
    ['list'],
    ['html', { outputFolder: 'playwright-report', open: 'never' }],
  ],
  use: {
    baseURL: WEB_URL,
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
    video: 'off',
    actionTimeout: 20_000,
    navigationTimeout: 30_000,
  },
  projects: [
    {
      name: 'chromium',
      use: { ...devices['Desktop Chrome'], viewport: { width: 1440, height: 900 } },
    },
    {
      name: 'firefox',
      testMatch: /matrix-smoke\.spec\.ts/,
      use: { ...devices['Desktop Firefox'], viewport: { width: 1440, height: 900 } },
    },
    {
      name: 'webkit',
      testMatch: /matrix-smoke\.spec\.ts/,
      use: { ...devices['Desktop Safari'], viewport: { width: 1440, height: 900 } },
    },
  ],
  webServer: [
    {
      command: 'bash e2e/start-api.sh',
      url: `${API_URL}/api/health`,
      reuseExistingServer: false,
      timeout: 180_000,
      stdout: 'ignore',
      stderr: 'pipe',
    },
    {
      command: `npm run dev -- --host 127.0.0.1 --port ${WEB_PORT} --strictPort`,
      url: WEB_URL,
      reuseExistingServer: false,
      timeout: 120_000,
      stdout: 'ignore',
      stderr: 'pipe',
    },
  ],
})
