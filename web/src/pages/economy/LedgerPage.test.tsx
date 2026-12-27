import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { economyApi } from '../../api/domainApi'
import { LedgerPage } from './LedgerPage'

vi.mock('../../api/domainApi', () => ({
  economyApi: { ledger: vi.fn() },
  operatorApi: { economyLedger: vi.fn() },
}))

const mockedLedger = vi.mocked(economyApi.ledger)

describe('LedgerPage', () => {
  beforeEach(() => {
    mockedLedger.mockReset()
    mockedLedger.mockResolvedValue({
      revision: 1,
      world_time_ms: 1_766_210_000_000,
      profile_id: 'p_0001',
      items: [
        {
          id: 1,
          at_ms: 1_766_210_000_000,
          world_time_ms: 1_766_209_000_000,
          wallet: 'vault',
          amount_cents: -100,
          balance_after_cents: 10_000,
          kind: 'operating_cost',
          note: 'Operating cost (-$1.00 to VAULT730 Treasury)',
          counterparty: 'VAULT730 Treasury',
        },
      ],
      total: 1,
      limit: 50,
      next_cursor: null,
      has_more: false,
    })
  })

  it('renders the account ledger page route shell and explorer', async () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    render(
      <MemoryRouter>
        <QueryClientProvider client={client}>
          <LedgerPage />
        </QueryClientProvider>
      </MemoryRouter>,
    )
    expect(screen.getByRole('heading', { level: 1, name: /economy ledger/i })).toBeInTheDocument()
    const table = await screen.findByRole('table', { name: /economy ledger entries/i })
    expect(table).toBeInTheDocument()
    expect(within(table).getByText('Operating cost')).toBeInTheDocument()
    expect(within(table).getByText('-$1.00')).toBeInTheDocument()
  })
})
