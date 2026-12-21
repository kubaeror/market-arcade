/** Central TanStack Query key factory. */

import type { InventoryParams, MarketItemsParams, TapeParams, VaultItemsParams } from './endpoints'

export const queryKeys = {
  bootstrap: ['bootstrap'] as const,
  status: ['world', 'status'] as const,
  profiles: ['profiles'] as const,
  calendar: ['calendar'] as const,
  me: ['me'] as const,
  offlineReport: ['offline-report'] as const,
  contacts: ['contacts'] as const,
  contact: (id: string) => ['contacts', id] as const,
  exchange: ['exchange'] as const,
  wanted: ['wanted'] as const,
  quiet: ['quiet'] as const,
  lots: ['lots'] as const,
  quests: ['quests'] as const,
  paths: ['paths'] as const,
  journal: ['journal'] as const,
  armory: ['armory'] as const,
  watchlist: ['watchlist'] as const,
  market: {
    all: ['market'] as const,
    items: (params: MarketItemsParams) => ['market', 'items', params] as const,
    detail: (sku: string) => ['market', 'detail', sku] as const,
    book: (sku: string) => ['market', 'book', sku] as const,
    trades: (sku: string, params: TapeParams = {}) =>
      ['market', 'trades', sku, params] as const,
    candles: (sku: string, interval: string) => ['market', 'candles', sku, interval] as const,
    orders: (status: string) => ['market', 'orders', status] as const,
    allOrders: ['market', 'orders'] as const,
    myOrdersPrefix: ['market', 'orders'] as const,
  },
  tape: (params: TapeParams = {}) => ['tape', params] as const,
  inventory: (params: InventoryParams = {}) => ['inventory', params] as const,
  inventoryRoot: ['inventory'] as const,
  inventoryRules: ['inventory', 'rules'] as const,
  vault: {
    all: ['vault'] as const,
    items: (params: VaultItemsParams = {}) => ['vault', 'items', params] as const,
    detail: (sku: string) => ['vault', 'detail', sku] as const,
    intake: ['vault', 'intake'] as const,
    promos: ['vault', 'promos'] as const,
  },
  pedigree: (instanceId: string) => ['pedigree', instanceId] as const,
  tickerMovers: ['ticker', 'movers'] as const,
}
