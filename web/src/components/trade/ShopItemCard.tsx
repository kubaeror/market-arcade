import { Timer } from 'lucide-react'

import type { ShopCatalogItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { floatView } from '../../lib/floatView'
import { formatFloatMicro, formatQty, formatUsd } from '../../lib/format'
import {
  cardFromShopItem,
  shopItemBulkPurchasable,
  shopPromoDiscountBps,
  shopPromoEndsAtMs,
  shopPromoEffectiveUnits,
  shopPromoLabel,
  shopPromoText,
  shopVariantLine,
  type ShopInstancePick,
} from '../../lib/shop'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Countdown } from '../ui/Countdown'
import { QuantityStepper } from '../ui/QuantityControls'
import { CardBadgeSet } from '../skins/CardParts'
import { SkinCard } from '../skins/SkinCard'

export interface ShopItemCardProps {
  item: ShopCatalogItem
  selected: boolean
  selectedQty?: number
  selectedInstance?: ShopInstancePick
  worldTimeMs: number
  onToggle: () => void
  onQtyChange?: (qty: number) => void
  maxQty?: number
  favorite?: boolean
  onToggleFavorite?: () => void
  onInspect?: () => void
  issue?: string | null
}

/** CS.MONEY-style VAULT730 Shop card built on the shared SkinCard. */
export function ShopItemCard({
  item,
  selected,
  selectedQty = 0,
  selectedInstance,
  worldTimeMs,
  onToggle,
  onQtyChange,
  maxQty,
  favorite = false,
  onToggleFavorite,
  onInspect,
  issue,
}: ShopItemCardProps) {
  const displayName = itemDisplayName({
    name: item.name,
    base_name: item.base_name,
    sku: item.sku,
  })
  const baseData = { ...cardFromShopItem(item), ...(selected ? { locked: false } : {}) }
  const effectivePrice = selectedInstance?.sale_cents ?? item.sale_cents
  const selectedFloats = selectedInstance
    ? floatView({
        floatless: selectedInstance.floatless,
        float_micro: selectedInstance.float_micro,
      })
    : null
  const data = selectedInstance
    ? {
        ...baseData,
        price_cents: effectivePrice,
        float_micro: selectedFloats?.float_micro ?? null,
        floatless: selectedFloats?.floatless ?? false,
        wear: selectedInstance.wear ?? baseData.wear,
        pattern_label: selectedInstance.pattern_label,
        pattern_tier: selectedInstance.pattern_tier ?? null,
      }
    : baseData
  const promoDiscount = shopPromoDiscountBps(item)
  const promoEndsAt = shopPromoEndsAtMs(item)
  const effectivePromoUnits = shopPromoEffectiveUnits(item)
  const promoText = shopPromoText(item)
  const promoLabel = shopPromoLabel(item)
  const promoAvailable = effectivePromoUnits != null && effectivePromoUnits > 0
  const soldOut = !item.in_stock || item.effective_available_units <= 0
  const bulkPurchasable = shopItemBulkPurchasable(item)
  const variant = bulkPurchasable
    ? shopVariantLine(item)
    : selectedInstance
      ? [
          selectedInstance.wear ? selectedInstance.wear.toUpperCase() : null,
          selectedFloats?.float_micro != null
            ? formatFloatMicro(selectedFloats.float_micro)
            : null,
        ]
          .filter(Boolean)
          .join(' / ') || shopVariantLine(item)
      : shopVariantLine(item)
  const promoBps = promoDiscount != null && promoDiscount > 0 ? promoDiscount : undefined
  const discountBps =
    !item.promo && item.discount_vs_reference_bps > 0
      ? item.discount_vs_reference_bps
      : undefined
  const disabled = soldOut && !selected
  const stepperMax = Math.max(0, maxQty ?? item.effective_available_units)
  const clampedSelectedQty =
    stepperMax > 0 ? Math.max(1, Math.min(stepperMax, selectedQty || 1)) : 0
  const selectedInstanceLine = selectedInstance
    ? [
        selectedInstance.wear ? selectedInstance.wear.toUpperCase() : null,
        selectedFloats?.float_micro != null
          ? formatFloatMicro(selectedFloats.float_micro)
          : null,
      ]
        .filter(Boolean)
        .join(' · ')
    : ''

  const card = (
    <SkinCard
      mode="trade"
      dataMode="shop"
      item={data}
      testId="shop-item-card"
      selected={selected}
      disabled={disabled}
      worldTimeMs={worldTimeMs}
      onToggle={bulkPurchasable ? onToggle : undefined}
      lockLabelOverride={null}
      variantLineOverride={variant}
      variantExtra={bulkPurchasable ? item.category_name : null}
      priceText={soldOut ? 'Sold out' : formatUsd(effectivePrice)}
      priceCaption={
        item.promo && item.promo_savings_cents > 0 && !soldOut
          ? `Normal ${formatUsd(item.normal_sale_cents)} · save ${formatUsd(item.promo_savings_cents)} each`
          : undefined
      }
      showSteamLine={!soldOut}
      topBadges={
        promoBps != null || discountBps != null || soldOut ? (
          <CardBadgeSet promoBps={promoBps} discountBps={discountBps}>
            {soldOut && (
              <Badge tone="neutral" className="px-1.5 py-0 text-micro">
                Sold out
              </Badge>
            )}
          </CardBadgeSet>
        ) : null
      }
      favorite={favorite}
      onToggleFavorite={onToggleFavorite}
      onInspect={onInspect}
      onKeyDown={(event) => {
        if (event.key === 'i' || event.key === 'I') {
          event.preventDefault()
          onInspect?.()
        } else if (event.key === 'Enter' && event.target === event.currentTarget) {
          event.preventDefault()
          onInspect?.()
        }
      }}
      tabIndex={0}
      footer={
        bulkPurchasable ? undefined : (
          <button
            type="button"
            disabled={disabled}
            onClick={onToggle}
            className={cn(
              'inline-flex h-8 w-full items-center justify-center rounded-control border px-2.5 text-micro font-medium transition-colors',
              disabled
                ? 'cursor-not-allowed border-line bg-bg/40 text-text3'
                : selected
                  ? 'border-purple/45 bg-purple/20 text-lavender hover:border-lavender'
                  : 'border-line bg-raised/70 text-text2 hover:border-lavender-dim/55 hover:text-text',
            )}
            aria-label={
              soldOut && !selected
                ? `Sold out — ${displayName}`
                : `${selected ? 'Change' : 'Choose'} instance — ${displayName}`
            }
          >
            {soldOut && !selected ? 'Sold out' : selected ? 'Change instance' : 'Choose instance'}
          </button>
        )
      }
    >
      {!bulkPurchasable && (
        <div
          className="mt-2 rounded-control border border-line bg-bg/50 px-2 py-1.5 text-micro"
          data-testid="shop-instance-selection"
        >
          {selectedInstance ? (
            <>
              <p className="num text-text2">
                Instance {selectedInstanceLine || selectedInstance.instance_id}
              </p>
              {selectedInstance.pattern_label && (
                <p className="mt-0.5 text-text3">{selectedInstance.pattern_label}</p>
              )}
              <p className="num mt-0.5 text-lavender">
                {formatUsd(selectedInstance.sale_cents)} selected
              </p>
            </>
          ) : (
            <p className="text-text3">
              {soldOut ? 'No house instance available' : 'Choose a concrete house instance'}
            </p>
          )}
        </div>
      )}

      {item.promo && promoText && (
        <div
          className="mt-2 rounded-control border border-purple/30 bg-purple/[0.08] px-2 py-1.5"
          data-testid="shop-promo-block"
        >
          <div className="flex items-center justify-between gap-2 text-micro">
            <span className="inline-flex items-center gap-1 font-semibold text-lavender">
              <Timer className="size-3" aria-hidden /> Flash deal
            </span>
            {promoEndsAt != null && (
              <span data-testid="shop-promo-countdown">
                <Countdown
                  targetMs={promoEndsAt}
                  nowMs={worldTimeMs}
                  prefix="ends"
                  className="text-lavender"
                />
              </span>
            )}
          </div>
          <p
            className={cn(
              'num mt-1 text-micro',
              promoAvailable ? 'text-text2' : 'text-warn',
            )}
            title={promoLabel ?? undefined}
            aria-label={promoLabel ?? undefined}
            data-testid="shop-promo-availability"
          >
            {promoText}
          </p>
        </div>
      )}

      {!item.promo && !soldOut && (
        <p className="num mt-1.5 text-micro text-text3" data-testid="shop-stock">
          Stock {formatQty(item.purchasable_stock_units)}
        </p>
      )}

      {issue && (
        <p
          className="mt-1.5 text-micro leading-snug font-semibold text-loss"
          role="status"
          data-testid="shop-card-issue"
        >
          {issue}
        </p>
      )}

      {bulkPurchasable && selected && onQtyChange && stepperMax > 0 && (
        <div className="mt-2 border-t border-line/70 pt-1.5">
          <p className="num mb-1 text-micro text-text3" data-testid="shop-selected-qty">
            Selected {clampedSelectedQty} of {stepperMax}
          </p>
          <QuantityStepper
            value={clampedSelectedQty}
            min={1}
            max={stepperMax}
            onChange={onQtyChange}
            label={`${displayName} quantity`}
            showSlider={false}
            quickMax={false}
            className="[&_button]:size-6 [&_button]:rounded-md [&_input]:h-6 [&_input]:w-9 [&_input]:text-body-lg"
          />
        </div>
      )}
    </SkinCard>
  )

  return card
}
