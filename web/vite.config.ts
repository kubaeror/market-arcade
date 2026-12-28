/// <reference types="vitest/config" />
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import { defineConfig } from 'vite'

// Local dev proxies to the Rust API on localhost:8080 (`make dev-api`).
// Playwright E2E can redirect the proxy with E2E_API_URL / E2E_API_PORT.
const apiProxyTarget = (
  process.env.E2E_API_URL ??
  (process.env.E2E_API_PORT
    ? `http://127.0.0.1:${process.env.E2E_API_PORT}`
    : 'http://localhost:8080')
).replace(/\/$/, '')

// https://vite.dev/config/
export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    proxy: {
      '/api': apiProxyTarget,
      '/images': apiProxyTarget,
    },
  },
  build: {
    // Main shell chunk is ~504 kB minified (~150 kB gzip); pages are split
    // per-route. Keep the advisory above that baseline without hiding growth.
    chunkSizeWarningLimit: 650,
  },
  test: {
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    // Playwright specs live in e2e/ and are run via `npm run e2e`.
    include: ['src/**/*.{test,spec}.{ts,tsx}'],
    // Heavy jsdom interaction suites (trade builder/directories) can exceed
    // Vitest's 5s default on loaded shared runners; assertions are unchanged.
    testTimeout: 15_000,
    coverage: {
      provider: 'v8',
      reporter: ['text-summary', 'json-summary', 'html'],
      reportsDirectory: './coverage',
      include: ['src/**/*.{ts,tsx}'],
      // Tests/setup are not production code; `types.ts` is declarations only
      // and `main.tsx` is the browser bootstrap mount point.
      exclude: [
        'src/**/*.{test,spec}.{ts,tsx}',
        'src/test/**',
        'src/api/types.ts',
        'src/main.tsx',
      ],
      // Ratchet baseline: full-src coverage on 2026-12-28 after the
      // economy-depth release + T59 fixes was statements 75.57%
      // (14,814/19,602), branches 68.68% (16,199/23,585), functions 67.44%
      // (3,964/5,877), lines 76.18% (14,078/18,478) with 1,185 tests / 234
      // files. Thresholds stay ~9 points below measured values.
      thresholds: {
        statements: 66,
        branches: 60,
        functions: 58,
        lines: 67,
      },
    },
  },
})
