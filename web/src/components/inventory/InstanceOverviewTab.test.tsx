import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { ApiError } from '../../api/client'
import type {
  CreditSummaryResponse,
  InventoryItem,
  StickerScrapeResultResponse,
} from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { InstanceDetailDrawer } from './InstanceDetailDrawer'
import { InstanceOverviewTab } from './InstanceOverviewTab'

const { stickerScrapeMock, creditSummaryMock, marketTradesMock } = vi.hoisted(() => ({
  stickerScrapeMock: vi.fn(),
  creditSummaryMock: vi.fn(),
  marketTradesMock: vi.fn(),
}))

vi.mock('../../api/endpoints', () => ({
  itemSystemsApi: {
    stickerScrape: stickerScrapeMock,
  },
  marketApi: {
    trades: marketTradesMock,
  },
}))

vi.mock('../../api/domainApi', () => ({
  creditApi: {
    summary: creditSummaryMock,
  },
}))

function makeInstance(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return {
    kind: 'instance',
    id: 'inst_1',
    instance_id: 'inst_1',
    stack_id: null,
    sku: 'skin-ak-redline_ft_normal',
    base_id: 'skin-ak-redline',
    name: 'AK-47 | Redline',
    base_name: 'AK-47 | Redline',
    image: 'skin-ak.png',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_mythical_weapon',
    rarity_name: 'Restricted',
    rarity_color: '#8847ff',
    collection: null,
    collection_name: null,
    qty: 1,
    float_micro: 123_456,
    min_float_micro: 100_000,
    max_float_micro: 200_000,
    float_percentile_bps: 2_345,
    float_tier: 'top_1_pct',
    float_badges: ['top_1_pct'],
    wear: 'ft',
    wear_name: 'Field-Tested',
    edition: 'normal',
    pattern_label: null,
    pattern_tier: null,
    stickers: [
      {
        slot: 0,
        sticker_sku: 'sticker-banana_stack',
        applied_at_ms: 1_766_210_000_000,
        cost_basis_cents: 250,
      },
      {
        slot: 2,
        sticker_sku: 'sticker-34_stack',
        applied_at_ms: 1_766_210_000_000,
        cost_basis_cents: 100,
      },
    ],
    sticker_previews: [
      {
        slot: 0,
        sticker_sku: 'sticker-banana_stack',
        name: 'Sticker | Banana',
        image: 'sticker-banana.png',
        value_cents: 250,
      },
      {
        slot: 2,
        sticker_sku: 'sticker-34_stack',
        name: 'Sticker | Crown (Foil)',
        image: 'sticker-34.png',
        value_cents: 100,
      },
    ],
    sticker_slots: 5,
    sticker_slots_free: 3,
    locked: false,
    lock_kind: null,
    unlock_at_ms: null,
    escrow_order_id: null,
    status: 'available',
    cost_basis_cents: 1_000,
    unit_cost_cents: 1_000,
    value_cents: 1_200,
    unit_value_cents: 1_200,
    pnl_cents: 200,
    acquired_at_ms: 1,
    source: 'vault',
    locker_id: null,
    effective_locker_id: 'locker_1',
    tags: [],
    provenance_eligible: false,
    item_type: 'skin',
    container_type: null,
    is_container: false,
    container_key_sku: null,
    container_keys_owned: null,
    container_opens_available: null,
    container_ev_per_open_cents: null,
    ...overrides,
  }
}

function scrapeResult(overrides: Partial<StickerScrapeResultResponse> = {}): StickerScrapeResultResponse {
  return {
    revision: 7,
    world_time_ms: 1_766_210_000_500,
    instance_id: 'inst_1',
    sku: 'skin-ak-redline_ft_normal',
    removed: {
      slot: 0,
      sticker_sku: 'sticker-banana_stack',
      applied_at_ms: 1_766_210_000_000,
      cost_basis_cents: 250,
    },
    slots_used: 1,
    cost_basis_cents: 1_000,
    value_cents: 1_150,
    sticker_uplift_cents: 150,
    message: 'Scraped sticker from slot 0 (no refund)',
    ...overrides,
  }
}

