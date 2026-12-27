import { useState } from 'react'
import { Link } from 'react-router-dom'
import { Plus, ShoppingCart, Timer } from 'lucide-react'

import type { VaultItemSummary } from '../../api/types'
import { useVaultCart } from '../../context/vaultCart'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { cn } from '../../lib/cn'
import { floatView } from '../../lib/floatView'
import { formatQty, formatUsd, humanizeKey } from '../../lib/format'
import {
  effectivePromoAvailableUnits,
  promoAvailabilityLabel,
  promoAvailabilityText,
} from '../../lib/availability'
import { cardFromVaultItem } from '../../lib/skinCard'
import {
  NON_TRADABLE_REASON,
  NOT_TRADABLE_LABEL,
  isItemTradable,
} from '../../lib/tradability'
import { tradeVariantLine } from '../../lib/trade'
import { itemDisplayName } from '../../lib/skuDisplay'
import { intakeMeta } from '../../lib/vault'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ButtonLink } from '../ui/ButtonLink'
import { Countdown } from '../ui/Countdown'
import { IconButton } from '../ui/IconButton'
import { Tooltip } from '../ui/Tooltip'
import { useToast } from '../ui/ToastContext'
import { CardActionBar, CardBadgeSet } from '../skins/CardParts'
import { SkinCard } from '../skins/SkinCard'
import { WatchlistButton } from '../market/WatchlistButton'
import {
  isBulkPurchasable,
  isBulkUnique,
  maxOrderableQty,
  vaultCartLineKind,
  vaultOfferPricing,
  vaultVariantLine,
} from './vaultCardHelpers'
import { VaultQtySlider } from './VaultQtySlider'

export interface VaultCardProps {
  item: VaultItemSummary
  watched: boolean
  watchPending?: boolean
  onToggleWatch: (sku: string, next: boolean) => void
  worldTimeMs: number
  onQuickBuy: (item: VaultItemSummary, qty?: number) => void
}

