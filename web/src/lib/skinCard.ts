/** Shared SkinCard presentation adapters (server values only, no pricing math). */

import type {
  InventoryItem,
  MarketItemSummary,
  StickerPreview,
  VaultItemSummary,
} from '../api/types'
import { itemDisplayName } from './skuDisplay'
import type { TradeCardData } from './trade'

export interface SkinCardData {
  kind: string
  instance_id: string | null
  sku: string
  qty: number
  name: string
  base_name?: string
  image: string
  rarity?: string
  rarity_color: string
  rarity_name?: string
  category?: string
  category_name?: string
  collection_name?: string | null
  wear: string | null
  wear_name?: string | null
  edition: string | null
  float_micro: number | null
  /** Floatless unique SKU: suppress float numbers, range labels and badges. */
  floatless?: boolean
  float_percentile_bps?: number | null
  float_tier?: string | null
  float_badges?: string[]
  pattern_tier?: string | null
  pattern_label?: string | null
  pattern_seed?: number | null
  stickers: StickerPreview[]
  sticker_count: number
  price_cents: number
  fvm_cents?: number | null
  reference_price_cents?: number | null
  discount_vs_reference_bps?: number
  below_steam?: boolean
  unlock_at_ms?: number | null
  locked?: boolean
  lock_scope?: string | null
  locked_market?: boolean | null
  locked_non_market?: boolean | null
  lock_kind?: string | null
  status?: string
  promo_purchase?: boolean
}

export function asSkinCardData(item: TradeCardData): SkinCardData {
  return {
    ...item,
    name: itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku }),
    stickers: item.stickers ?? [],
    sticker_count: item.sticker_count ?? (item.stickers?.length ?? 0),
    promo_purchase: false,
  }
}

export function cardFromMarketItem(item: MarketItemSummary): SkinCardData {
  const hasAsk = item.best_ask_cents != null
  const price = item.best_ask_cents ?? item.reference_price_cents
  const discount = item.discount_vs_reference_bps ?? 0
  return {
    kind: item.kind,
    instance_id: null,
    sku: item.sku,
    qty: 1,
    name: itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku }),
    base_name: item.base_name,
    image: item.image,
    rarity: item.rarity,
    rarity_color: item.rarity_color,
    rarity_name: item.rarity_name,
    category: item.category,
    category_name: item.category_name,
    collection_name: item.collection_name,
    wear: item.preview_wear ?? item.wear,
    wear_name: item.wear_name,
    edition: item.preview_edition ?? item.edition,
    float_micro: item.preview_float_micro ?? null,
    floatless: item.floatless,
    float_percentile_bps: item.preview_float_percentile_bps ?? null,
    float_tier: item.preview_float_tier ?? null,
    float_badges: item.preview_float_badges ?? [],
    pattern_tier: null,
    pattern_label: null,
    pattern_seed: null,
    stickers: item.preview_stickers ?? [],
    sticker_count: item.preview_stickers?.length ?? 0,
    price_cents: price,
    fvm_cents: item.fvm_cents,
    reference_price_cents: item.reference_price_cents,
    discount_vs_reference_bps: item.discount_vs_reference_bps ?? undefined,
    below_steam: Boolean(hasAsk && discount > 0 && price < item.reference_price_cents),
    locked: false,
    lock_scope: 'both',
    locked_market: false,
    locked_non_market: false,
    lock_kind: null,
    promo_purchase: false,
  }
}

export function cardFromVaultItem(item: VaultItemSummary): SkinCardData {
  const discount = item.discount_vs_reference_bps
  const soldOut = item.stock_units <= 0
  return {
    kind: item.kind,
    instance_id: null,
    sku: item.sku,
    qty: 1,
    name: itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku }),
    base_name: item.base_name,
    image: item.image,
    rarity: item.rarity,
    rarity_color: item.rarity_color,
    rarity_name: item.rarity_name,
    category: item.category,
    category_name: item.category_name,
    collection_name: item.collection_name,
    wear: item.preview_wear ?? item.wear,
    wear_name: item.wear_name,
    edition: item.preview_edition ?? item.edition,
    float_micro: item.preview_float_micro ?? null,
    floatless: item.floatless,
    float_percentile_bps: item.preview_float_percentile_bps ?? null,
    float_tier: item.preview_float_tier ?? null,
    float_badges: item.preview_float_badges ?? [],
    pattern_tier: null,
    pattern_label: null,
    pattern_seed: null,
    stickers: item.preview_stickers ?? [],
    sticker_count: item.preview_stickers?.length ?? 0,
    price_cents: item.sale_cents,
    fvm_cents: item.fvm_cents,
    reference_price_cents: item.reference_price_cents,
    discount_vs_reference_bps: discount,
    below_steam: Boolean(!soldOut && discount > 0 && item.sale_cents < item.reference_price_cents),
    locked: false,
    lock_scope: 'both',
    locked_market: false,
    locked_non_market: false,
    lock_kind: null,
    promo_purchase: item.promo_purchase ?? Boolean(item.promo),
  }
}

export function cardFromInventoryEntry(
  item: InventoryItem,
  options: { qty?: number; priceCents?: number; valueCents?: number } = {},
): SkinCardData {
  const stickers: StickerPreview[] =
    item.sticker_previews ??
    (item.stickers ?? []).map((sticker) => ({
      slot: sticker.slot,
      sticker_sku: sticker.sticker_sku,
      name: itemDisplayName({ sku: sticker.sticker_sku }),
      image: '',
      value_cents: 0,
    }))
  return {
    kind: item.kind,
    instance_id: item.instance_id,
    sku: item.sku,
    qty: options.qty ?? item.qty,
    name: itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku }),
    base_name: item.base_name,
    image: item.image,
    rarity: item.rarity,
    rarity_color: item.rarity_color,
    rarity_name: item.rarity_name,
    category: item.category,
    category_name: item.category_name,
    collection_name: item.collection_name,
    wear: item.wear,
    wear_name: item.wear_name,
    edition: item.edition,
    float_micro: item.float_micro,
    floatless: item.floatless,
    float_percentile_bps: item.float_percentile_bps ?? null,
    float_tier: item.float_tier ?? null,
    float_badges: item.float_badges ?? [],
    pattern_tier: item.pattern_tier,
    pattern_label: item.pattern_label,
    pattern_seed: null,
    stickers,
    sticker_count: stickers.length,
    price_cents: options.priceCents ?? item.unit_value_cents,
    fvm_cents: item.unit_value_cents,
    below_steam: false,
    unlock_at_ms: item.unlock_at_ms,
    locked: item.locked,
    lock_scope: item.lock_scope,
    locked_market: item.locked_market,
    locked_non_market: item.locked_non_market,
    lock_kind: item.lock_kind,
    status: item.status,
    promo_purchase: item.promo_purchase,
  }
}
