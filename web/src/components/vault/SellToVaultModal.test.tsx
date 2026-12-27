import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import { sellCandidateFromInventory, type SellCandidate } from '../../lib/sell'
import { ToastProvider } from '../ui/ToastProvider'
import { SellToVaultModal } from './SellToVaultModal'

function jsonResponse(body: unknown, status = 200) {
  return { ok: status >= 200 && status < 300, status, text: async () => JSON.stringify(body) } as Response
}

const keyCandidate: SellCandidate = {
  key: 'stack:stk_key',
  kind: 'stack',
  id: 'stk_key',
  sku: 'key-cs20_stack',
  name: 'CS20 Case Key',
  variantLine: 'Stack',
  image: 'key.png',
  rarityColor: '#b0c3d9',
  available: 5,
  locked: false,
  status: 'available',
  unitValueCents: 250,
  tradable: false,
}

const stickerCandidate: SellCandidate = {
  key: 'stack:stk_sticker',
  kind: 'stack',
  id: 'stk_sticker',
  sku: 'sticker-34_stack',
  name: 'Sticker | Banana',
  variantLine: 'Stack',
  image: 'sticker.png',
  rarityColor: '#b0c3d9',
  available: 2,
  locked: false,
  status: 'available',
  unitValueCents: 100,
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('SellToVaultModal tradability guards', () => {
  it('shows non-tradable rows disabled and excludes them from select-all and preview requests', async () => {
    const user = userEvent.setup()
    const fetchMock = vi.fn(async (input: RequestInfo | URL, _init?: RequestInit) => {
      const url = String(input)
      if (url.startsWith('/api/vault/intake')) {
        return jsonResponse({
          categories: [],
          items: [],
          total: 0,
          page: 1,
          per_page: 100,
          total_pages: 1,
          user_quota: null,
          quota_reset_at_ms: null,
          window_ms: 86_400_000,
          revision: 3,
          world_time_ms: 1_766_210_000_000,
        })
      }
      if (url.startsWith('/api/watchlist')) {
        return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
      }
      if (url.startsWith('/api/vault/items/')) {
        return jsonResponse({
          quote: { tier_multiplier_bps: 10_000, reserve_multiplier_bps: 10_000 },
        })
      }
      if (url.startsWith('/api/vault/buyback/preview')) {
        return jsonResponse({
          revision: 3,
          world_time_ms: 1_766_210_000_000,
          lines: [],
          total_cents: 100,
          item_count: 2,
          quota: {
            used_units: 0,
            used_value_cents: 0,
            used_sku_units: {},
            limit_units: 100,
            limit_value_cents: 100_000,
            per_sku_limit_units: 10,
            mina_bonus_bps: 0,
            window_ms: 86_400_000,
            reset_at_ms: null,
          },
          reserve_cents: 1_000,
          reserve_after_cents: 1_000,
          balance_cents: 50_000,
          quota_reset_at_ms: null,
        })
      }
      return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
    })
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <MemoryRouter>
            <SellToVaultModal
              open
              onClose={vi.fn()}
              candidates={[keyCandidate, stickerCandidate]}
              worldTimeMs={1_766_210_000_000}
            />
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )

    expect(screen.getAllByText('Not tradable').length).toBeGreaterThanOrEqual(1)
    const keyCheckbox = screen.getByRole('checkbox', {
      name: 'Select CS20 Case Key (not tradable)',
    })
    expect(keyCheckbox).toBeDisabled()
    const stickerCheckbox = screen.getByRole('checkbox', { name: 'Select Sticker | Banana' })
    expect(stickerCheckbox).toBeEnabled()

    expect(screen.getByRole('button', { name: 'Select all' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
    await user.click(screen.getByRole('button', { name: 'Select all' }))
    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(previewCall).toBeTruthy()
      const init = previewCall?.[1] as RequestInit | undefined
      const body = JSON.parse(String(init?.body)) as { items: Array<{ sku?: string; qty?: number }> }
      expect(body.items).toEqual([{ sku: 'sticker-34_stack', qty: 2 }])
    })
    expect(keyCheckbox).not.toBeChecked()
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('2 selected')
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('$2.00')
    expect(screen.getByRole('button', { name: 'Clear' })).toBeEnabled()
    await user.click(screen.getByRole('button', { name: 'Clear' }))
    expect(keyCheckbox).not.toBeChecked()
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('0 selected')
  })
})


describe('SellToVaultModal platform lock matrix', () => {
  const now = 1_766_210_000_000
  const unlock = now + 42 * 60_000
  it('allows Market-only locks for Vault sell and blocks Vault/Trade/legacy/listings with platform copy', async () => {
    const user = userEvent.setup()
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.startsWith('/api/vault/intake')) {
        return jsonResponse({
          categories: [],
          items: [],
          total: 0,
          page: 1,
          per_page: 100,
          total_pages: 1,
          user_quota: null,
          quota_reset_at_ms: null,
          window_ms: 86_400_000,
          revision: 3,
          world_time_ms: now,
        })
      }
      if (url.startsWith('/api/watchlist')) {
        return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: now })
      }
      if (url.startsWith('/api/vault/items/')) {
        return jsonResponse({ quote: { tier_multiplier_bps: 10_000, reserve_multiplier_bps: 10_000 } })
      }
      if (url.startsWith('/api/vault/buyback/preview')) {
        return jsonResponse({
          revision: 3,
          world_time_ms: now,
          lines: [],
          total_cents: 100,
          item_count: 1,
          quota: {
            used_units: 0,
            used_value_cents: 0,
            used_sku_units: {},
            limit_units: 100,
            limit_value_cents: 100_000,
            per_sku_limit_units: 10,
            mina_bonus_bps: 0,
            window_ms: 86_400_000,
            reset_at_ms: null,
          },
          reserve_cents: 1_000,
          reserve_after_cents: 1_000,
          balance_cents: 50_000,
          quota_reset_at_ms: null,
        })
      }
      return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: now })
    })
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    const marketLocked: SellCandidate = {
      ...stickerCandidate,
      key: 'stack:stk_market',
      id: 'stk_market',
      sku: 'sticker-market_stack',
      name: 'Sticker | Market Locked',
      locked: false,
      lockedMarket: true,
      lockedNonMarket: false,
      unlockAtMs: unlock,
      lockKind: 'purchase',
    }
    const vaultLocked: SellCandidate = {
      ...stickerCandidate,
      key: 'stack:stk_vault',
      id: 'stk_vault',
      sku: 'sticker-vault_stack',
      name: 'Sticker | Vault Locked',
      locked: true,
      lockedMarket: false,
      lockedNonMarket: true,
      unlockAtMs: unlock,
      lockKind: 'purchase',
    }
    const legacyLocked: SellCandidate = {
      ...stickerCandidate,
      key: 'stack:stk_legacy',
      id: 'stk_legacy',
      sku: 'sticker-legacy_stack',
      name: 'Sticker | Legacy Locked',
      locked: true,
      unlockAtMs: unlock,
    }
    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <MemoryRouter>
            <SellToVaultModal
              open
              onClose={vi.fn()}
              candidates={[marketLocked, vaultLocked, legacyLocked]}
              worldTimeMs={now}
            />
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )
    const marketCheckbox = screen.getByRole('checkbox', {
      name: /Select Sticker \| Market Locked/,
    })
    expect(marketCheckbox).toBeEnabled()
    expect(screen.getByText('Locked on Market · 42 min')).toBeInTheDocument()
    const vaultCheckbox = screen.getByRole('checkbox', {
      name: /Select Sticker \| Vault Locked/,
    })
    expect(vaultCheckbox).toBeDisabled()
    expect(screen.getByText('Locked on Vault/Trade · 42 min')).toBeInTheDocument()
    const legacyCheckbox = screen.getByRole('checkbox', {
      name: /Select Sticker \| Legacy Locked/,
    })
    expect(legacyCheckbox).toBeDisabled()
    expect(screen.getByText('Locked · 42 min')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Select all' }))
    expect(marketCheckbox).toBeChecked()
    expect(vaultCheckbox).not.toBeChecked()
    expect(legacyCheckbox).not.toBeChecked()
  })
})

