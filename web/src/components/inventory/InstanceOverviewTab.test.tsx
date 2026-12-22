import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { ApiError } from '../../api/client'
import type { InventoryItem, StickerScrapeResultResponse } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { InstanceOverviewTab } from './InstanceOverviewTab'

const { stickerScrapeMock } = vi.hoisted(() => ({
  stickerScrapeMock: vi.fn(),
}))

vi.mock('../../api/endpoints', () => ({
  itemSystemsApi: {
    stickerScrape: stickerScrapeMock,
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
  onScraped = vi.fn(),
}: {
  entry?: InventoryItem
  isCollateral?: boolean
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
          onScraped={onScraped}
        />
      </ToastProvider>
    </QueryClientProvider>,
  )
  return { invalidateSpy, onScraped }
}

afterEach(() => {
  vi.restoreAllMocks()
})

beforeEach(() => {
  stickerScrapeMock.mockReset()
})

describe('InstanceOverviewTab sticker scraping', () => {
  it('shows a scrape button only on filled sticker slots', () => {
    renderTab()

    expect(
      screen.getByRole('button', { name: 'Scrape Sticker | Banana from slot 1' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Scrape Sticker #34 from slot 3' }),
    ).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /from slot 2/ })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /from slot 4/ })).not.toBeInTheDocument()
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

  it('shows the API error inline and in a toast while keeping the dialog open', async () => {
    stickerScrapeMock.mockRejectedValueOnce(new ApiError(400, 'item_locked', 'Item is locked'))
    const { invalidateSpy, onScraped } = renderTab()

    fireEvent.click(screen.getByRole('button', { name: 'Scrape Sticker #34 from slot 3' }))
    const dialog = screen.getByRole('dialog')
    fireEvent.click(within(dialog).getByRole('button', { name: 'Scrape sticker' }))

    await waitFor(() =>
      expect(within(dialog).getByRole('alert')).toHaveTextContent(
        'item_locked: Item is locked',
      ),
    )
    expect(await screen.findByText('Sticker scrape failed')).toBeInTheDocument()
    expect(screen.getByRole('dialog')).toBeInTheDocument()
    expect(
      within(screen.getByRole('dialog')).getByRole('button', { name: 'Scrape sticker' }),
    ).toBeEnabled()
    expect(invalidateSpy).not.toHaveBeenCalled()
    expect(onScraped).not.toHaveBeenCalled()
    expect(
      screen.getByRole('button', { name: 'Scrape Sticker #34 from slot 3' }),
    ).toBeInTheDocument()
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
