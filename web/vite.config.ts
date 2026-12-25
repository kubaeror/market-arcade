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
      // Ratchet baseline: full-src coverage on 2026-12-25 after Phase E2 was
      // statements 75.10% (10,789/14,365), branches 68.89% (11,836/17,180),
      // functions 67.15% (2,950/4,393), lines 75.75% (10,233/13,508) with 804
      // tests / 178 files (on top of Games Arcade + D2a/D2b). Thresholds
      // ratchet up from 65/59/57/66 and stay ~9 points below measured values.
      thresholds: {
        statements: 66,
        branches: 60,
        functions: 58,
        lines: 67,
      },
    },
  },
})