export function VaultCard({
  item,
  watched,
  watchPending,
  onToggleWatch,
  worldTimeMs,
  onQuickBuy,
}: VaultCardProps) {
  const cart = useVaultCart()
  const toast = useToast()
  const detailPath = `/vault/${encodeURIComponent(item.sku)}`
  const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
  const tradable = isItemTradable(item)
  const promo = tradable ? item.promo : null
  const effectivePromoUnits = promo ? effectivePromoAvailableUnits(item) : null
  const promoText = promoAvailabilityText(effectivePromoUnits, promo?.qty_limit)
  const promoLabel = promoAvailabilityLabel(promoText, item.sale_cents)
  const promoAvailable = effectivePromoUnits != null && effectivePromoUnits > 0
  const orderable = maxOrderableQty(item)
  const soldOut = orderable <= 0
  const offerPricing = vaultOfferPricing(item)
  const bulkPurchasable = isBulkPurchasable(item)
  const bulkUnique = isBulkUnique(item)
  const [selectedQty, setSelectedQty] = useState(1)
  useResetOnChange(orderable, () => {
    setSelectedQty((previous) =>
      Math.min(Math.max(1, previous), Math.max(1, orderable)),
    )
  })
  const qty = Math.min(Math.max(1, selectedQty), Math.max(1, orderable))
  const showQtyControl = bulkPurchasable && orderable > 1
  const intake = intakeMeta(item.intake_state)
  const discount = item.discount_vs_reference_bps
  const data = cardFromVaultItem(item)
  const floats = floatView({
    floatless: item.floatless,
    float_micro: item.preview_float_micro,
    float_percentile_bps: item.preview_float_percentile_bps,
    float_tier: item.preview_float_tier,
    float_badges: item.preview_float_badges,
  })
  const variant = item.stackable
    ? 'Stackable'
    : bulkUnique
      ? vaultVariantLine(item)
      : tradeVariantLine({
          kind: data.kind,
          edition: data.edition,
          wear: data.wear,
          float_micro: floats.float_micro,
          qty: data.qty,
        })

  const addToCart = () => {
    if (soldOut || !bulkPurchasable) {
      return
    }
    cart.addStack({
      sku: item.sku,
      kind: vaultCartLineKind(item),
      name: displayName,
      image: item.image,
      rarityColor: item.rarity_color,
      variantLine: variant,
      unitPriceCents: item.sale_cents,
      stockLimit: orderable,
      promoId: promo?.id ?? null,
      qty,
    })
    toast.success(
      `${displayName} ×${formatQty(qty)} added to your VAULT730 cart · ${formatUsd(item.sale_cents)} each.`,
      'Added to cart',
    )
  }

  const promoProgressBps = promo
    ? promo.qty_limit > 0
      ? Math.min(
          10_000,
          Math.round(
            ((promo.qty_limit - promo.remaining_qty) / promo.qty_limit) * 10_000,
          ),
        )
      : 0
    : 0

  const promoBps = promo && promoAvailable ? (promo.discount_bps ?? 0) : 0
  const effectivePromoBps = promoBps > 0 ? promoBps : undefined
  const effectiveDiscountBps =
    !promo && discount != null && discount > 0 ? discount : undefined
  const showBadges =
    effectivePromoBps != null || effectiveDiscountBps != null || item.provenance_eligible

  return (
    <SkinCard
      mode="vault"
      item={data}
      href={detailPath}
      worldTimeMs={worldTimeMs}
      variantLineOverride={variant}
      variantExtra={item.stackable ? item.category_name : null}
      priceText={soldOut ? 'Sold out' : offerPricing ? offerPricing.rangeLabel : formatUsd(item.sale_cents)}
      showSteamLine={!soldOut}
      topBadges={
        !tradable || showBadges ? (
          <CardBadgeSet
            promoBps={effectivePromoBps}
            discountBps={effectiveDiscountBps}
            provenanceEligible={item.provenance_eligible}
          >
            {!tradable && (
              <Badge tone="neutral" className="px-1.5 py-0 text-micro" title={NON_TRADABLE_REASON}>
                {NOT_TRADABLE_LABEL}
              </Badge>
            )}
          </CardBadgeSet>
        ) : null
      }
      cornerActions={
        <WatchlistButton
          sku={item.sku}
          displayName={displayName}
          watched={watched}
          pending={watchPending}
          onToggle={onToggleWatch}
        />
      }
      meta={
        <>
          <p className="num" title={!tradable ? NON_TRADABLE_REASON : undefined}>
            Buyback{' '}
            {item.buyback_available && item.buyback_cents != null ? (
              <span className="text-mint">{formatUsd(item.buyback_cents)}</span>
            ) : (
              <span className={tradable ? 'text-loss' : 'text-text3'}>Off</span>
            )}
          </p>
          <p className="num mt-0.5">
            Stock <span className="text-text2">{formatQty(item.stock_units)}</span>
          </p>
          {offerPricing && (
            <p className="num mt-0.5 text-text3" data-testid="vault-offer-summary">
              {offerPricing.offerCount} offers
              {offerPricing.depthUnits != null
                ? ` · ${formatQty(offerPricing.depthUnits)} units`
                : ''}
            </p>
          )}
          <p
            className={cn(
              'mt-0.5 inline-flex items-center gap-1',
              item.intake_state === 'full'
                ? 'text-loss'
                : item.intake_state === 'limited'
                  ? 'text-warn'
                  : item.intake_state === 'reopening'
                    ? 'text-info'
                    : 'text-profit',
            )}
            title={intake.description}
          >
            Intake {intake.shortLabel}
          </p>
        </>
      }
      footer={
        bulkPurchasable ? (
          <CardActionBar>
            <Button
              variant="primary"
              size="sm"
              fullWidth
              disabled={soldOut}
              onClick={() => onQuickBuy(item, qty)}
              className="h-8 min-w-0 flex-1 px-2.5 text-micro"
            >
              {soldOut ? 'Sold out' : `Buy now · ${formatUsd(item.sale_cents * qty)}`}
            </Button>
            <Tooltip content={`Add ${formatQty(qty)} to VAULT730 cart`}>
              <IconButton
                label={`Add ${displayName} ×${formatQty(qty)} to VAULT730 cart`}
                tone="default"
                disabled={soldOut}
                size="sm"
                className="size-8 border border-line bg-raised/70"
                onClick={addToCart}
              >
                <ShoppingCart className="size-3.5" aria-hidden />
              </IconButton>
            </Tooltip>
          </CardActionBar>
        ) : (
          <CardActionBar>
            <ButtonLink
              to={detailPath}
              size="sm"
              className="h-8 min-w-0 flex-1 px-2.5 text-micro"
              aria-label={`${soldOut ? 'Sold out' : 'Choose instance'} — ${displayName}`}
            >
              {soldOut ? 'Sold out' : 'Choose instance'}
            </ButtonLink>
            <Link
              to={detailPath}
              className="inline-flex size-8 shrink-0 items-center justify-center rounded-control border border-line bg-raised/70 text-text2 transition-colors hover:border-purple/45 hover:text-lavender"
              aria-label={`Details for ${displayName}`}
            >
              <Plus className="size-3.5" aria-hidden />
            </Link>
          </CardActionBar>
        )
      }
    >
      {showQtyControl && (
        <VaultQtySlider
          value={qty}
          max={orderable}
          onChange={setSelectedQty}
          label={displayName}
          disabled={soldOut}
        />
      )}
      {promo && (
        <div className="mt-2 rounded-control border border-purple/30 bg-purple/[0.08] px-2 py-1.5">
          <div className="flex items-center justify-between gap-2 text-micro">
            <span className="inline-flex items-center gap-1 font-semibold text-lavender">
              <Timer className="size-3" aria-hidden /> Flash deal
            </span>
            <Countdown
              targetMs={promo.end_at_ms}
              nowMs={worldTimeMs}
              prefix="ends"
              className="text-lavender"
            />
          </div>
          <div
            className="mt-1 h-1 overflow-hidden rounded-full bg-white/10"
            role="progressbar"
            aria-label="Promo allocation progress (raw counters)"
            aria-valuemin={0}
            aria-valuemax={Math.max(0, promo.qty_limit)}
            aria-valuenow={Math.max(0, Math.min(promo.qty_limit, promo.qty_sold))}
            title={`Promo allocation progress: ${promo.qty_sold} of ${promo.qty_limit} sold (${
              effectivePromoUnits != null ? `${effectivePromoUnits} currently purchasable` : 'no effective units'
            })`}
          >
            <div
              className="gradient-primary h-full rounded-full"
              style={{ width: `${promoProgressBps / 100}%` }}
            />
          </div>
          <p
            className={cn(
              'num mt-1 text-micro',
              effectivePromoUnits != null && effectivePromoUnits > 0 ? 'text-text3' : 'text-warn',
            )}
            title={promoLabel ?? undefined}
            aria-label={promoLabel ?? undefined}
          >
            {promoText}
          </p>
        </div>
      )}
      {!item.buyback_available && !soldOut && (
        tradable ? (
          <Badge tone="loss" className="mt-2 self-start text-micro">
            Vault not buying ({humanizeKey(item.intake_state)})
          </Badge>
        ) : (
          <Badge tone="neutral" className="mt-2 self-start text-micro" title={NON_TRADABLE_REASON}>
            Not tradable · buyback off
          </Badge>
        )
      )}
      {item.promo_purchase && (
        <span className="sr-only">Promo purchase · capped Vault buyback guard applies</span>
      )}
    </SkinCard>
  )
}