describe('SellToVaultModal picker scope', () => {
  it('uses Select all visible with search and disables Select all when only blocked items exist', async () => {
    const user = userEvent.setup()
    const now = 1_766_210_000_000
    const fetchMock = vi.fn(async (input: RequestInfo | URL, _init?: RequestInit) => {
      const url = String(input)
      if (url.startsWith('/api/vault/intake')) {
        return jsonResponse({
          categories: [],
          items: [],
          total: 0,
          page: 1,
          per_page: 100,
          total_pages: 1,
          user_quota: null,
          quota_reset_at_ms: null,
          window_ms: 86_400_000,
          revision: 3,
          world_time_ms: now,
        })
      }
      if (url.startsWith('/api/watchlist')) {
        return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: now })
      }
      if (url.startsWith('/api/vault/items/')) {
        return jsonResponse({ quote: { tier_multiplier_bps: 10_000, reserve_multiplier_bps: 10_000 } })
      }
      if (url.startsWith('/api/vault/buyback/preview')) {
        return jsonResponse({
          revision: 3,
          world_time_ms: now,
          lines: [],
          total_cents: 200,
          item_count: 2,
          quota: {
            used_units: 0,
            used_value_cents: 0,
            used_sku_units: {},
            limit_units: 100,
            limit_value_cents: 100_000,
            per_sku_limit_units: 10,
            mina_bonus_bps: 0,
            window_ms: 86_400_000,
            reset_at_ms: null,
          },
          reserve_cents: 1_000,
          reserve_after_cents: 1_000,
          balance_cents: 50_000,
          quota_reset_at_ms: null,
        })
      }
      return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: now })
    })
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    const makeStack = (index: number): SellCandidate => ({
      ...stickerCandidate,
      key: `stack:stk_${index}`,
      id: `stk_${index}`,
      sku: `sticker-${index}_stack`,
      name: index === 1 ? 'Sticker | Banana Alpha' : `Sticker | Apple ${index}`,
      available: 2,
      unitValueCents: 100,
    })
    const candidates = Array.from({ length: 6 }, (_, index) => makeStack(index + 1))
    const { unmount } = render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <MemoryRouter>
            <SellToVaultModal open onClose={vi.fn()} candidates={candidates} worldTimeMs={now} />
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )
    expect(screen.getByRole('button', { name: 'Select all' })).toBeEnabled()
    await waitFor(() => expect(screen.getByRole('dialog')).toHaveFocus())
    await user.type(screen.getByPlaceholderText('Search owned items…'), 'Alpha')
    expect(screen.getByRole('button', { name: 'Select all visible' })).toBeEnabled()
    await user.click(screen.getByRole('button', { name: 'Select all visible' }))
    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      const init = previewCall?.[1] as RequestInit | undefined
      const body = JSON.parse(String(init?.body)) as { items: Array<{ sku?: string; qty?: number }> }
      expect(body.items).toEqual([{ sku: 'sticker-1_stack', qty: 2 }])
    })
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('2 selected')
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('$2.00')
    unmount()

    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <MemoryRouter>
            <SellToVaultModal open onClose={vi.fn()} candidates={[keyCandidate]} worldTimeMs={now} />
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )
    expect(screen.getByRole('button', { name: 'Select all' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
  })
})

