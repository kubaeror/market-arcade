import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { economyApi, operatorApi } from '../../api/domainApi'
import type { EconomyLedgerResponse } from '../../api/types'
import { LEDGER_KINDS } from '../../lib/ledgerKinds'
import { LedgerExplorer } from './LedgerExplorer'

vi.mock('../../api/domainApi', () => ({
  economyApi: {
    ledger: vi.fn(),
  },
  operatorApi: {
    economyLedger: vi.fn(),
  },
}))

const mockedLedger = vi.mocked(economyApi.ledger)
const mockedOperatorLedger = vi.mocked(operatorApi.economyLedger)

function fixture(
  overrides: Partial<EconomyLedgerResponse> = {},
): EconomyLedgerResponse {
  return {
    revision: 12,
    world_time_ms: 1_766_210_000_000,
    profile_id: 'p_0001',
    items: [
      {
        id: 9,
        at_ms: 1_766_210_000_000,
        world_time_ms: 1_766_209_000_000,
        wallet: 'vault',
        amount_cents: -12345,
        balance_after_cents: 100_000,
        kind: 'operating_cost',
        note: 'Daily operating cost (-$123.45 to VAULT730 Treasury)',
        counterparty: 'VAULT730 Treasury',
      },
      {
        id: 8,
        at_ms: 1_766_209_000_000,
        world_time_ms: 1_766_208_000_000,
        wallet: 'market',
        amount_cents: 50_000,
        balance_after_cents: 112_345,
        kind: 'dividend',
        note: 'Quarterly dividend (+$500.00 from Alice Ledger)',
        counterparty: 'Alice Ledger',
      },
    ],
    total: 12,
    limit: 2,
    next_cursor: 'p:2',
    has_more: true,
    ...overrides,
  }
}

function renderExplorer(props: Parameters<typeof LedgerExplorer>[0] = {}) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <LedgerExplorer {...props} />
    </QueryClientProvider>,
  )
}

