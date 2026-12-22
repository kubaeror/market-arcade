import { render, screen, waitFor } from '@testing-library/react'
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