describe('SellToVaultModal execute guard', () => {
  it('never submits a selected line that becomes non-tradable before confirm', async () => {
    const user = userEvent.setup()
    const buybackMock = vi.fn()
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.startsWith('/api/vault/buyback/preview')) {
        return jsonResponse({
          revision: 3,
          world_time_ms: 1_766_210_000_000,
          lines: [],
          total_cents: 200,
          item_count: 2,
          quota: {
            used_units: 0,
            used_value_cents: 0,
            used_sku_units: {},
            limit_units: 100,
            limit_value_cents: 100_000,
            per_sku_limit_units: 10,
            mina_bonus_bps: 0,
            window_ms: 86_400_000,
            reset_at_ms: null,
          },
          reserve_cents: 1_000,
          reserve_after_cents: 1_000,
          balance_cents: 50_000,
          quota_reset_at_ms: null,
        })
      }
      if (url.startsWith('/api/vault/buyback')) {
        buybackMock()
        return jsonResponse({})
      }
      if (url.startsWith('/api/vault/intake')) {
        return jsonResponse({
          categories: [],
          items: [],
          total: 0,
          page: 1,
          per_page: 100,
          total_pages: 1,
          user_quota: null,
          quota_reset_at_ms: null,
          window_ms: 86_400_000,
          revision: 3,
          world_time_ms: 1_766_210_000_000,
        })
      }
      if (url.startsWith('/api/watchlist')) {
        return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
      }
      return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
    })
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    const view = (candidates: SellCandidate[]) => (
      <QueryClientProvider client={client}>
        <ToastProvider>
          <MemoryRouter>
            <SellToVaultModal
              open
              onClose={vi.fn()}
              candidates={candidates}
              initialSelection={[{ key: 'stack:stk_sticker', qty: 2 }]}
              tierMultiplierBps={10_000}
              reserveMultiplierBps={10_000}
              worldTimeMs={1_766_210_000_000}
            />
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>
    )
    const { rerender } = render(view([stickerCandidate]))
    await waitFor(() =>
      expect(fetchMock).toHaveBeenCalledWith(
        '/api/vault/buyback/preview',
        expect.anything(),
      ),
    )
    const sellButton = await waitFor(() => {
      const button = screen
        .getAllByRole('button')
        .find((node) => /^Sell 2 items/.test(node.textContent ?? ''))
      expect(button).toBeTruthy()
      expect(button).toBeEnabled()
      return button as HTMLButtonElement
    })

    rerender(view([{ ...stickerCandidate, tradable: false }]))
    await waitFor(() =>
      expect(
        screen.getAllByRole('button').find((node) => /^Select items to sell/.test(node.textContent ?? '')),
      ).toBeDisabled(),
    )
    await user.click(
      screen.getAllByRole('button').find((node) => /^Select items to sell/.test(node.textContent ?? ''))!,
    )
    expect(sellButton).toBeDisabled()
    expect(buybackMock).not.toHaveBeenCalled()
  })
})

describe('SellToVaultModal bid depth selection', () => {
  it('renders selectable bid levels and attaches offer id/generation/price floor to buyback requests', async () => {
    const user = userEvent.setup()
    const fetchMock = vi.fn(async (input: RequestInfo | URL, _init?: RequestInit) => {
      const url = String(input)
      if (url.startsWith('/api/vault/buyback/preview')) {
        return jsonResponse({
          revision: 3,
          world_time_ms: 1_766_210_000_000,
          lines: [],
          total_cents: 100,
          item_count: 1,
          quota: {
            used_units: 0,
            used_value_cents: 0,
            used_sku_units: {},
            limit_units: 100,
            limit_value_cents: 100_000,
            per_sku_limit_units: 10,
            mina_bonus_bps: 0,
            window_ms: 86_400_000,
            reset_at_ms: null,
          },
          reserve_cents: 1_000,
          reserve_after_cents: 1_000,
          balance_cents: 50_000,
          quota_reset_at_ms: null,
        })
      }
      if (url.startsWith('/api/vault/intake')) {
        return jsonResponse({
          categories: [],
          items: [],
          total: 0,
          page: 1,
          per_page: 100,
          total_pages: 1,
          user_quota: null,
          quota_reset_at_ms: null,
          window_ms: 86_400_000,
          revision: 3,
          world_time_ms: 1_766_210_000_000,
        })
      }
      if (url.startsWith('/api/watchlist')) {
        return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
      }
      return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
    })
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <MemoryRouter>
            <SellToVaultModal
              open
              onClose={vi.fn()}
              candidates={[stickerCandidate]}
              initialSelection={[{ key: 'stack:stk_sticker', qty: 1 }]}
              tierMultiplierBps={10_000}
              reserveMultiplierBps={10_000}
              bidLevels={[
                {
                  level: 1,
                  price_cents: 90,
                  qty: 5,
                  cumulative_qty: 5,
                  offer_id: 0xc000_0001,
                  owner_actor_id: 'vault_treasury',
                  owner_label: 'VAULT730 Treasury',
                  source: 'vault_house_buyback',
                  executable: true,
                  generation: 12,
                  revision: 4,
                  issued_tick: 100,
                  expires_tick: 105,
                  ttl_ticks: 5,
                  expires_at_ms: 1_766_210_300_000,
                },
              ]}
              offerGeneration={12}
              offerExpiresAtMs={1_766_210_300_000}
              worldTimeMs={1_766_210_000_000}
            />
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )
    expect(screen.getByTestId('sell-bid-depth')).toHaveTextContent('VAULT730 Treasury')
    expect(screen.getByTestId('sell-bid-depth')).toHaveTextContent('vault_house_buyback')
    await user.click(screen.getByTestId('sell-bid-level'))
    expect(screen.getByTestId('sell-bid-selected')).toHaveTextContent('floor $0.90')
    await waitFor(() => {
      const calls = fetchMock.mock.calls.filter(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(calls.length).toBeGreaterThanOrEqual(2)
      const last = calls[calls.length - 1]
      const init = last?.[1] as RequestInit | undefined
      const body = JSON.parse(String(init?.body)) as {
        items: Array<{ offer_id?: number; expected_generation?: number; min_price_cents?: number }>
      }
      expect(body.items[0]).toMatchObject({
        offer_id: 0xc000_0001,
        expected_generation: 12,
        min_price_cents: 90,
      })
    })
  })
})

const NOW_GROUP = 1_766_210_000_000

