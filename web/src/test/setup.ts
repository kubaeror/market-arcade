import '@testing-library/jest-dom/vitest'
import { cleanup, configure } from '@testing-library/react'
import { afterEach } from 'vitest'

// Full-suite runs execute many jsdom files in parallel; keep async queries
// from flaking under CPU load without weakening their assertions.
configure({ asyncUtilTimeout: 5_000 })

afterEach(() => {
  cleanup()
})
