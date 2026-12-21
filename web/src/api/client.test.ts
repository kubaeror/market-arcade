import { afterEach, describe, expect, it, vi } from 'vitest'

import { ApiError, api, buildQuery, errorMessage, isApiError, request } from './client'

function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(body),
  } as Response
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('api client', () => {
  it('normalizes structured error envelopes and exposes extra fields', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        jsonResponse(
          {
            error: {
              code: 'session_active',
              message: 'Another profile is playing',
              active_profile: { id: 'p_1', name: 'Alice' },
            },
          },
          409,
        ),
      ),
    )
    const caught = await request('/session/select', { method: 'POST', body: {} }).catch(
      (error: unknown) => error,
    )
    expect(caught).toBeInstanceOf(ApiError)
    expect(isApiError(caught)).toBe(true)
    const error = caught as ApiError
    expect(error.status).toBe(409)
    expect(error.code).toBe('session_active')
    expect(error.message).toBe('Another profile is playing')
    expect(error.extra<{ id: string }>('active_profile')?.id).toBe('p_1')
    expect(errorMessage(error)).toBe('Another profile is playing')
  })

  it('maps network failures and non-envelope HTTP errors', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new TypeError('Failed to fetch')
      }),
    )
    await expect(api.get('/health')).rejects.toMatchObject({
      status: 0,
      code: 'network_error',
    })

    vi.stubGlobal(
      'fetch',
      vi.fn(async () => ({
        ok: false,
        status: 502,
        text: async () => '<html>bad gateway</html>',
      })),
    )
    await expect(api.get('/health')).rejects.toMatchObject({
      status: 502,
      code: 'http_error',
      message: 'Request failed with status 502',
    })
    expect(errorMessage(new Error('boom'))).toBe('boom')
    expect(errorMessage('nope')).toBe('Something went wrong. Please try again.')
  })

  it('serializes query params, skipping empties and repeating arrays', async () => {
    expect(
      buildQuery({
        search: 'ak redline',
        page: 2,
        empty: '',
        flag: false,
        nullable: undefined,
        wear: ['ft', 'mw'],
      }),
    ).toBe('?search=ak+redline&page=2&flag=false&wear=ft&wear=mw')

    const fetchMock = vi.fn(async () => jsonResponse({ ok: true }))
    vi.stubGlobal('fetch', fetchMock)
    await api.get('/market/items', { page: 1, search: '' })
    expect(fetchMock).toHaveBeenCalledWith(
      '/api/market/items?page=1',
      expect.objectContaining({ method: 'GET', credentials: 'same-origin' }),
    )
  })

  it('rethrows abort errors untouched', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        throw new DOMException('aborted', 'AbortError')
      }),
    )
    await expect(api.get('/health')).rejects.toMatchObject({ name: 'AbortError' })
  })
})