function creditSummary(collateralIds: string[] = []): CreditSummaryResponse {
  return {
    revision: 1,
    world_time_ms: 1_766_210_000_000,
    summary: {
      actor_id: 'p_1',
      loan: null,
      collateral: collateralIds.map((id) => ({
        kind: 'instance',
        id,
        sku: 'skin-ak-redline_ft_normal',
        qty: 1,
        market_value_cents: 1_200,
        haircut_bps: 7_000,
        collateral_value_cents: 840,
      })),
      collateral_value_cents: collateralIds.length * 840,
      collateral_market_value_cents: collateralIds.length * 1_200,
      ltv_bps: 0,
      credit_limit_cents: 10_000,
      available_credit_cents: 10_000,
      balance_vault_cents: 0,
      rates: {
        difficulty: 'standard',
        base_daily_rate_bps: 100,
        effective_daily_rate_bps: 100,
        utilization_bps: 0,
        utilization_tighten_threshold_bps: 8_000,
        max_ltv_bps: 5_000,
        effective_max_ltv_bps: 5_000,
        margin_call_ltv_bps: 7_000,
        liquidation_ltv_bps: 8_500,
        grace_period_ms: 1_000,
        origination_fee_bps: 100,
        liquidation_discount_bps: 500,
        house_credit_budget_cents: 100_000,
        house_outstanding_cents: 0,
        house_available_cents: 100_000,
      },
    },
  }
}

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason?: unknown) => void
  const promise = new Promise<T>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

function renderTab({
  entry = makeInstance(),
  isCollateral = false,
  collateralStatus = 'known',
  onRetryCollateral,
  onScraped = vi.fn(),
}: {
  entry?: InventoryItem
  isCollateral?: boolean
  collateralStatus?: 'known' | 'pending' | 'error'
  onRetryCollateral?: () => void
  onScraped?: (result: StickerScrapeResultResponse) => void
} = {}) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
  render(
    <QueryClientProvider client={queryClient}>
      <ToastProvider>
        <InstanceOverviewTab
          entry={entry}
          lockerName="Main Shelf"
          worldTimeMs={1_766_210_000_000}
          isCollateral={isCollateral}
          collateralStatus={collateralStatus}
          onRetryCollateral={onRetryCollateral}
          onScraped={onScraped}
        />
      </ToastProvider>
    </QueryClientProvider>,
  )
  return { invalidateSpy, onScraped }
}

function renderDrawer(entry = makeInstance()) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(
    <QueryClientProvider client={queryClient}>
      <MemoryRouter>
        <ToastProvider>
          <InstanceDetailDrawer
            open
            entry={entry}
            lockers={[]}
            worldTimeMs={1_766_210_000_000}
            onClose={vi.fn()}
            onSell={vi.fn()}
            onMove={vi.fn()}
            onApplySticker={vi.fn()}
            onCertify={vi.fn()}
          />
        </ToastProvider>
      </MemoryRouter>
    </QueryClientProvider>,
  )
}

afterEach(() => {
  vi.restoreAllMocks()
})

beforeEach(() => {
  stickerScrapeMock.mockReset()
  creditSummaryMock.mockReset()
  marketTradesMock.mockReset()
})

