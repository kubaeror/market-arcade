import type { PromoView, VaultItemDetail } from '../../api/types'
import { floatView } from '../../lib/floatView'
import {
  effectivePromoAvailableUnits,
  promoAvailabilityLabel,
  promoAvailabilityText,
} from '../../lib/availability'
import { itemDisplayName } from '../../lib/skuDisplay'
import { isItemTradable } from '../../lib/tradability'
import { isBulkPurchasable, vaultOfferPricing } from './vaultCardHelpers'

export function buildVaultDetailHeroView({
  detail,
  promo,
  blocked,
  orderable,
}: {
  detail: VaultItemDetail
  promo: PromoView | null
  blocked: boolean
  orderable: number
}) {
  const soldOut = orderable <= 0
  const displayName = itemDisplayName({ name: detail.name, base_name: detail.base_name, sku: detail.sku })
  const tradable = isItemTradable(detail)
  const activePromo = tradable ? promo : null
  const effectivePromoUnits = activePromo
    ? effectivePromoAvailableUnits({
        promo: activePromo,
        promo_available_units: detail.promo_available_units,
        stock_units: detail.stock_units,
        tradable: detail.tradable,
      })
    : null
  const promoText = promoAvailabilityText(effectivePromoUnits, activePromo?.qty_limit)
  const promoLabel = promoAvailabilityLabel(promoText, detail.sale_cents)
  const promoHasUnits = effectivePromoUnits != null && effectivePromoUnits > 0
  const limited = tradable && !blocked && (detail.intake_state !== 'open' || detail.category_state !== 'open')
  const bulkPurchasable = isBulkPurchasable(detail)
  const offerPricing = vaultOfferPricing(detail)
  const floats = floatView({
    floatless: detail.floatless,
    preview_float_micro: detail.preview_float_micro,
    preview_float_percentile_bps: detail.preview_float_percentile_bps,
    preview_float_tier: detail.preview_float_tier,
    preview_float_badges: detail.preview_float_badges,
  })
  return {
    soldOut,
    displayName,
    tradable,
    activePromo,
    effectivePromoUnits,
    promoText,
    promoLabel,
    promoHasUnits,
    limited,
    bulkPurchasable,
    offerPricing,
    floats,
  }
}

export type VaultDetailHeroView = ReturnType<typeof buildVaultDetailHeroView>
