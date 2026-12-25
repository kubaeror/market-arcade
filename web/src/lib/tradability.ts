/**
 * Shared client-side tradability semantics for VAULT730.
 *
 * The server exposes an optional `tradable` flag on inventory entries and
 * Vault items. Missing/undefined keeps fixture and older-server compatibility
 * (treat as tradable); only an explicit `false` marks keys and the five
 * collectible medal/trophy kinds as non-tradable.
 */

export const NOT_TRADABLE_LABEL = 'Not tradable'

export const NON_TRADABLE_REASON =
  'Keys and collectible medals/trophies are not tradable — they cannot be listed, sold, traded or pledged on any venue.'

export const NON_TRADABLE_ERROR_MESSAGE =
  'This item is not tradable. Keys and collectible medals/trophies cannot be listed, sold or traded.'

export function isItemTradable(item: unknown): boolean {
  if (item == null || typeof item !== 'object') {
    return true
  }
  return (item as { tradable?: unknown }).tradable !== false
}

export function isItemNonTradable(item: unknown): boolean {
  return !isItemTradable(item)
}

export function tradableLabel(item: unknown): string | null {
  return isItemTradable(item) ? null : NOT_TRADABLE_LABEL
}

export function nonTradableReason(item: unknown): string | null {
  return isItemTradable(item) ? null : NON_TRADABLE_REASON
}

export function filterTradableItems<T>(items: T[]): T[] {
  return items.filter((item) => isItemTradable(item))
}

export function countNonTradableItems(items: unknown[]): number {
  return items.reduce<number>((count, item) => count + (isItemNonTradable(item) ? 1 : 0), 0)
}
