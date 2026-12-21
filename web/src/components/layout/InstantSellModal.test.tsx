import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { InstantSellModal } from './InstantSellModal'

function jsonResponse(body: unknown, statusCode = 200) {
  return {
    ok: statusCode >= 200 && statusCode < 300,
    status: statusCode,
    text: async () => JSON.stringify(body),
  } as Response
}

describe('InstantSellModal', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('shows an error state with retry instead of the empty state on inventory failure', async () => {
    let calls = 0
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => {
        calls += 1
        if (calls === 1) {
          return jsonResponse({ error: { code: 'server_error', message: 'Inventory offline' } }, 500)
        }
        return jsonResponse({
          items: [],
          total: 0,
          revision: 1,
          world_time_ms: 1_700_000_000_000,
        })
      }),
    )
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    const user = userEvent.setup()
    render(
      <QueryClientProvider client={queryClient}>
        <MemoryRouter>
          <InstantSellModal open onClose={vi.fn()} />
        </MemoryRouter>
      </QueryClientProvider>,
    )

    expect(await screen.findByText('Could not load your inventory')).toBeInTheDocument()
    expect(screen.queryByText('Nothing to sell yet')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Try again' }))
    await waitFor(() => expect(calls).toBe(2))
    expect(await screen.findByText('Nothing to sell yet')).toBeInTheDocument()
    expect(screen.queryByText('Could not load your inventory')).not.toBeInTheDocument()
  })
})
