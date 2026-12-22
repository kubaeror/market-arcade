import { render, screen, waitFor } from '@testing-library/react'
import { Suspense, lazy } from 'react'

import { afterEach, describe, expect, it, vi } from 'vitest'

import { ErrorBoundary } from './ErrorBoundary'

function Bomb(): never {
  throw new Error('boom from render')
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  window.history.replaceState({}, '', '/')
  document.cookie = 'vault_session=; Max-Age=0; Path=/'
})

describe('ErrorBoundary reporting', () => {
  it('renders the recovery UI and reports sanitized client errors', async () => {
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {})
    const fetchMock = vi.fn(async () => ({ ok: true, status: 204 }) as Response)
    vi.stubGlobal('fetch', fetchMock)
    window.history.replaceState({}, '', '/market?code=QUERY_SECRET#frag')
    document.cookie = 'vault_session=COOKIE_SECRET'

    render(
      <ErrorBoundary>
        <Bomb />
      </ErrorBoundary>,
    )

    expect(await screen.findByText('boom from render')).toBeInTheDocument()
    await waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1))
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe('/api/client-errors')
    expect(init.credentials).toBe('omit')
    const body = String(init.body)
    expect(body).toContain('"message":"boom from render"')
    expect(body).toContain('"path":"/market"')
    expect(body).not.toContain('QUERY_SECRET')
    expect(body).not.toContain('COOKIE_SECRET')
    expect(consoleError).toHaveBeenCalled()
  })
})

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
