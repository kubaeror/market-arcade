import { ShoppingCart } from 'lucide-react'

import { useVaultCart } from '../../context/vaultCart'
import { formatQty, formatUsd } from '../../lib/format'
import {
  effectivePromoAvailableUnits,
  promoAvailabilityLabel,
  promoAvailabilityText,
} from '../../lib/availability'
import { cardFromVaultItem } from '../../lib/skinCard'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  NON_TRADABLE_REASON,
  NOT_TRADABLE_LABEL,
  isItemTradable,
} from '../../lib/tradability'
import { intakeMeta } from '../../lib/vault'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ButtonLink } from '../ui/ButtonLink'
import { Countdown } from '../ui/Countdown'
import { IconButton } from '../ui/IconButton'
import { useToast } from '../ui/ToastContext'
import { CardActionBar, CardBadgeSet } from '../skins/CardParts'
import { SkinCard } from '../skins/SkinCard'
import { WatchlistButton } from '../market/WatchlistButton'
import type { VaultCardProps } from './VaultCard'
import { maxOrderableQty, variantLineFor } from './vaultCardHelpers'

export function VaultListRow({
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
  const discount = item.discount_vs_reference_bps
  const data = cardFromVaultItem(item)
  const promoBadgeBps = promoAvailable ? promo?.discount_bps : undefined
  const showBadges =
    promoBadgeBps != null ||
    (!promo && discount != null && discount > 0) ||
    item.provenance_eligible

  const addToCart = () => {
    if (soldOut || !item.stackable) {
      return
    }
    cart.addStack({
      sku: item.sku,
      name: displayName,
      image: item.image,
      rarityColor: item.rarity_color,
      variantLine: variantLineFor(item),
      unitPriceCents: item.sale_cents,
      stockLimit: orderable,
      promoId: promo?.id ?? null,
    })
    toast.success(`${displayName} added to your VAULT730 cart.`, 'Added to cart')
  }

  return (
    <SkinCard
      mode="vault"
      layout="list"
      testId="vault-list-row"
      item={data}
      href={detailPath}
      worldTimeMs={worldTimeMs}
      variantLineOverride={variantLineFor(item)}
      variantExtra={`${formatQty(item.stock_units)} in stock`}
      priceText={soldOut ? 'Sold out' : formatUsd(item.sale_cents)}
      showSteamLine
      topBadges={
        !tradable || showBadges ? (
          <CardBadgeSet
            promoBps={promoBadgeBps}
            discountBps={promo ? null : discount}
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
      belowPrice={
        <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-micro text-text3">
          <span className="num">
            Steam <span className="text-text2">{formatUsd(item.reference_price_cents)}</span>
          </span>
          <span className="num" title={!tradable ? NON_TRADABLE_REASON : undefined}>
            Buyback{' '}
            {item.buyback_available && item.buyback_cents != null ? (
              <span className="text-mint">{formatUsd(item.buyback_cents)}</span>
            ) : (
              <span className={tradable ? 'text-loss' : 'text-text3'}>Off</span>
            )}
          </span>
          <span className="num">
            FVM <span className="text-text2">{formatUsd(item.fvm_cents)}</span>
          </span>
          {promo && (
            <Countdown
              targetMs={promo.end_at_ms}
              nowMs={worldTimeMs}
              prefix="promo ends"
              className="text-lavender"
            />
          )}
          <Badge tone="neutral">{item.category_name}</Badge>
          {item.stackable === false && <Badge tone="outline">Instance</Badge>}
        </div>
      }
      meta={
        <>
          <p className="num">
            Intake{' '}
            {item.intake_state === 'full'
              ? 'FULL'
              : intakeMeta(item.intake_state).shortLabel}
          </p>
          {promo && (
            <p
              className={`num mt-0.5 ${promoAvailable ? 'text-lavender' : 'text-warn'}`}
              title={promoLabel ?? undefined}
              aria-label={promoLabel ?? undefined}
            >
              {promoText}
            </p>
          )}
        </>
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
      footer={
        <CardActionBar className="justify-end">
          {item.stackable ? (
            <>
              <Button
                variant="primary"
                size="sm"
                disabled={soldOut}
                className="h-8 text-micro"
                onClick={() => onQuickBuy(item)}
              >
                Buy now
              </Button>
              <IconButton
                label={`Add ${displayName} to VAULT730 cart`}
                tone="default"
                disabled={soldOut}
                size="sm"
                className="size-8 border border-line bg-raised/70"
                onClick={addToCart}
              >
                <ShoppingCart className="size-3.5" aria-hidden />
              </IconButton>
            </>
          ) : (
            <ButtonLink to={detailPath} size="sm" className="h-8 text-micro">
              Choose instance
            </ButtonLink>
          )}
        </CardActionBar>
      }
    />
  )
}