function inventorySellCandidate(overrides: {
  id: string
  sku: string
  name: string
  kind?: 'instance' | 'stack'
  qty?: number
  unitValueCents?: number
  buyback_cents?: number | null
  promoPurchase?: boolean
  locked?: boolean
  lockedMarket?: boolean
  lockedNonMarket?: boolean
  unlockAtMs?: number | null
  lockKind?: string | null
  status?: string
  tradable?: boolean
  variantLine?: string
}): SellCandidate {
  const kind = overrides.kind ?? 'instance'
  const qty = kind === 'stack' ? (overrides.qty ?? 1) : 1
  const unitValueCents = overrides.unitValueCents ?? 1_000
  const inventoryItem: InventoryItem = {
    kind,
    id: overrides.id,
    instance_id: kind === 'instance' ? overrides.id : null,
    stack_id: kind === 'stack' ? overrides.id : null,
    sku: overrides.sku,
    base_id: overrides.sku,
    name: overrides.name,
    base_name: overrides.name,
    image: 'item.png',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_mythical_weapon',
    rarity_name: 'Restricted',
    rarity_color: '#8847ff',
    collection: null,
    collection_name: null,
    qty,
    float_micro: kind === 'instance' ? 123_456 : null,
    wear: kind === 'instance' ? 'ft' : null,
    wear_name: kind === 'instance' ? 'Field-Tested' : null,
    edition: 'normal',
    pattern_label: null,
    pattern_tier: null,
    stickers: [],
    locked: overrides.locked ?? false,
    lock_scope: overrides.lockedNonMarket ? 'non_market' : overrides.lockedMarket ? 'market' : 'both',
    locked_market: overrides.lockedMarket ?? false,
    locked_non_market: overrides.lockedNonMarket ?? false,
    lock_kind: overrides.lockKind ?? null,
    unlock_at_ms: overrides.unlockAtMs ?? null,
    escrow_order_id: null,
    status: overrides.status ?? (overrides.locked ? 'locked' : 'available'),
    cost_basis_cents: unitValueCents * qty,
    unit_cost_cents: unitValueCents,
    value_cents: unitValueCents * qty,
    unit_value_cents: unitValueCents,
    pnl_cents: 0,
    acquired_at_ms: 0,
    source: 'vault',
    locker_id: null,
    effective_locker_id: null,
    tags: [],
    provenance_eligible: false,
    promo_purchase: overrides.promoPurchase ?? false,
    buyback_cents: overrides.buyback_cents ?? null,
    tradable: overrides.tradable ?? true,
  }
  const candidate = sellCandidateFromInventory(inventoryItem)
  return {
    ...candidate,
    variantLine: overrides.variantLine ?? candidate.variantLine,
  }
}

function groupCandidate(overrides: Partial<SellCandidate> = {}): SellCandidate {
  return {
    key: 'instance:inst_1',
    kind: 'instance',
    id: 'inst_1',
    sku: 'skin-ak-redline_ft_normal',
    name: 'AK-47 | Redline',
    variantLine: 'Field-Tested · float 0.1000',
    image: 'ak.png',
    rarityColor: '#8847ff',
    available: 1,
    locked: false,
    status: 'available',
    unitValueCents: 1_000,
    ...overrides,
  }
}

function quotaFixture() {
  return {
    used_units: 0,
    used_value_cents: 0,
    used_sku_units: {},
    limit_units: 100,
    limit_value_cents: 100_000,
    per_sku_limit_units: 10,
    mina_bonus_bps: 0,
    window_ms: 86_400_000,
    reset_at_ms: null,
  }
}

function previewFixture(
  overrides: Partial<{
    lines: Array<Record<string, unknown>>
    total_cents: number
    item_count: number
    balance_cents: number
  }> = {},
) {
  return {
    revision: 3,
    world_time_ms: NOW_GROUP,
    lines: [],
    total_cents: 0,
    item_count: 0,
    quota: quotaFixture(),
    reserve_cents: 10_000,
    reserve_after_cents: 10_000,
    balance_cents: 50_000,
    quota_reset_at_ms: null,
    ...overrides,
  }
}

function vaultFetchMock(options: {
  intakeItems?: Array<Record<string, unknown>>
  onPreview?: (body: { items: Array<Record<string, unknown>> }) => unknown
  onBuyback?: (body: { items: Array<Record<string, unknown>> }) => unknown
  preferences?: {
    bulk_presets?: unknown[]
    basket_templates?: unknown[]
  }
  catalogItems?: Array<Record<string, unknown>>
}) {
  let preferencesState = {
    schema_version: 1,
    bulk_presets: options.preferences?.bulk_presets ?? [],
    basket_templates: options.preferences?.basket_templates ?? [],
  }
  return vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input)
    if (url.startsWith('/api/me/preferences')) {
      if ((init?.method ?? 'GET') === 'PATCH') {
        const body = init?.body ? (JSON.parse(String(init.body)) as Partial<typeof preferencesState>) : {}
        preferencesState = { ...preferencesState, ...body }
        return jsonResponse({ revision: 4, world_time_ms: NOW_GROUP, ...preferencesState })
      }
      return jsonResponse({ revision: 3, world_time_ms: NOW_GROUP, ...preferencesState })
    }
    if (url.startsWith('/api/catalog/lookup')) {
      return jsonResponse({
        items: options.catalogItems ?? [],
        missing: [],
        revision: 3,
        world_time_ms: NOW_GROUP,
      })
    }
    if (url.startsWith('/api/vault/intake')) {
      return jsonResponse({
        categories: [],
        items: options.intakeItems ?? [],
        total: options.intakeItems?.length ?? 0,
        page: 1,
        per_page: 100,
        total_pages: 1,
        user_quota: null,
        quota_reset_at_ms: null,
        window_ms: 86_400_000,
        revision: 3,
        world_time_ms: NOW_GROUP,
      })
    }
    if (url.startsWith('/api/watchlist')) {
      return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: NOW_GROUP })
    }
    if (url.startsWith('/api/vault/items/')) {
      return jsonResponse({ quote: { tier_multiplier_bps: 10_000, reserve_multiplier_bps: 10_000 } })
    }
    if (url.startsWith('/api/vault/buyback/preview')) {
      const body = init?.body ? (JSON.parse(String(init.body)) as { items: Array<Record<string, unknown>> }) : { items: [] }
      return jsonResponse(options.onPreview ? options.onPreview(body) : previewFixture())
    }
    if (url.startsWith('/api/vault/buyback')) {
      const body = init?.body ? (JSON.parse(String(init.body)) as { items: Array<Record<string, unknown>> }) : { items: [] }
      if (options.onBuyback) {
        return jsonResponse(options.onBuyback(body))
      }
      return jsonResponse({
        revision: 4,
        world_time_ms: NOW_GROUP,
        sold_instances: [],
        sold_stacks: [],
        total_cents: 0,
        balance_before_cents: 50_000,
        balance_after_cents: 50_000,
        reserve_after_cents: 10_000,
        ledger_entry_id: 1,
        quota: quotaFixture(),
        message: 'Sold 0 item(s)',
      })
    }
    return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: NOW_GROUP })
  })
}

