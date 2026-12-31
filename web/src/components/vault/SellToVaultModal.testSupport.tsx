import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import { sellCandidateFromInventory, type SellCandidate } from '../../lib/sell'
import { ToastProvider } from '../ui/ToastProvider'
import { SellToVaultModal } from './SellToVaultModal'

export function jsonResponse(body: unknown, status = 200) {
  return { ok: status >= 200 && status < 300, status, text: async () => JSON.stringify(body) } as Response
}

export const keyCandidate: SellCandidate = {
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

export const stickerCandidate: SellCandidate = {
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

export const NOW_GROUP = 1_766_210_000_000

export function inventorySellCandidate(overrides: {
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

export function groupCandidate(overrides: Partial<SellCandidate> = {}): SellCandidate {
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

export function quotaFixture() {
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

export function previewFixture(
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

export function vaultFetchMock(options: {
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

export function renderSellModal(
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
