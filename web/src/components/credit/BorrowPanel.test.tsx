import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type {
  CreditBorrowPreview,
  CreditRatesView,
  CreditSummaryView,
  InventoryItem,
} from '../../api/types'
import { BorrowPanel } from './BorrowPanel'

const { previewMock, borrowMock } = vi.hoisted(() => ({
  previewMock: vi.fn(),
  borrowMock: vi.fn(),
}))

vi.mock('../../api/domainApi', () => ({
  creditApi: { preview: previewMock, borrow: borrowMock },
}))

const rates: CreditRatesView = {
  difficulty: 'standard',
  base_daily_rate_bps: 40,
  effective_daily_rate_bps: 40,
  utilization_bps: 100,
  utilization_tighten_threshold_bps: 7000,
  max_ltv_bps: 5000,
  effective_max_ltv_bps: 5000,
  margin_call_ltv_bps: 6500,
  liquidation_ltv_bps: 8000,
  grace_period_ms: 3_600_000,
  origination_fee_bps: 200,
  liquidation_discount_bps: 500,
  house_credit_budget_cents: 10_000_000,
  house_outstanding_cents: 100_000,
  house_available_cents: 9_900_000,
}

function summaryFixture(): CreditSummaryView {
  return {
    actor_id: 'p_1',
    loan: null,
    collateral: [],
    collateral_value_cents: 0,
    collateral_market_value_cents: 0,
    ltv_bps: 0,
    credit_limit_cents: 0,
    available_credit_cents: 0,
    balance_vault_cents: 50_000,
    rates,
  }
}

function inventoryFixture(): InventoryItem {
  return {
    kind: 'instance',
    id: 'inst_1',
    instance_id: 'inst_1',
    stack_id: null,
    sku: 'rifle-1',
    base_id: 'rifle',
    name: 'AK-47 | Redline',
    base_name: 'AK-47 | Redline',
    image: 'rifle-1.png',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_classified',
    rarity_name: 'Classified',
    rarity_color: '#d32ce6',
    collection: null,
    collection_name: null,
    qty: 1,
    float_micro: 150000,
    wear: 'ft',
    wear_name: 'Field-Tested',
    edition: 'normal',
    pattern_label: null,
    pattern_tier: null,
    stickers: [],
    locked: false,
    lock_kind: null,
    unlock_at_ms: null,
    escrow_order_id: null,
    status: 'available',
    cost_basis_cents: 80_000,
    unit_cost_cents: 80_000,
    value_cents: 100_000,
    unit_value_cents: 100_000,
    pnl_cents: 20_000,
    acquired_at_ms: 1,
    source: 'market',
    locker_id: null,
    effective_locker_id: 'locker_1',
    tags: [],
    provenance_eligible: false,
  }
}

function previewFor(principalCents: number): CreditBorrowPreview {
  return {
    principal_cents: principalCents,
    origination_fee_cents: Math.round(principalCents * 0.02),
    net_disbursement_cents: principalCents - Math.round(principalCents * 0.02),
    collateral_value_cents: 50_000,
    collateral_market_value_cents: 100_000,
    credit_limit_cents: 50_000,
    max_borrow_cents: 50_000,
    ltv_bps: principalCents > 0 ? Math.round((principalCents / 50_000) * 5000) : 0,
    max_ltv_bps: 5000,
    daily_rate_bps: 40,
    house_budget_available_cents: 9_900_000,
    balance_after_cents: 50_000 + principalCents - Math.round(principalCents * 0.02),
    executable: principalCents <= 50_000,
    reason: null,
  }
}

function renderPanel() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <BorrowPanel
        summary={summaryFixture()}
        inventoryItems={[inventoryFixture()]}
        inventoryLoading={false}
      />
    </QueryClientProvider>,
  )
}

afterEach(() => {
  previewMock.mockReset()
  borrowMock.mockReset()
})