function renderSellModal(
  candidates: SellCandidate[],
  options: {
    fetchMock: ReturnType<typeof vaultFetchMock>
    initialSelection?: Array<{ key: string; qty?: number }>
  },
) {
  vi.stubGlobal('fetch', options.fetchMock)
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <MemoryRouter>
          <SellToVaultModal
            open
            onClose={vi.fn()}
            candidates={candidates}
            initialSelection={options.initialSelection}
            worldTimeMs={NOW_GROUP}
          />
        </MemoryRouter>
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('SellToVaultModal grouped buyback', () => {
  it('groups candidates by SKU into Name ×N rows with expandable entries and group totals', async () => {
    const user = userEvent.setup()
    const akCandidates = [
      groupCandidate({ key: 'instance:inst_a', id: 'inst_a', variantLine: 'Field-Tested · 0.1000', unitValueCents: 1_000 }),
      groupCandidate({ key: 'instance:inst_b', id: 'inst_b', variantLine: 'Field-Tested · 0.2000', unitValueCents: 3_000 }),
      groupCandidate({ key: 'instance:inst_c', id: 'inst_c', variantLine: 'Field-Tested · 0.3000', unitValueCents: 2_000 }),
    ]
    const caseStack = groupCandidate({
      key: 'stack:stk_case',
      kind: 'stack',
      id: 'stk_case',
      sku: 'crate-4669_stack',
      name: 'CS20 Case',
      variantLine: 'Stack',
      available: 4,
      unitValueCents: 100,
    })
    const fetchMock = vaultFetchMock({
      onPreview: (body) =>
        previewFixture({
          lines: body.items.map((item, index) => {
            const isInstance = Boolean(item.instance_id)
            const qty = Number(item.qty ?? 1)
            return {
              index,
              kind: isInstance ? 'instance' : 'stack',
              instance_id: item.instance_id ?? null,
              sku: isInstance ? 'skin-ak-redline_ft_normal' : String(item.sku),
              display_name: isInstance ? 'AK-47 | Redline' : 'CS20 Case',
              qty,
              unit_price_cents: isInstance ? 500 + index * 150 : 50,
              line_total_cents: isInstance ? 500 + index * 150 : qty * 50,
              retail_sale_cents: 900,
              intake_state: 'open',
              category_state: 'open',
            }
          }),
          total_cents: body.items.reduce(
            (sum, item, index) => sum + (item.instance_id ? 500 + index * 150 : Number(item.qty ?? 1) * 50),
            0,
          ),
          item_count: body.items.reduce((sum, item) => sum + Number(item.qty ?? 1), 0),
        }),
    })
    renderSellModal([...akCandidates, caseStack], { fetchMock })

    const groups = screen.getAllByTestId('sell-group')
    expect(groups).toHaveLength(2)
    expect(groups[0]).toHaveTextContent('AK-47 | Redline ×3')
    expect(groups[1]).toHaveTextContent('CS20 Case ×4')

    await user.click(within(groups[0]!).getByRole('button', { name: /Show 3 entries/i }))
    expect(within(groups[0]!).getAllByTestId('sell-group-entry')).toHaveLength(3)
    await user.click(within(groups[0]!).getByRole('button', { name: /Hide entries/i }))
    expect(within(groups[0]!).queryAllByTestId('sell-group-entry')).toHaveLength(0)

    await user.click(within(groups[0]!).getByRole('checkbox'))
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('3 selected')
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('$60.00')
    expect(within(groups[0]!).getByTestId('sell-group-total')).toHaveTextContent('Group total $60.00')

    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(previewCall).toBeTruthy()
      const body = JSON.parse(String((previewCall?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([
        { instance_id: 'inst_a', qty: 1 },
        { instance_id: 'inst_b', qty: 1 },
        { instance_id: 'inst_c', qty: 1 },
      ])
    })
    await waitFor(() => {
      expect(within(groups[0]!).getByTestId('sell-group-quote')).toHaveTextContent('$19.50')
    })
  })

  it('defaults partial quantities to the highest server buyback values first via the production inventory mapping', async () => {
    const user = userEvent.setup()
    const unique = [
      inventorySellCandidate({
        id: 'inst_a',
        sku: 'skin-ak-redline_ft_normal',
        name: 'AK-47 | Redline',
        unitValueCents: 1_000,
        buyback_cents: 100,
      }),
      inventorySellCandidate({
        id: 'inst_b',
        sku: 'skin-ak-redline_ft_normal',
        name: 'AK-47 | Redline',
        unitValueCents: 1_000,
        buyback_cents: 300,
      }),
      inventorySellCandidate({
        id: 'inst_c',
        sku: 'skin-ak-redline_ft_normal',
        name: 'AK-47 | Redline',
        unitValueCents: 1_000,
        buyback_cents: 200,
      }),
    ]
    expect(unique.map((candidate) => candidate.buybackCents)).toEqual([100, 300, 200])
    const stack = inventorySellCandidate({
      id: 'stk_case',
      kind: 'stack',
      sku: 'crate-4669_stack',
      name: 'CS20 Case',
      qty: 5,
      unitValueCents: 100,
      buyback_cents: 40,
    })
    const fetchMock = vaultFetchMock({})
    renderSellModal([...unique, stack], { fetchMock })
    const groups = screen.getAllByTestId('sell-group')

    await user.click(within(groups[0]!).getByRole('checkbox'))
    await user.click(
      screen.getByRole('button', { name: /Decrease sell quantity for ak-47 \| redline/i }),
    )
    await waitFor(() => {
      const previewCalls = fetchMock.mock.calls.filter(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      const last = previewCalls[previewCalls.length - 1]
      const body = JSON.parse(String((last?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([
        { instance_id: 'inst_b', qty: 1 },
        { instance_id: 'inst_c', qty: 1 },
      ])
    })

    await user.click(screen.getByRole('button', { name: 'Clear' }))
    await user.click(within(groups[1]!).getByRole('checkbox'))
    await user.click(
      screen.getByRole('button', { name: /Decrease sell quantity for cs20 case/i }),
    )
    await user.click(
      screen.getByRole('button', { name: /Decrease sell quantity for cs20 case/i }),
    )
    expect(screen.getByRole('textbox', { name: 'Sell quantity for CS20 Case' })).toHaveValue('3')
    await waitFor(() => {
      const previewCalls = fetchMock.mock.calls.filter(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      const last = previewCalls[previewCalls.length - 1]
      const body = JSON.parse(String((last?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([{ sku: 'crate-4669_stack', qty: 3 }])
    })
  })

  it('selects all eligible groups while skipping blocked/locked/non-tradable entries with explanations', async () => {
    const user = userEvent.setup()
    const now = NOW_GROUP
    const candidates = [
      groupCandidate({ key: 'instance:inst_ok', id: 'inst_ok', sku: 'skin-healthy', name: 'Healthy Skin' }),
      groupCandidate({
        key: 'stack:stk_promo',
        kind: 'stack',
        id: 'stk_promo',
        sku: 'crate-promo_stack',
        name: 'Promo Case',
        variantLine: 'Stack',
        available: 2,
        promoPurchase: true,
      }),
      groupCandidate({
        key: 'stack:stk_full',
        kind: 'stack',
        id: 'stk_full',
        sku: 'crate-full_stack',
        name: 'Full Case',
        variantLine: 'Stack',
        available: 2,
      }),
      groupCandidate({
        key: 'stack:stk_locked',
        kind: 'stack',
        id: 'stk_locked',
        sku: 'crate-locked_stack',
        name: 'Locked Case',
        variantLine: 'Stack',
        available: 2,
        locked: true,
        lockedNonMarket: true,
        lockedMarket: false,
        unlockAtMs: now + 60_000,
        lockKind: 'purchase',
      }),
      groupCandidate({
        key: 'stack:stk_key',
        kind: 'stack',
        id: 'stk_key',
        sku: 'key-cs20_stack',
        name: 'CS20 Case Key',
        variantLine: 'Stack',
        available: 2,
        tradable: false,
      }),
    ]
    const fetchMock = vaultFetchMock({
      intakeItems: [
        {
          sku: 'crate-full_stack',
          intake_state: 'full',
          category_state: 'open',
        },
      ],
    })
    renderSellModal(candidates, { fetchMock })
    await waitFor(() => {
      const full = screen
        .getAllByTestId('sell-group')
        .find((node) => node.getAttribute('data-sku') === 'crate-full_stack')
      expect(full).toBeTruthy()
      expect(within(full!).getByRole('note')).toHaveTextContent(/not buying right now/i)
    })
    const groups = screen.getAllByTestId('sell-group')
    const fullGroup = groups.find((node) => node.getAttribute('data-sku') === 'crate-full_stack')!
    const lockedGroup = groups.find((node) => node.getAttribute('data-sku') === 'crate-locked_stack')!
    const keyGroup = groups.find((node) => node.getAttribute('data-sku') === 'key-cs20_stack')!
    const promoGroup = groups.find((node) => node.getAttribute('data-sku') === 'crate-promo_stack')!

    expect(within(promoGroup).getByText('Promo · buyback capped')).toBeInTheDocument()
    expect(within(fullGroup).getByRole('checkbox')).toBeDisabled()
    expect(within(lockedGroup).getByRole('checkbox')).toBeDisabled()
    expect(within(keyGroup).getByRole('checkbox')).toBeDisabled()
    expect(within(keyGroup).getAllByText('Not tradable').length).toBeGreaterThanOrEqual(1)

    await user.click(screen.getByRole('button', { name: 'Select all' }))
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('3 selected')
    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(previewCall).toBeTruthy()
      const body = JSON.parse(String((previewCall?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([
        { instance_id: 'inst_ok', qty: 1 },
        { sku: 'crate-promo_stack', qty: 2 },
      ])
    })
  })

  it('separates locked and listed counts in grouped headers and explains partial blocks', () => {
    const now = NOW_GROUP
    const unlock = now + 60_000
    const candidates = [
      // Locked non-listed group (partial: one locked, one available).
      inventorySellCandidate({
        id: 'lock_a',
        sku: 'skin-locked_ft_normal',
        name: 'Locked Skin',
        unitValueCents: 500,
        locked: true,
        lockedNonMarket: true,
        lockedMarket: false,
        unlockAtMs: unlock,
        lockKind: 'purchase',
      }),
      inventorySellCandidate({
        id: 'lock_b',
        sku: 'skin-locked_ft_normal',
        name: 'Locked Skin',
        unitValueCents: 500,
      }),
      // Listed group (partial: one listed, one available).
      inventorySellCandidate({
        id: 'listed_a',
        sku: 'skin-listed_ft_normal',
        name: 'Listed Skin',
        unitValueCents: 600,
        status: 'listed',
      }),
      inventorySellCandidate({
        id: 'listed_b',
        sku: 'skin-listed_ft_normal',
        name: 'Listed Skin',
        unitValueCents: 600,
      }),
      // Mixed group: one listed, one locked, one available.
      inventorySellCandidate({
        id: 'mixed_a',
        sku: 'skin-mixed_ft_normal',
        name: 'Mixed Skin',
        unitValueCents: 700,
        status: 'listed',
      }),
      inventorySellCandidate({
        id: 'mixed_b',
        sku: 'skin-mixed_ft_normal',
        name: 'Mixed Skin',
        unitValueCents: 700,
        locked: true,
        lockedNonMarket: true,
        lockedMarket: false,
        unlockAtMs: unlock,
        lockKind: 'purchase',
      }),
      inventorySellCandidate({
        id: 'mixed_c',
        sku: 'skin-mixed_ft_normal',
        name: 'Mixed Skin',
        unitValueCents: 700,
      }),
    ]
    const fetchMock = vaultFetchMock({})
    renderSellModal(candidates, { fetchMock })
    const groups = screen.getAllByTestId('sell-group')
    const lockedGroup = groups.find((node) => node.getAttribute('data-sku') === 'skin-locked_ft_normal')!
    const listedGroup = groups.find((node) => node.getAttribute('data-sku') === 'skin-listed_ft_normal')!
    const mixedGroup = groups.find((node) => node.getAttribute('data-sku') === 'skin-mixed_ft_normal')!

    expect(lockedGroup).toHaveTextContent('Locked Skin ×2')
    expect(within(lockedGroup).getByText('Locked')).toBeInTheDocument()
    expect(within(lockedGroup).queryByText('Listed')).not.toBeInTheDocument()
    expect(within(lockedGroup).getByRole('note')).toHaveTextContent(/unavailable/i)
    expect(within(lockedGroup).getByRole('checkbox')).toBeEnabled()

    expect(listedGroup).toHaveTextContent('Listed Skin ×2')
    expect(within(listedGroup).getByText('Listed')).toBeInTheDocument()
    expect(within(listedGroup).queryByText('Locked')).not.toBeInTheDocument()
    expect(within(listedGroup).getByRole('note')).toHaveTextContent(/unavailable/i)

    expect(mixedGroup).toHaveTextContent('Mixed Skin ×3')
    expect(within(mixedGroup).getByText('Listed')).toBeInTheDocument()
    expect(within(mixedGroup).getByText('Locked')).toBeInTheDocument()
    expect(within(mixedGroup).getByRole('note')).toHaveTextContent(/unavailable/i)
  })

  it('previews totals, executes exact instance/stack items and renders a named USD receipt', async () => {
    const user = userEvent.setup()
    const akA = groupCandidate({ key: 'instance:inst_a', id: 'inst_a', unitValueCents: 1_000 })
    const akB = groupCandidate({ key: 'instance:inst_b', id: 'inst_b', unitValueCents: 1_200 })
    const stack = groupCandidate({
      key: 'stack:stk_case',
      kind: 'stack',
      id: 'stk_case',
      sku: 'crate-4669_stack',
      name: 'CS20 Case',
      variantLine: 'Stack',
      available: 3,
      unitValueCents: 100,
    })
    const previewLines = [
      {
        index: 0,
        kind: 'instance',
        instance_id: 'inst_a',
        sku: 'skin-ak-redline_ft_normal',
        display_name: 'AK-47 | Redline',
        qty: 1,
        unit_price_cents: 500,
        line_total_cents: 500,
        retail_sale_cents: 900,
        intake_state: 'open',
        category_state: 'open',
      },
      {
        index: 1,
        kind: 'instance',
        instance_id: 'inst_b',
        sku: 'skin-ak-redline_ft_normal',
        display_name: 'AK-47 | Redline',
        qty: 1,
        unit_price_cents: 700,
        line_total_cents: 700,
        retail_sale_cents: 900,
        intake_state: 'open',
        category_state: 'open',
      },
      {
        index: 2,
        kind: 'stack',
        instance_id: null,
        sku: 'crate-4669_stack',
        display_name: 'CS20 Case',
        qty: 3,
        unit_price_cents: 100,
        line_total_cents: 300,
        retail_sale_cents: 150,
        intake_state: 'open',
        category_state: 'open',
      },
    ]
    const fetchMock = vaultFetchMock({
      onPreview: () =>
        previewFixture({
          lines: previewLines,
          total_cents: 1_500,
          item_count: 5,
          balance_cents: 50_000,
        }),
      onBuyback: () => ({
        revision: 4,
        world_time_ms: NOW_GROUP,
        sold_instances: ['inst_a', 'inst_b'],
        sold_stacks: [
          { sku: 'crate-4669_stack', qty: 3, unit_price_cents: 100, total_cents: 300 },
        ],
        total_cents: 1_500,
        balance_before_cents: 50_000,
        balance_after_cents: 51_500,
        reserve_after_cents: 8_500,
        ledger_entry_id: 7,
        quota: quotaFixture(),
        message: 'Sold 5 item(s)',
        counterparty_label: 'VAULT730',
        profile_balance_delta_cents: 1_500,
        counterparty_balance_delta_cents: -1_500,
      }),
    })
    renderSellModal([akA, akB, stack], { fetchMock })
    await user.click(screen.getByRole('button', { name: 'Select all' }))
    const expectedItems = [
      { instance_id: 'inst_a', qty: 1 },
      { instance_id: 'inst_b', qty: 1 },
      { sku: 'crate-4669_stack', qty: 3 },
    ]
    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(previewCall).toBeTruthy()
      const body = JSON.parse(String((previewCall?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual(expectedItems)
    })
    expect(screen.getByTestId('buyback-preview-total')).toHaveTextContent('$15.00')

    const sellButton = await screen.findByRole('button', { name: /Sell 5 items · \$15\.00/i })
    await waitFor(() => expect(sellButton).toBeEnabled())
    await user.click(sellButton)

    await waitFor(() => {
      const buybackCall = fetchMock.mock.calls.find(
        ([url]) =>
          String(url).startsWith('/api/vault/buyback') &&
          !String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(buybackCall).toBeTruthy()
      const body = JSON.parse(String((buybackCall?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual(expectedItems)
    })

    const receipt = await screen.findByTestId('sell-success')
    expect(receipt).toHaveTextContent('AK-47 | Redline ×2')
    expect(receipt).toHaveTextContent('CS20 Case ×3')
    expect(receipt).toHaveTextContent('$12.00')
    expect(receipt).toHaveTextContent('$3.00')
    expect(receipt).toHaveTextContent('$15.00')
    expect(receipt).not.toHaveTextContent('skin-ak-redline_ft_normal')
    expect(receipt).not.toHaveTextContent('crate-4669_stack')
  })
})

describe('SellToVaultModal T25/T26 preset and CSV field fill', () => {
  it('applies a saved Vault sell preset by filling filtered selection quantities without executing', async () => {
    const user = userEvent.setup()
    const candidates = [
      groupCandidate({
        key: 'stack:stk_alpha',
        kind: 'stack',
        id: 'stk_alpha',
        sku: 'sticker-1_stack',
        name: 'Sticker Alpha',
        variantLine: 'Stack',
        available: 3,
        unitValueCents: 500,
      }),
      groupCandidate({
        key: 'stack:stk_beta',
        kind: 'stack',
        id: 'stk_beta',
        sku: 'sticker-2_stack',
        name: 'Sticker Beta',
        variantLine: 'Stack',
        available: 2,
        unitValueCents: 300,
      }),
    ]
    const fetchMock = vaultFetchMock({
      preferences: {
        bulk_presets: [
          {
            id: 'preset_sell',
            name: 'Alpha only x1',
            kind: 'vault_sell',
            price_offset_bps: 0,
            sku_filters: ['sticker-1_stack'],
            group_qty_cap: 1,
            sort_by: 'value',
            sort_dir: 'desc',
          },
        ],
      },
    })
    renderSellModal(candidates, {
      fetchMock,
      initialSelection: [
        { key: 'stack:stk_alpha', qty: 3 },
        { key: 'stack:stk_beta', qty: 2 },
      ],
    })
    const presetSelect = await waitFor(() => {
      const select = screen.getByLabelText('Saved bulk presets')
      expect(select).toBeEnabled()
      return select
    })
    await user.selectOptions(presetSelect, 'preset_sell')
    await user.click(screen.getByRole('button', { name: 'Apply preset' }))

    const groups = screen.getAllByTestId('sell-group')
    expect(groups).toHaveLength(1)
    expect(groups[0]).toHaveAttribute('data-sku', 'sticker-1_stack')
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('1 selected')
    await waitFor(() => {
      const previewCalls = fetchMock.mock.calls.filter(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(previewCalls.length).toBeGreaterThanOrEqual(2)
      const last = previewCalls[previewCalls.length - 1]
      const body = JSON.parse(String((last?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([{ sku: 'sticker-1_stack', qty: 1 }])
    })
    expect(
      fetchMock.mock.calls.filter(
        ([url]) =>
          String(url).startsWith('/api/vault/buyback') &&
          !String(url).startsWith('/api/vault/buyback/preview'),
      ),
    ).toHaveLength(0)

    // "Select all visible" obeys the active SKU filter and qty cap rather than
    // falling back to all groups.
    await user.click(screen.getByRole('button', { name: 'Clear' }))
    expect(screen.getByRole('button', { name: 'Select all visible' })).toBeEnabled()
    await user.click(screen.getByRole('button', { name: 'Select all visible' }))
    await waitFor(() => {
      const previewCalls = fetchMock.mock.calls.filter(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      const last = previewCalls[previewCalls.length - 1]
      const body = JSON.parse(String((last?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([{ sku: 'sticker-1_stack', qty: 1 }])
    })
  })

  it('drops initially preselected hidden instance groups when a preset filter/cap applies', async () => {
    const user = userEvent.setup()
    const candidates = [
      groupCandidate({
        key: 'instance:inst_a1',
        id: 'inst_a1',
        sku: 'skin-a_ft_normal',
        name: 'Skin A',
        variantLine: 'FT · 0.1000',
        unitValueCents: 1_000,
      }),
      groupCandidate({
        key: 'instance:inst_a2',
        id: 'inst_a2',
        sku: 'skin-a_ft_normal',
        name: 'Skin A',
        variantLine: 'FT · 0.2000',
        unitValueCents: 1_000,
      }),
      groupCandidate({
        key: 'instance:inst_b',
        id: 'inst_b',
        sku: 'skin-b_ft_normal',
        name: 'Skin B',
        variantLine: 'FT · 0.3000',
        unitValueCents: 9_999,
      }),
    ]
    const fetchMock = vaultFetchMock({
      preferences: {
        bulk_presets: [
          {
            id: 'preset_instances',
            name: 'A only x1',
            kind: 'vault_sell',
            price_offset_bps: 0,
            sku_filters: ['skin-a_ft_normal'],
            group_qty_cap: 1,
            sort_by: 'value',
            sort_dir: 'desc',
          },
        ],
      },
    })
    renderSellModal(candidates, {
      fetchMock,
      initialSelection: [
        { key: 'instance:inst_a1', qty: 1 },
        { key: 'instance:inst_a2', qty: 1 },
        { key: 'instance:inst_b', qty: 1 },
      ],
    })
    const presetSelect = await waitFor(() => {
      const select = screen.getByLabelText('Saved bulk presets')
      expect(select).toBeEnabled()
      return select
    })
    await user.selectOptions(presetSelect, 'preset_instances')
    await user.click(screen.getByRole('button', { name: 'Apply preset' }))
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('1 selected')
    await waitFor(() => {
      const previewCalls = fetchMock.mock.calls.filter(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      const last = previewCalls[previewCalls.length - 1]
      const body = JSON.parse(String((last?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([{ instance_id: 'inst_a1', qty: 1 }])
    })
  })

  it('sorts Vault groups by real catalog liquidity tier deterministically', async () => {
    const user = userEvent.setup()
    const make = (suffix: string, value: number) =>
      groupCandidate({
        key: `stack:stk_${suffix}`,
        kind: 'stack',
        id: `stk_${suffix}`,
        sku: `skin-${suffix}_stack`,
        name: `Skin ${suffix.toUpperCase()}`,
        variantLine: 'Stack',
        available: 1,
        unitValueCents: value,
      })
    const candidates = [make('a', 1_000), make('b', 1_000), make('c', 1_000)]
    const fetchMock = vaultFetchMock({
      catalogItems: [
        { sku: 'skin-a_stack', liquidity_tier: 'low' },
        { sku: 'skin-b_stack', liquidity_tier: 'high' },
        { sku: 'skin-c_stack', liquidity_tier: 'medium' },
      ],
    })
    renderSellModal(candidates, { fetchMock })
    expect(screen.getAllByTestId('sell-group').map((node) => node.getAttribute('data-sku'))).toEqual([
      'skin-a_stack',
      'skin-b_stack',
      'skin-c_stack',
    ])
    await user.selectOptions(screen.getByLabelText('Group sort field'), 'liquidity')
    await waitFor(() =>
      expect(
        screen.getAllByTestId('sell-group').map((node) => node.getAttribute('data-sku')),
      ).toEqual(['skin-b_stack', 'skin-c_stack', 'skin-a_stack']),
    )
    await user.selectOptions(screen.getByLabelText('Group sort direction'), 'asc')
    await waitFor(() =>
      expect(
        screen.getAllByTestId('sell-group').map((node) => node.getAttribute('data-sku')),
      ).toEqual(['skin-a_stack', 'skin-c_stack', 'skin-b_stack']),
    )
  })

  it('applies imported CSV quantities to selection fields without executing buyback', async () => {
    const user = userEvent.setup()
    const candidate = groupCandidate({
      key: 'stack:stk_alpha',
      kind: 'stack',
      id: 'stk_alpha',
      sku: 'sticker-1_stack',
      name: 'Sticker Alpha',
      variantLine: 'Stack',
      available: 4,
      unitValueCents: 500,
    })
    const fetchMock = vaultFetchMock({})
    renderSellModal([candidate], { fetchMock })
    fireEvent.change(screen.getByLabelText('CSV text'), {
      target: { value: 'sku,name,qty,price_usd\r\nsticker-1_stack,Sticker Alpha,2,5.00' },
    })
    await user.click(screen.getByRole('button', { name: 'Preview import' }))
    await user.click(screen.getByRole('button', { name: 'Apply 1 valid row to fields' }))
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('2 selected')
    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(previewCall).toBeTruthy()
      const body = JSON.parse(String((previewCall?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([{ sku: 'sticker-1_stack', qty: 2 }])
    })
    expect(
      fetchMock.mock.calls.filter(
        ([url]) =>
          String(url).startsWith('/api/vault/buyback') &&
          !String(url).startsWith('/api/vault/buyback/preview'),
      ),
    ).toHaveLength(0)
  })
})
