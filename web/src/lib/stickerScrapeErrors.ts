import { isApiError } from '../api/client'
import type { InventoryItem } from '../api/types'
import { itemDisplayName, skuDisplayName } from './skuDisplay'

export interface StickerScrapeErrorContext {
  entry: Pick<InventoryItem, 'name' | 'base_name' | 'sku' | 'base_id'>
  stickerSku: string
  /** Optional catalog/preview display name resolved by the caller. */
  stickerName?: string | null
  /** Zero-based slot used by the API; user-facing copy is 1-based. */
  slot: number
}

const STALE_SCRAPE_ERROR_CODES = new Set([
  'invalid_sticker_scrape',
  'invalid_sticker_craft',
  'item_locked',
  'collateral_locked',
  'instance_not_found',
])

/**
 * Maps sticker scrape API errors to display-safe copy. Known backend messages
 * are never echoed because they can embed raw instance ids and 0-based slots.
 */
export function stickerScrapeErrorMessage(
  error: unknown,
  { entry, stickerSku, stickerName: resolvedStickerName, slot }: StickerScrapeErrorContext,
): string {
  const instanceName = itemDisplayName({
    name: entry.name,
    base_name: entry.base_name,
    sku: entry.sku,
    base_id: entry.base_id,
  })
  const stickerName = resolvedStickerName?.trim() || skuDisplayName(stickerSku)
  const slotNumber = slot + 1

  if (isApiError(error)) {
    switch (error.code) {
      case 'invalid_sticker_scrape':
        return `${stickerName} is no longer in slot ${slotNumber} of ${instanceName}. The item may have changed — refresh and try again.`
      case 'invalid_sticker_craft':
        if (/cannot hold stickers/i.test(error.message)) {
          return 'Knives, gloves and agents cannot hold stickers.'
        }
        return `${instanceName} cannot have stickers changed right now. Refresh the item and try again.`
      case 'item_locked':
        return `${instanceName} is locked on Vault/Trade, so its stickers cannot be scraped. Refresh the item to see its current status.`
      case 'collateral_locked':
        return `${instanceName} is pledged as credit collateral, so its stickers cannot be scraped. Release it from collateral first.`
      case 'profile_retired':
        return 'This profile has been retired, so stickers cannot be scraped.'
      case 'insufficient_items':
        return `There are not enough available ${stickerName} units for this action. Refresh your inventory and try again.`
      case 'instance_not_found':
        return `${instanceName} could not be found in your inventory. Refresh inventory and try again.`
      default:
        break
    }
  }

  return `Could not scrape ${stickerName} from slot ${slotNumber} of ${instanceName}. Refresh the item and try again.`
}

/** Errors after which inventory/credit state may have changed under the UI. */
export function isStaleStickerScrapeError(error: unknown): boolean {
  return isApiError(error) && STALE_SCRAPE_ERROR_CODES.has(error.code)
}
