import { render, screen } from '@testing-library/react'
import { Suspense, lazy } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { ErrorBoundary } from './ErrorBoundary'

afterEach(() => {
  vi.restoreAllMocks()
})

describe('ErrorBoundary', () => {
  it('renders children when there is no error', () => {
    render(
      <ErrorBoundary>
        <p>Healthy page</p>
      </ErrorBoundary>,
    )
    expect(screen.getByText('Healthy page')).toBeInTheDocument()
  })

  it('catches a rejected lazy route chunk and offers a recovery action', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const BrokenPage = lazy(() =>
      Promise.reject(new Error('Failed to fetch dynamically imported module: /assets/BrokenPage.js')),
    )
    render(
      <ErrorBoundary>
        <Suspense fallback={<p>Loading page…</p>}>
          <BrokenPage />
        </Suspense>
      </ErrorBoundary>,
    )
    expect(await screen.findByRole('heading', { name: /Something broke/i })).toBeInTheDocument()
    expect(screen.getByText(/A page failed to load/i)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Reload application/i })).toBeInTheDocument()
  })
})
