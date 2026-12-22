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
    // Main shell chunk is ~440 kB minified (~135 kB gzip); pages are split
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
      // Coverage baseline measured on 2026-12-22 after the merged F2/F4/
      // read-model/web-quality waves: statements 44.3%, branches 36.5%,
      // functions 36.0%, lines 45.0%. Thresholds keep the conservative floor
      // established at the initial gate; raise them with new tests.
      thresholds: {
        statements: 38,
        branches: 30,
        functions: 30,
        lines: 38,
      },
    },
  },
})
