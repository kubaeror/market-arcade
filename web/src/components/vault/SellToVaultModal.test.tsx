import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { SellCandidate } from '../../lib/sell'
import { ToastProvider } from '../ui/ToastProvider'
import { SellToVaultModal } from './SellToVaultModal'
import { jsonResponse, keyCandidate, stickerCandidate } from './SellToVaultModal.testSupport'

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