describe('BorrowPanel preview probe', () => {
  it('probes with 1¢ for server limits while the amount is empty and hides fee rows until an amount is entered', async () => {
    previewMock.mockImplementation(async (body: { principal_cents: number }) => ({
      revision: 2,
      world_time_ms: 1_000,
      action: 'borrow',
      preview: previewFor(body.principal_cents),
    }))
    renderPanel()

    fireEvent.click(screen.getByRole('checkbox', { name: /Select AK-47 \| Redline as collateral/i }))

    await waitFor(() => {
      expect(previewMock).toHaveBeenCalledWith({
        action: 'borrow',
        principal_cents: 1,
        instance_ids: ['inst_1'],
        stacks: [],
      })
    })
    expect(await screen.findByText('Max borrow')).toBeInTheDocument()
    expect(screen.getAllByText('$500.00').length).toBeGreaterThan(0)
    expect(screen.queryByText('Origination fee')).not.toBeInTheDocument()
    expect(screen.queryByText('Net disbursement to Vault')).not.toBeInTheDocument()
    expect(screen.queryByText('Principal')).not.toBeInTheDocument()
    expect(screen.getByText(/Enter a borrow amount up to/i)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Preview & borrow/i })).toBeDisabled()

    fireEvent.change(screen.getByRole('textbox'), { target: { value: '100' } })

    await waitFor(
      () => {
        expect(previewMock).toHaveBeenCalledWith({
          action: 'borrow',
          principal_cents: 10_000,
          instance_ids: ['inst_1'],
          stacks: [],
        })
      },
      { timeout: 1_500 },
    )
    expect(await screen.findByText('Origination fee')).toBeInTheDocument()
    expect(screen.getByText('$2.00')).toBeInTheDocument()
    expect(screen.getByText('Principal')).toBeInTheDocument()
    expect(screen.getByText('$100.00')).toBeInTheDocument()
    expect(screen.getByText('Net disbursement to Vault')).toBeInTheDocument()
    expect(screen.getByText('$98.00')).toBeInTheDocument()
    expect(screen.queryByText(/Enter a borrow amount up to/i)).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Borrow \$100\.00/i })).toBeEnabled()
  })
})


describe('BorrowPanel credit note copy', () => {
  it('notes excluded non-tradable inventory and ignores expired locks with world time', () => {
    const key: InventoryItem = {
      ...inventoryFixture(),
      id: 'stk_key',
      instance_id: null,
      kind: 'stack',
      stack_id: 'stk_key',
      sku: 'key-cs20_stack',
      name: 'CS20 Case Key',
      qty: 3,
      tradable: false,
    }
    const expired: InventoryItem = {
      ...inventoryFixture(),
      id: 'inst_expired',
      instance_id: 'inst_expired',
      sku: 'skin-expired',
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: 1_000,
      status: 'locked',
    }
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    render(
      <QueryClientProvider client={client}>
        <BorrowPanel
          summary={summaryFixture()}
          inventoryItems={[expired, key]}
          inventoryLoading={false}
          worldTimeMs={2_000}
        />
      </QueryClientProvider>,
    )
    expect(screen.getByRole('note')).toHaveTextContent(
      '1 non-tradable item excluded from collateral — keys, collectibles and souvenir-only stickers cannot be pledged.',
    )
    expect(
      screen.getByRole('checkbox', { name: /Select AK-47 \| Redline as collateral/i }),
    ).toBeInTheDocument()
  })
})

describe('BorrowPanel platform lock eligibility', () => {
  it('keeps Market-only locked inventory selectable as collateral with a badge', async () => {
    const user = userEvent.setup()
    previewMock.mockImplementation(async (body: { principal_cents: number }) => ({
      revision: 2,
      world_time_ms: 1_000,
      action: 'borrow',
      preview: previewFor(body.principal_cents),
    }))
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    const marketLocked: InventoryItem = {
      ...inventoryFixture(),
      locked: true,
      lock_scope: 'market',
      locked_market: true,
      locked_non_market: false,
      unlock_at_ms: 1_766_210_060_000,
      status: 'locked',
    }
    const vaultLocked: InventoryItem = {
      ...inventoryFixture(),
      id: 'inst_vault',
      instance_id: 'inst_vault',
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: 1_766_210_060_000,
      status: 'locked',
    }
    render(
      <QueryClientProvider client={client}>
        <BorrowPanel
          summary={summaryFixture()}
          inventoryItems={[marketLocked, vaultLocked]}
          inventoryLoading={false}
        />
      </QueryClientProvider>,
    )
    const checkbox = screen.getByRole('checkbox', {
      name: /Select AK-47 \| Redline as collateral/i,
    })
    expect(checkbox).toBeEnabled()
    expect(screen.getByText(/Locked on Market/)).toBeInTheDocument()
    expect(screen.queryByText(/Locked on Vault\/Trade/)).not.toBeInTheDocument()
    await user.click(checkbox)
    await waitFor(() => expect(previewMock).toHaveBeenCalled())
  })
})
