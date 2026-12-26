import type { StickerPreview } from '../api/types'
import { isRawItemId, skuDisplayName } from './skuDisplay'

/** Maximum sticker slots on an eligible CS2 weapon skin. */
export const WEAPON_STICKER_SLOTS = 5

/** Shared disabled-reason copy for item types that cannot hold stickers. */
export const INELIGIBLE_STICKER_REASON =
  'Knives, gloves and agents cannot hold stickers'

/** Weapon skin categories eligible for up to five sticker slots. */
const ELIGIBLE_CATEGORIES = new Set(['rifles', 'pistols', 'smgs', 'heavy', 'equipment'])
const EXCLUDED_CATEGORIES = new Set(['knives', 'gloves', 'agents'])

export interface StickerSlotInfo {
  category?: string | null
  sticker_slots?: number | null
  sticker_slots_free?: number | null
  stickers?: readonly unknown[] | null
}

/** Sticker slots allowed on an item; prefers server `sticker_slots`. */
export function stickerSlotsAllowed(item: StickerSlotInfo): number {
  if (typeof item.sticker_slots === 'number' && Number.isFinite(item.sticker_slots)) {
    return Math.max(0, Math.trunc(item.sticker_slots))
  }
  return item.category && ELIGIBLE_CATEGORIES.has(item.category)
    ? WEAPON_STICKER_SLOTS
    : 0
}

/** Remaining legal sticker slots; prefers server `sticker_slots_free`. */
export function stickerSlotsFree(item: StickerSlotInfo): number {
  const allowed = stickerSlotsAllowed(item)
  if (allowed <= 0) {
    return 0
  }
  if (typeof item.sticker_slots_free === 'number' && Number.isFinite(item.sticker_slots_free)) {
    return Math.max(0, Math.min(allowed, Math.trunc(item.sticker_slots_free)))
  }
  return Math.max(0, allowed - (item.stickers?.length ?? 0))
}

/** Clear disabled reason for zero-slot items, or `null` when eligible. */
export function stickerIneligibleReason(
  item: Pick<StickerSlotInfo, 'category' | 'sticker_slots'>,
): string | null {
  if (stickerSlotsAllowed(item) > 0) {
    return null
  }
  return item.category && EXCLUDED_CATEGORIES.has(item.category)
    ? INELIGIBLE_STICKER_REASON
    : 'Only weapon skins can hold stickers'
}

/** Resolves a sticker label from server previews, stack names or the SKU fallback. */
export function resolvedStickerName(
  sku: string,
  previews?: readonly StickerPreview[] | null,
  stackNames?: Record<string, string> | null,
): string {
  const preview = previews?.find((item) => item.sticker_sku === sku)
  if (preview?.name && !isRawItemId(preview.name)) {
    return preview.name
  }
  const stackName = stackNames?.[sku]
  if (stackName && !isRawItemId(stackName)) {
    return stackName
  }
  return skuDisplayName(sku)
}
