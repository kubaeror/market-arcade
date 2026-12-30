import type { MarketItemSummary } from '../../api/types'
import type {
  SavedScreen,
  ScreenAlert,
  ScreenerColumnId,
  ScreenerRow,
} from '../../lib/screener'
import { SCREENER_COLUMNS } from '../../lib/screener'
import { savedScreenValidationError } from '../../lib/screenerRules'

export interface SelectedRowMeta {
  sku: string
  name: string
  image: string
  rarity_color: string
  price_cents: number | null
  reference_price_cents: number
}

export function selectedMetaFromRow(
  row: Pick<
    ScreenerRow,
    'sku' | 'name' | 'image' | 'rarity_color' | 'price_cents' | 'reference_price_cents'
  >,
): SelectedRowMeta {
  return {
    sku: row.sku,
    name: row.name,
    image: row.image,
    rarity_color: row.rarity_color,
    price_cents: row.price_cents,
    reference_price_cents: row.reference_price_cents,
  }
}

export function validateSavedScreens(screens: SavedScreen[]): Record<string, string> {
  const errors: Record<string, string> = {}
  const seenIds = new Set<string>()
  for (const screen of screens) {
    const id = screen.id.trim()
    let error = savedScreenValidationError(screen)
    if (!error && seenIds.has(id)) {
      error = 'Duplicate saved screen id.'
    }
    if (id) {
      seenIds.add(id)
    }
    if (error) {
      errors[screen.id] = error
    }
  }
  return errors
}

export function collectSelectedRows(
  selectedSkus: string[],
  pageRowsBySku: Map<string, ScreenerRow>,
  lookupBySku: Map<string, MarketItemSummary>,
  selectedBySku: Record<string, SelectedRowMeta>,
): SelectedRowMeta[] {
  return selectedSkus
    .map((sku) => {
      const pageRow = pageRowsBySku.get(sku)
      if (pageRow) {
        return selectedMetaFromRow(pageRow)
      }
      const lookup = lookupBySku.get(sku)
      if (lookup) {
        return selectedMetaFromRow({
          sku,
          name: lookup.name,
          image: lookup.image,
          rarity_color: lookup.rarity_color,
          price_cents: lookup.best_ask_cents ?? lookup.reference_price_cents,
          reference_price_cents: lookup.reference_price_cents,
        })
      }
      return selectedBySku[sku]
    })
    .filter((row): row is SelectedRowMeta => Boolean(row))
}

export function countScreenMatches(
  screens: readonly { id: string; total: number }[] | undefined,
): Record<string, number> {
  const counts: Record<string, number> = {}
  for (const result of screens ?? []) {
    counts[result.id] = result.total
  }
  return counts
}

export function activeScreenerColumns(columns: ScreenerColumnId[]) {
  const set = new Set(columns)
  return SCREENER_COLUMNS.filter((column) => set.has(column.id))
}

export function mergeScreenAlerts(
  current: ScreenAlert[],
  alerts: ScreenAlert[],
): ScreenAlert[] {
  const merged = [...current]
  for (const alert of alerts) {
    const existing = merged.find((entry) => entry.screenId === alert.screenId)
    if (existing) {
      existing.newSkus = [...new Set([...existing.newSkus, ...alert.newSkus])]
    } else {
      merged.push(alert)
    }
  }
  return merged
}
