import type { PredictionMarketItem } from '../../api/types'

export type PredictionsTab = 'markets' | 'positions' | 'resolved'
export type PredictionStatusFilter = 'all' | 'open' | 'closed'

export function parsePredictionTab(raw: string | null): PredictionsTab {
  return raw === 'positions' || raw === 'resolved' ? raw : 'markets'
}

export function marketPhase(
  item: PredictionMarketItem,
  worldNow: number,
): 'open' | 'closed' | 'settled' {
  if (item.status === 'resolved' || item.status === 'void') {
    return 'settled'
  }
  if (item.status === 'closed' || item.close_at_ms <= worldNow) {
    return 'closed'
  }
  return 'open'
}

export function activePredictionMarkets(
  items: PredictionMarketItem[],
  worldNow: number,
): PredictionMarketItem[] {
  return items.filter((item) => marketPhase(item, worldNow) !== 'settled')
}

export function settledPredictionMarkets(
  items: PredictionMarketItem[],
  worldNow: number,
): PredictionMarketItem[] {
  return items
    .filter((item) => marketPhase(item, worldNow) === 'settled')
    .sort((a, b) => b.resolve_at_ms - a.resolve_at_ms)
}

export function filterPredictionMarkets(
  activeMarkets: PredictionMarketItem[],
  statusFilter: PredictionStatusFilter,
  worldNow: number,
): PredictionMarketItem[] {
  const list = activeMarkets.filter((item) => {
    const phase = marketPhase(item, worldNow)
    if (statusFilter === 'all') {
      return true
    }
    return phase === statusFilter
  })
  return list.sort((a, b) => {
    const rank = (item: PredictionMarketItem) =>
      marketPhase(item, worldNow) === 'open' ? 0 : 1
    return rank(a) - rank(b) || a.close_at_ms - b.close_at_ms || a.market_id.localeCompare(b.market_id)
  })
}

export function countOpenPredictionMarkets(
  activeMarkets: PredictionMarketItem[],
  worldNow: number,
): number {
  return activeMarkets.filter((item) => marketPhase(item, worldNow) === 'open').length
}
