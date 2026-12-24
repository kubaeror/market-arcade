import type { ReactNode } from 'react'
import { Flame, ShieldCheck } from 'lucide-react'

import { cn } from '../../lib/cn'
import { formatDiscountBps, formatPercentBps, formatUsd } from '../../lib/format'

/** Shared discount badge (mint) for Market/Vault/deal cards. */
export function DiscountBadge({
  bps,
  label,
  tone = 'mint',
  icon,
  className,
}: {
  bps: number
  label?: string
  tone?: 'mint' | 'lavender' | 'warn'
  icon?: ReactNode
  className?: string
}) {
  const tones = {
    mint: 'bg-mint text-on-mint',
    lavender: 'bg-lavender text-on-accent',
    warn: 'bg-warn text-on-mint',
  } as const
  return (
    <span
      className={cn(
        'num inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-micro leading-none font-extrabold shadow-sm',
        tones[tone],
        className,
      )}
    >
      {icon}
      {label ?? formatDiscountBps(bps)}
    </span>
  )
}

/** Shared Vault promo/flash-deal badge (lavender + flame). */
export function PromoBadge({
  bps,
  label,
  className,
}: {
  bps: number
  label?: string
  className?: string
}) {
  return (
    <DiscountBadge
      bps={bps}
      tone="lavender"
      label={label}
      icon={<Flame className="size-3" aria-hidden />}
      className={className}
    />
  )
}

/** Shared Pedigree provenance badge. */
export function PedigreeBadge({
  withIcon = false,
  className,
}: {
  withIcon?: boolean
  className?: string
}) {
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1 rounded-md border border-lavender-dim/30 bg-canvas/70 px-1.5 py-0.5 text-micro leading-4 font-semibold text-lavender-dim backdrop-blur',
        className,
      )}
    >
      {withIcon && <ShieldCheck className="size-2.5" aria-hidden />}
      Pedigree
    </span>
  )
}

export interface CardBadgeSetProps {
  /** Vault-style promo/flash discount. Takes precedence over plain discount. */
  promoBps?: number | null
  /** Generic discount vs Steam reference. */
  discountBps?: number | null
  provenanceEligible?: boolean
  pedigreeIcon?: boolean
  /** Extra top badges (lock/demand/etc). */
  children?: ReactNode
}

/**
 * Single source for card top badges: promo/discount + Pedigree + extra, in
 * that order so every storefront card stacks the same badge set.
 */
export function CardBadgeSet({
  promoBps,
  discountBps,
  provenanceEligible = false,
  pedigreeIcon = false,
  children,
}: CardBadgeSetProps) {
  const hasPromo = promoBps != null && promoBps > 0
  const hasDiscount = discountBps != null && discountBps > 0
  if (!hasPromo && !hasDiscount && !provenanceEligible && !children) {
    return null
  }
  return (
    <>
      {hasPromo ? (
        <PromoBadge bps={promoBps!} />
      ) : hasDiscount ? (
        <DiscountBadge bps={discountBps!} />
      ) : null}
      {provenanceEligible && <PedigreeBadge withIcon={pedigreeIcon} />}
      {children}
    </>
  )
}

export interface PriceBlockProps {
  price: ReactNode
  priceSuffix?: ReactNode
  priceCaption?: ReactNode
  /** Explicit below-Steam / over-Steam states from the card adapter. */
  below?: boolean
  above?: boolean
  referenceDiffers?: boolean
  discountBps?: number
  referencePriceCents?: number | null
  showSteamLine?: boolean
  belowPrice?: ReactNode
  meta?: ReactNode
  className?: string
}

/**
 * Shared card price area: bold price, optional caption/below-price slot, and
 * the Below Steam / over-Steam line with the Steam reference price.
 */
export function PriceBlock({
  price,
  priceSuffix,
  priceCaption,
  below = false,
  above: aboveProp,
  referenceDiffers: referenceDiffersProp,
  discountBps = 0,
  referencePriceCents,
  showSteamLine = true,
  belowPrice,
  meta,
  className,
}: PriceBlockProps) {
  const referenceDiffers =
    referenceDiffersProp ?? (referencePriceCents != null && referencePriceCents !== undefined)
  const above = aboveProp ?? (referenceDiffers && !below && discountBps < 0)
  return (
    <div className={cn('mt-1.5 flex items-end justify-between gap-1', className)}>
      <div className="min-w-0">
        <p className="num text-price leading-none font-bold tracking-tight text-white">
          {price} {priceSuffix}
        </p>
        {priceCaption && (
          <p className="mt-1 text-micro leading-none text-text3">{priceCaption}</p>
        )}
        {belowPrice}
        {showSteamLine && (
          <div className="mt-1 flex min-h-[14px] flex-wrap items-center gap-1">
            {below ? (
              <span className="num text-micro leading-none font-semibold text-mint">
                Below Steam
                {discountBps > 0
                  ? ` · -${formatPercentBps(discountBps, { signed: false, decimals: 1 })}`
                  : ''}
              </span>
            ) : above ? (
              <span className="num text-micro leading-none font-semibold text-text2">
                +{formatPercentBps(Math.abs(discountBps), { signed: false, decimals: 1 })} over
                Steam
              </span>
            ) : null}
            {referenceDiffers && referencePriceCents != null && (
              <span
                className={cn(
                  'num text-micro leading-none text-text3',
                  below && 'line-through decoration-text3/60',
                )}
              >
                Steam {formatUsd(referencePriceCents)}
              </span>
            )}
          </div>
        )}
      </div>
      {meta && <div className="shrink-0 text-right text-micro leading-tight text-text3">{meta}</div>}
    </div>
  )
}

/** Shared action row used in SkinCard footers and list rows. */
export function CardActionBar({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return <div className={cn('flex items-center gap-1.5', className)}>{children}</div>
}
