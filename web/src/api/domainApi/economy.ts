/** Player economy ledger and market paging helpers. */

import { api } from '../client'
import type { EconomyLedgerResponse, MarketItemSummary, MarketItemsResponse } from '../types'
import type { EconomyLedgerParams } from './operator'

export const economyApi = {
  ledger: (params: EconomyLedgerParams = {}) =>
    api.get<EconomyLedgerResponse>('/me/economy/ledger', params),
}

/** Fetches every market SKU summary across bounded pages (100 per page). */
export async function fetchAllMarketItems(): Promise<MarketItemSummary[]> {
  const first = await api.get<MarketItemsResponse>('/market/items', {
    page: 1,
    per_page: 100,
    sort: 'top_volume',
  })
  const items = [...first.items]
  const extraPages: number[] = []
  for (let page = 2; page <= first.total_pages; page += 1) {
    extraPages.push(page)
  }
  if (extraPages.length > 0) {
    const rest = await Promise.all(
      extraPages.map((page) =>
        api.get<MarketItemsResponse>('/market/items', {
          page,
          per_page: 100,
          sort: 'top_volume',
        }),
      ),
    )
    for (const response of rest) {
      items.push(...response.items)
    }
  }
  return items
}