describe('InstanceOverviewTab sticker scraping', () => {
  it('shows a scrape button only on filled sticker slots', () => {
    renderTab()

    expect(screen.getByTestId('instance-float-badges')).toHaveAccessibleName(
      'Rare float: Top 1% of range',
    )
    expect(
      screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Scrape Sticker | Crown (Foil) from slot 3' }),
    ).toBeInTheDocument()
    expect(screen.getByText('Sticker | Crown (Foil)')).toHaveAttribute(
      'title',
      'Sticker | Crown (Foil)',
    )
    expect(screen.queryByText('Sticker #34')).not.toBeInTheDocument()
    expect(screen.queryByTitle('sticker-34_stack')).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /from slot 2/ })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /from slot 4/ })).not.toBeInTheDocument()
    expect(screen.getByText('Slot 5')).toBeInTheDocument()
  })

  it('shows five sticker slots on eligible weapon skins and enables Apply', () => {
    renderDrawer(makeInstance())
    expect(screen.getByText('Slot 5')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('tab', { name: 'Actions' }))
    expect(screen.getByRole('button', { name: 'Apply sticker (3 free)' })).toBeEnabled()
  })

  it.each(['knives', 'gloves', 'agents'])(
    'shows zero sticker slots and disables Apply with a clear reason for %s',
    (category) => {
      renderDrawer(
        makeInstance({
          sku: 'skin-karambit-doppler_fn_normal',
          base_id: 'skin-karambit-doppler',
          name: '★ Karambit | Doppler',
          base_name: '★ Karambit | Doppler',
          category,
          category_name: category,
          stickers: [],
          sticker_previews: [],
          sticker_slots: 0,
          sticker_slots_free: 0,
        }),
      )
      expect(
        screen.getAllByText('Knives, gloves and agents cannot hold stickers').length,
      ).toBeGreaterThanOrEqual(1)
      expect(screen.queryByText(/Slot \d+/)).not.toBeInTheDocument()
      fireEvent.click(screen.getByRole('tab', { name: 'Actions' }))
      expect(screen.getByRole('button', { name: 'Apply sticker' })).toBeDisabled()
      expect(screen.queryByRole('button', { name: /Apply sticker \(/ })).not.toBeInTheDocument()
    },
  )

  it('suppresses raw float, badges and pattern for floatless instances', () => {
    renderTab({
      entry: makeInstance({
        floatless: true,
        float_micro: 0,
        min_float_micro: null,
        max_float_micro: null,
        float_percentile_bps: null,
        float_tier: 'min_float',
        float_badges: ['min_float'],
        pattern_label: 'Ruby',
        pattern_tier: 'ruby',
      }),
    })

    expect(screen.queryByText('0.0000')).not.toBeInTheDocument()
    expect(screen.queryByTestId('instance-float-badges')).not.toBeInTheDocument()
    expect(screen.queryByText('Ruby')).not.toBeInTheDocument()
  })

  it('asks for confirmation with the destructive warning including cost basis and no refund', () => {
    renderTab()

    fireEvent.click(screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' }))
    const dialog = screen.getByRole('dialog')
    expect(within(dialog).getByRole('heading', { name: 'Scrape Sticker | Banana?' })).toBeInTheDocument()
    expect(within(dialog).getByText(/Slot 1 on AK-47 \| Redline will be cleared permanently/)).toBeInTheDocument()
    expect(within(dialog).getByText(/is destroyed and removed from slot 1/i)).toBeInTheDocument()
    expect(
      within(dialog).getByText(/No sticker stack is returned and no cash is refunded/i),
    ).toBeInTheDocument()
    expect(within(dialog).getByText(/Cost basis is unchanged at \$10\.00/i)).toBeInTheDocument()
    expect(stickerScrapeMock).not.toHaveBeenCalled()
  })

  it('does not call the API when the confirmation is cancelled', async () => {
    const { invalidateSpy, onScraped } = renderTab()

    fireEvent.click(screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' }))
    expect(screen.getByRole('dialog')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Keep sticker' }))

    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument())
    expect(stickerScrapeMock).not.toHaveBeenCalled()
    expect(invalidateSpy).not.toHaveBeenCalled()
    expect(onScraped).not.toHaveBeenCalled()
  })

  it('scrapes the requested slot after confirmation and invalidates inventory/market/vault queries', async () => {
    const pending = deferred<StickerScrapeResultResponse>()
    stickerScrapeMock.mockReturnValueOnce(pending.promise)
    const { invalidateSpy, onScraped } = renderTab()

    fireEvent.click(screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' }))
    const dialog = screen.getByRole('dialog')
    const confirm = within(dialog).getByRole('button', { name: 'Scrape sticker' })
    fireEvent.click(confirm)

    await waitFor(() =>
      expect(stickerScrapeMock).toHaveBeenCalledWith('inst_1', { slot: 0 }),
    )
    expect(within(dialog).getByRole('button', { name: 'Scrape sticker' })).toBeDisabled()
    expect(within(dialog).getByRole('button', { name: 'Keep sticker' })).toBeDisabled()
    expect(
      screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' }),
    ).toBeDisabled()

    const result = scrapeResult()
    await act(async () => {
      pending.resolve(result)
    })

    await waitFor(() =>
      expect(
        screen.queryByRole('button', { name: 'Scrape Sticker | Banana from slot 1' }),
      ).not.toBeInTheDocument(),
    )
    expect(onScraped).toHaveBeenCalledWith(result)
    expect(await screen.findByText('Sticker scraped')).toBeInTheDocument()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    await waitFor(() => {
      expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['inventory'] })
      expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['market'] })
      expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['vault'] })
      expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['pedigree'] })
    })
  })

  it.each([
    {
      code: 'item_locked',
      message: 'item `inst_1` is locked until 1766210001000',
      expected: /AK-47 \| Redline is locked on Vault\/Trade, so its stickers cannot be scraped/i,
      forbidden: /inst_|1766210001000|slot 0/i,
    },
    {
      code: 'collateral_locked',
      message: 'item `inst_1` is locked as credit collateral',
      expected: /AK-47 \| Redline is pledged as credit collateral/i,
      forbidden: /inst_|slot 0/i,
    },
    {
      code: 'invalid_sticker_scrape',
      message: 'invalid sticker scrape: no applied sticker in slot 0',
      expected: /Sticker \| Banana is no longer in slot 1 of AK-47 \| Redline/i,
      forbidden: /inst_|slot 0/i,
    },
  ])(
    'maps $code to display-safe 1-based copy and refetches inventory/credit',
    async ({ code, message, expected, forbidden }) => {
      stickerScrapeMock.mockRejectedValueOnce(new ApiError(400, code, message))
      const { invalidateSpy, onScraped } = renderTab()

      fireEvent.click(screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' }))
      const dialog = screen.getByRole('dialog')
      fireEvent.click(within(dialog).getByRole('button', { name: 'Scrape sticker' }))

      await waitFor(() => expect(within(dialog).getByRole('alert')).toHaveTextContent(expected))
      const alertText = within(dialog).getByRole('alert').textContent ?? ''
      expect(alertText).not.toMatch(forbidden)
      expect(document.body.textContent ?? '').not.toMatch(/inst_/)
      expect(await screen.findByText('Sticker scrape failed')).toBeInTheDocument()
      expect(screen.getByRole('dialog')).toBeInTheDocument()
      expect(
        within(screen.getByRole('dialog')).getByRole('button', { name: 'Scrape sticker' }),
      ).toBeEnabled()
      await waitFor(() => {
        expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['inventory'] })
        expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['credit'] })
      })
      expect(invalidateSpy).not.toHaveBeenCalledWith({ queryKey: ['market'] })
      expect(onScraped).not.toHaveBeenCalled()
      expect(
        screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' }),
      ).toBeInTheDocument()
    },
  )

  it('shows a non-tradable note in overview while keeping sticker craft controls independent', () => {
    renderTab({ entry: makeInstance({ tradable: false }) })
    expect(screen.getByRole('note')).toHaveTextContent(/Keys, collectibles and souvenir-only stickers are not tradable/)
    expect(screen.getAllByText('Not tradable').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' })).toBeEnabled()
  })

  it('suppresses legacy float badges and float text for floatless instances in the drawer', () => {
    renderDrawer(
      makeInstance({
        floatless: true,
        float_micro: 0,
        min_float_micro: null,
        max_float_micro: null,
        float_percentile_bps: null,
        float_tier: 'min_float',
        float_badges: ['min_float'],
        pattern_label: 'Ruby',
        pattern_tier: 'ruby',
        stickers: [],
      }),
    )
    expect(screen.queryByTestId('instance-drawer-float-badges')).not.toBeInTheDocument()
    expect(screen.queryByText('0.0000')).not.toBeInTheDocument()
    expect(screen.queryByText(/Min float/)).not.toBeInTheDocument()
    expect(screen.queryByText('Ruby')).not.toBeInTheDocument()
  })

  it('disables trading actions in the drawer with an explanation while keeping move available', () => {
    const entry = makeInstance({ tradable: false, stickers: [] })
    renderDrawer(entry)
    expect(screen.getAllByText('Not tradable').length).toBeGreaterThanOrEqual(1)
    fireEvent.click(screen.getByRole('tab', { name: 'Actions' }))
    expect(screen.getByRole('button', { name: 'Sell to VAULT730' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'List on Market' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Exchange' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Move to locker' })).toBeEnabled()
    expect(screen.getByRole('note')).toHaveTextContent(/Moving to a locker stays available/)
  })

  it('explains that stack keys do not offer sticker/certification actions', () => {
    const entry = makeInstance({
      kind: 'stack',
      id: 'stk_key',
      instance_id: null,
      stack_id: 'stk_key',
      tradable: false,
      stickers: [],
    })
    renderDrawer(entry)
    fireEvent.click(screen.getByRole('tab', { name: 'Actions' }))
    expect(screen.getByRole('note')).toHaveTextContent(
      /Moving to a locker stays available; stickers and certification apply to unique instances only/,
    )
  })

  it('gates Market and Vault/Trade actions separately for per-platform locks', async () => {
    const now = 1_766_210_000_000
    const unlock = now + 42 * 60_000
    creditSummaryMock.mockResolvedValue(creditSummary())
    const marketLocked = makeInstance({
      locked: true,
      lock_scope: 'market',
      locked_market: true,
      locked_non_market: false,
      unlock_at_ms: unlock,
      status: 'locked',
    })
    const { unmount } = renderDrawer(marketLocked)
    expect(screen.getAllByText('Locked on Market').length).toBeGreaterThanOrEqual(1)
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' }),
      ).toBeEnabled(),
    )
    fireEvent.click(screen.getByRole('tab', { name: 'Actions' }))
    expect(screen.getByRole('button', { name: 'Sell to VAULT730' })).toBeEnabled()
    expect(screen.getByRole('link', { name: 'Exchange' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'List on Market' })).toBeDisabled()
    unmount()

    const nonMarketLocked = makeInstance({
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: unlock,
      status: 'locked',
    })
    const second = renderDrawer(nonMarketLocked)
    expect(screen.getAllByText('Locked on Vault/Trade').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' })).toBeDisabled()
    fireEvent.click(screen.getByRole('tab', { name: 'Actions' }))
    expect(screen.getByRole('button', { name: 'Sell to VAULT730' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Exchange' })).toBeDisabled()
    expect(screen.getByRole('link', { name: 'List on Market' })).toBeInTheDocument()
    second.unmount()
  })

  it('blocks scraping when the instance is locked, escrowed or pledged as collateral', () => {
    const cases: Array<{
      label: string
      entry?: InventoryItem
      isCollateral?: boolean
      reason: RegExp
    }> = [
      {
        label: 'locked',
        entry: makeInstance({ locked: true, status: 'locked', lock_kind: 'trade' }),
        reason: /Scraping is unavailable while this instance is locked/i,
      },
      {
        label: 'escrowed',
        entry: makeInstance({ status: 'listed', escrow_order_id: 'ord_1' }),
        reason: /listed or held in escrow/i,
      },
      {
        label: 'collateral',
        isCollateral: true,
        reason: /pledged as credit collateral/i,
      },
    ]

    for (const testCase of cases) {
      const { unmount: unmountCase } = render(
        <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
          <ToastProvider>
            <InstanceOverviewTab
              entry={testCase.entry ?? makeInstance()}
              lockerName="Main Shelf"
              worldTimeMs={1_766_210_000_000}
              isCollateral={testCase.isCollateral}
            />
          </ToastProvider>
        </QueryClientProvider>,
      )
      const button = screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' })
      expect(button, testCase.label).toBeDisabled()
      expect(screen.getByText(testCase.reason), testCase.label).toBeInTheDocument()
      fireEvent.click(button)
      expect(screen.queryByRole('dialog'), testCase.label).not.toBeInTheDocument()
      unmountCase()
    }
  })
})

describe('InstanceDetailDrawer credit collateral gate', () => {
  it('disables scraping while the credit summary is pending', async () => {
    const pending = deferred<CreditSummaryResponse>()
    creditSummaryMock.mockReturnValueOnce(pending.promise)
    renderDrawer()

    expect(creditSummaryMock).toHaveBeenCalledTimes(1)
    const button = screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' })
    expect(button).toBeDisabled()
    expect(screen.getByText(/Checking credit collateral status/)).toBeInTheDocument()
    fireEvent.click(button)
    expect(screen.queryByRole('button', { name: 'Scrape sticker' })).not.toBeInTheDocument()

    await act(async () => {
      pending.resolve(creditSummary())
    })
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' }),
      ).toBeEnabled(),
    )
    expect(screen.queryByText(/Checking credit collateral status/)).not.toBeInTheDocument()
  })

  it('fails closed while the credit summary is unavailable and retries on demand', async () => {
    creditSummaryMock.mockRejectedValueOnce(new Error('credit unavailable'))
    creditSummaryMock.mockResolvedValueOnce(creditSummary())
    renderDrawer()

    const button = screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' })
    await waitFor(() => expect(button).toBeDisabled())
    expect(await screen.findByText(/Cannot verify collateral status/)).toBeInTheDocument()
    fireEvent.click(button)
    expect(screen.queryByRole('button', { name: 'Scrape sticker' })).not.toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Retry collateral check' }))
    await waitFor(() => expect(creditSummaryMock).toHaveBeenCalledTimes(2))
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' }),
      ).toBeEnabled(),
    )
    expect(screen.queryByText(/Cannot verify collateral status/)).not.toBeInTheDocument()
  })
})
