import { Link } from 'react-router-dom'
import { ShoppingCart } from 'lucide-react'

import { useVaultCart } from '../../context/vaultCart'
import { formatDiscountBps, formatQty, formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  NON_TRADABLE_REASON,
  NOT_TRADABLE_LABEL,
  isItemTradable,
} from '../../lib/tradability'
import { intakeMeta } from '../../lib/vault'
import { Badge, RarityPill } from '../ui/Badge'
import { Button } from '../ui/Button'
import { buttonClasses } from '../ui/buttonClasses'
import { Countdown } from '../ui/Countdown'
import { IconButton } from '../ui/IconButton'
import { ItemImage } from '../ui/ItemImage'
import { RarityBar } from '../ui/RarityBar'
import { useToast } from '../ui/ToastContext'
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
  const orderable = maxOrderableQty(item)
  const soldOut = orderable <= 0
  const discount = item.discount_vs_reference_bps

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
    <article
      className="flex flex-col gap-3 rounded-card border border-line bg-surface p-3 transition-colors hover:border-purple/45 sm:flex-row sm:items-center"
      data-testid="vault-list-row"
      data-sku={item.sku}
    >
      <Link
        to={detailPath}
        className="relative flex h-24 w-full shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line sm:w-36"
        style={{
          background: `radial-gradient(100% 100% at 50% 0%, ${item.rarity_color}26, #211f2a 72%)`,
        }}
      >
        <ItemImage
          image={item.image}
          alt={displayName}
          className="size-full p-2"
          glowColor={item.rarity_color}
        />
        <RarityBar color={item.rarity_color} className="absolute bottom-0" />
        {promo && (
          <span className="num absolute top-1.5 left-1.5 rounded-md bg-lavender px-1.5 py-0.5 text-[10px] font-extrabold text-[#14121b]">
            {formatDiscountBps(promo.discount_bps)}
          </span>
        )}
      </Link>
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-2">
          <Link
            to={detailPath}
            className="text-sm font-semibold text-text hover:text-lavender"
            title={displayName}
          >
            {displayName}
          </Link>
          <RarityPill label={item.rarity_name} color={item.rarity_color} />
          <Badge tone="neutral">{item.category_name}</Badge>
          {!tradable && (
            <Badge tone="neutral" title={NON_TRADABLE_REASON}>
              {NOT_TRADABLE_LABEL}
            </Badge>
          )}
          {item.provenance_eligible && <Badge tone="lavender">Pedigree</Badge>}
        </div>
        <p className="mt-0.5 text-xs text-text3">
          {[variantLineFor(item), `${formatQty(item.stock_units)} in stock`].join(' · ')}
        </p>
        <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] text-text3">
          <span className="num">
            Steam <span className="text-text2">{formatUsd(item.reference_price_cents)}</span>
          </span>
          <span className="num" title={!tradable ? NON_TRADABLE_REASON : undefined}>
            Buyback{' '}
            {item.buyback_available && item.buyback_cents != null ? (
              <span className="text-mint">{formatUsd(item.buyback_cents)}</span>
            ) : (
              <span className="text-loss">Off</span>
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
        </div>
      </div>
      <div className="flex shrink-0 flex-col items-end gap-1 sm:min-w-40">
        <div className="flex items-center gap-1.5">
          <span className="num text-base font-bold text-white">
            {soldOut ? 'Sold out' : formatUsd(item.sale_cents)}
          </span>
          {discount > 0 && <Badge tone="mint">{formatDiscountBps(discount)}</Badge>}
        </div>
        <span className="num text-[10px] text-text3">
          {item.intake_state === 'full'
            ? 'Intake FULL'
            : `Intake ${intakeMeta(item.intake_state).shortLabel}`}
        </span>
        <div className="mt-1 flex items-center gap-1.5">
          <WatchlistButton
            sku={item.sku}
            displayName={displayName}
            watched={watched}
            pending={watchPending}
            onToggle={onToggleWatch}
          />
          {item.stackable ? (
            <>
              <Button
                variant="primary"
                size="sm"
                disabled={soldOut}
                onClick={() => onQuickBuy(item)}
              >
                Buy now
              </Button>
              <IconButton
                label={`Add ${displayName} to VAULT730 cart`}
                tone="default"
                disabled={soldOut}
                className="border border-line bg-raised/70"
                onClick={addToCart}
              >
                <ShoppingCart className="size-4" aria-hidden />
              </IconButton>
            </>
          ) : (
            <Link to={detailPath} className={buttonClasses('primary', 'sm')}>
              Choose instance
            </Link>
          )}
        </div>
      </div>
    </article>
  )
}