describe('LedgerExplorer', () => {
  beforeEach(() => {
    mockedLedger.mockReset()
    mockedOperatorLedger.mockReset()
  })
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('offers every ledger kind accepted by the API filter', () => {
    expect(LEDGER_KINDS).toEqual([
      'starting_balance',
      'code_redeem',
      'quest_cash_reward',
      'external_flow',
      'market_settlement',
      'vault_purchase',
      'vault_buyback',
      'exchange_settlement',
      'wanted_settlement',
      'otc_settlement',
      'quiet_settlement',
      'lot_settlement',
      'armory_pass',
      'fee',
      'prediction_trade',
      'prediction_payout',
      'credit_disbursement',
      'credit_repayment',
      'credit_fee',
      'game_case_open',
      'game_battle_entry',
      'liquidation_proceeds',
      'adjustment',
      'interbank_lending',
      'interbank_repayment',
      'interbank_interest',
      'insurance_premium',
      'insurance_claim',
      'default_auction_proceeds',
      'operating_cost',
      'payroll',
      'dividend',
      'investor_contribution',
      'investor_buyback',
      'other',
    ])
  })

  it('renders formatted USD entries, counterparties and kinds', async () => {
    mockedLedger.mockResolvedValue(fixture())
    renderExplorer()
    expect(screen.getByRole('status')).toHaveTextContent(/loading ledger entries/i)
    const table = await screen.findByRole('table', { name: /economy ledger entries/i })
    const row = within(table).getByText('VAULT730 Treasury').closest('tr')
    expect(row).not.toBeNull()
    expect(within(row as HTMLElement).getByText('Operating cost')).toBeInTheDocument()
    expect(within(row as HTMLElement).getByText('-$123.45')).toBeInTheDocument()
    expect(within(row as HTMLElement).getByText('$1,000.00')).toBeInTheDocument()
    expect(within(table).getByText('Dividend')).toBeInTheDocument()
    expect(within(table).getByText('+$500.00')).toBeInTheDocument()
    expect(screen.getByText(/12 matching entries/i)).toBeInTheDocument()
    expect(screen.getByLabelText('Kind')).toBeInTheDocument()
    expect(screen.getByLabelText('Wallet')).toBeInTheDocument()
  })

  it('filters by kind/wallet resetting cursor and paginates with next/previous', async () => {
    const user = userEvent.setup()
    mockedLedger.mockResolvedValue(fixture())
    renderExplorer()
    await screen.findByRole('table', { name: /economy ledger entries/i })
    expect(mockedLedger).toHaveBeenLastCalledWith(
      expect.objectContaining({ limit: 50 }),
    )

    await user.click(screen.getByRole('button', { name: /next page/i }))
    await waitFor(() =>
      expect(mockedLedger).toHaveBeenLastCalledWith(
        expect.objectContaining({ cursor: 'p:2' }),
      ),
    )
    expect(screen.getByRole('button', { name: /previous page/i })).toBeEnabled()

    await user.selectOptions(screen.getByLabelText('Kind'), 'dividend')
    await waitFor(() =>
      expect(mockedLedger).toHaveBeenLastCalledWith(
        expect.objectContaining({ kind: 'dividend' }),
      ),
    )
    expect(mockedLedger.mock.calls.at(-1)?.[0]?.cursor).toBeUndefined()

    await user.selectOptions(screen.getByLabelText('Wallet'), 'market')
    await waitFor(() =>
      expect(mockedLedger).toHaveBeenLastCalledWith(
        expect.objectContaining({ kind: 'dividend', wallet: 'market' }),
      ),
    )
  })

  it('shows an empty state when no entries match', async () => {
    mockedLedger.mockResolvedValue(
      fixture({ items: [], total: 0, next_cursor: null, has_more: false }),
    )
    renderExplorer()
    expect(await screen.findByText(/no ledger entries/i)).toBeInTheDocument()
    expect(screen.getByText(/no cash movements match these filters/i)).toBeInTheDocument()
  })

  it('shows an error state with retry', async () => {
    mockedLedger.mockRejectedValueOnce(new Error('ledger offline'))
    renderExplorer()
    expect(await screen.findByText('Ledger unavailable')).toBeInTheDocument()
    expect(screen.getByText('ledger offline')).toBeInTheDocument()
    mockedLedger.mockResolvedValue(fixture())
    await userEvent.setup().click(screen.getByRole('button', { name: /try again/i }))
    expect(await screen.findByRole('table', { name: /economy ledger entries/i })).toBeInTheDocument()
  })

  it('supports the operator full-view mode with profile names and filter', async () => {
    const user = userEvent.setup()
    mockedOperatorLedger.mockResolvedValue(
      fixture({
        items: [
          {
            id: 21,
            at_ms: 1_766_210_000_000,
            world_time_ms: 1_766_209_000_000,
            wallet: 'vault',
            amount_cents: 2_500,
            balance_after_cents: 52_500,
            kind: 'investor_contribution',
            note: 'External investor contribution',
            counterparty: 'External investor',
            profile_id: 'p_0002',
            profile_name: 'Bob Secret',
          },
        ],
        next_cursor: null,
        has_more: false,
      }),
    )
    renderExplorer({ mode: 'operator', operatorKey: 'op-key' })
    const table = await screen.findByRole('table', { name: /economy ledger entries/i })
    expect(within(table).getByText('Bob Secret')).toBeInTheDocument()
    expect(within(table).getByText('+$25.00')).toBeInTheDocument()
    expect(mockedOperatorLedger).toHaveBeenCalledWith(
      'op-key',
      expect.objectContaining({ limit: 50 }),
    )
    await user.type(screen.getByLabelText('Profile ID'), 'p_0002')
    await user.click(screen.getByRole('button', { name: /apply filter/i }))
    await waitFor(() =>
      expect(mockedOperatorLedger).toHaveBeenLastCalledWith(
        'op-key',
        expect.objectContaining({ profile_id: 'p_0002' }),
      ),
    )
  })
})
