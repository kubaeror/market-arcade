import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { PortfolioHistoryResponse } from '../../../api/types'
import { NetWorthHistoryPanel } from './NetWorthHistoryPanel'

const { historyMock } = vi.hoisted(() => ({ historyMock: vi.fn() }))

vi.mock('../../../api/endpoints', () => ({
  portfolioApi: { history: historyMock },
}))

function historyResponse(
  overrides: Partial<PortfolioHistoryResponse> = {},
): PortfolioHistoryResponse {
  return {
    profile_id: 'p_1',
    items: [
      {
        world_time_ms: 1_766_210_000_000,
        net_worth_cents: 100_000,
        market_balance_cents: 35_000,
        vault_balance_cents: 35_000,
        inventory_value_cents: 30_000,
        prediction_value_cents: 0,
        liabilities_cents: 0,
        realized_pnl_cents: 1_000,
      },
      {
        world_time_ms: 1_766_296_400_000,
        net_worth_cents: 120_000,
        market_balance_cents: 40_000,
        vault_balance_cents: 35_000,
        inventory_value_cents: 45_000,
        prediction_value_cents: 0,
        liabilities_cents: 0,
        realized_pnl_cents: 5_000,
      },
    ],
    count: 2,
    limit: 90,
    realized_profit_cents: 5_000,
    inventory_cost_basis_cents: 25_000,
    inventory_value_cents: 30_000,
    unrealized_pnl_cents: 5_000,
    revision: 4,
    world_time_ms: 1_766_296_400_000,
    ...overrides,
  }
}

function renderPanel() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <NetWorthHistoryPanel />
    </QueryClientProvider>,
  )
}

afterEach(() => {
  historyMock.mockReset()
})

describe('NetWorthHistoryPanel', () => {
  it('renders the real net-worth series, delta and realized P&L from the API', async () => {
    historyMock.mockResolvedValue(historyResponse())
    renderPanel()
    expect(await screen.findByText('Latest net worth')).toBeInTheDocument()
    expect(screen.getAllByText('$1,200.00').length).toBeGreaterThan(0)
    expect(screen.getByText('+$200.00')).toBeInTheDocument()
    expect(screen.getByText('+$50.00')).toBeInTheDocument()
    expect(screen.getByRole('img', { name: /Net worth history with 2 daily samples/i })).toBeInTheDocument()
    expect(historyMock).toHaveBeenCalledWith(90)
  })

  it('shows an honest empty note when no samples are recorded yet', async () => {
    historyMock.mockResolvedValue(
      historyResponse({ items: [], count: 0 }),
    )
    renderPanel()
    expect(
      await screen.findByText(/No net-worth history samples yet/i),
    ).toBeInTheDocument()
    expect(screen.queryByRole('img', { name: /Net worth history/i })).not.toBeInTheDocument()
  })

  it('shows an honest fallback note with retry when history fails', async () => {
    historyMock
      .mockRejectedValueOnce(new Error('history offline'))
      .mockResolvedValueOnce(historyResponse())
    renderPanel()
    expect(await screen.findByText(/Net-worth history could not be loaded/i)).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: /Retry history/i }))
    await waitFor(() => {
      expect(screen.getAllByText('$1,200.00').length).toBeGreaterThan(0)
    })
  })
})
