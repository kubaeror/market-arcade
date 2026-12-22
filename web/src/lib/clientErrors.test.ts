import { afterEach, describe, expect, it, vi } from 'vitest'

import { buildClientErrorPayload, clientErrorEndpoint, reportClientError } from './clientErrors'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
  vi.restoreAllMocks()
  window.history.replaceState({}, '', '/')
})

describe('client error reporting', () => {
  it('defaults to /api/client-errors and can be overridden or disabled', () => {
    expect(clientErrorEndpoint()).toBe('/api/client-errors')
    vi.stubEnv('VITE_CLIENT_ERROR_ENDPOINT', ' /custom-errors ')
    expect(clientErrorEndpoint()).toBe('/custom-errors')
    vi.stubEnv('VITE_CLIENT_ERROR_ENDPOINT', 'off')
    expect(clientErrorEndpoint()).toBeNull()
  })

  it('sanitizes, truncates and strips query/hash from the payload', () => {
    const error = new Error(`boom\n${'m'.repeat(600)}TAIL_SECRET`)
    error.stack = `stack\n${'s'.repeat(2100)}STACK_TAIL_SECRET`
    const payload = buildClientErrorPayload(
      error,
      `at Component ${'c'.repeat(2100)}COMPONENT_TAIL_SECRET`,
      '/market?code=QUERY_SECRET#frag',
    )
    expect(payload.path).toBe('/market')
    expect(payload.message.length).toBeLessThanOrEqual(500)
    expect(payload.message).not.toContain('TAIL_SECRET')
    expect(payload.message).not.toContain('\n')
    expect(payload.stack?.length).toBeLessThanOrEqual(2000)
    expect(payload.stack).not.toContain('STACK_TAIL_SECRET')
    expect(payload.component_stack?.length).toBeLessThanOrEqual(2000)
    expect(payload.component_stack).not.toContain('COMPONENT_TAIL_SECRET')
    expect(JSON.stringify(payload)).not.toContain('QUERY_SECRET')
  })

  it('posts without credentials or cookies and swallows network failures', async () => {
    const fetchMock = vi.fn(async () => ({ ok: true, status: 204 }) as Response)
    vi.stubGlobal('fetch', fetchMock)
    document.cookie = 'vault_session=COOKIE_SECRET'
    await reportClientError(new Error('boom'), 'at Component')
    expect(fetchMock).toHaveBeenCalledTimes(1)
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe('/api/client-errors')
    expect(init).toMatchObject({
      method: 'POST',
      credentials: 'omit',
      keepalive: true,
    })
    const body = String(init.body)
    expect(body).toContain('"message":"boom"')
    expect(body).not.toContain('COOKIE_SECRET')
    expect(body).not.toContain('vault_session')

    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new TypeError('network down')
      }),
    )
    await expect(reportClientError(new Error('offline'))).resolves.toBeUndefined()
  })
})
