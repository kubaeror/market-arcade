/// <reference types="vitest/config" />
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import { defineConfig } from 'vite'

// https://vite.dev/config/
export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    proxy: {
      // Local dev: the Rust API runs on localhost:8080 (see `make dev-api`).
      '/api': 'http://localhost:8080',
      '/images': 'http://localhost:8080',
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
  },
})
