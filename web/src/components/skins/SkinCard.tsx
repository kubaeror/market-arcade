import type { KeyboardEvent, ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { Check, Lock, Maximize2, Star } from 'lucide-react'

import type { StickerPreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatUsd, formatWorldTime } from '../../lib/format'
import type { SkinCardData } from '../../lib/skinCard'
import { itemDisplayName } from '../../lib/skuDisplay'
import { formatTradeLockRemaining, tradeVariantLine } from '../../lib/trade'
import { FloatBadges } from '../ui/FloatBadges'
import { ItemImage } from '../ui/ItemImage'
import { patternTierLabel } from '../../lib/enumLabels'

export type SkinCardMode = 'trade' | 'market' | 'vault' | 'inventory'

export interface SkinCardProps {
  mode: SkinCardMode
  item: SkinCardData
  layout?: 'grid' | 'list'
  dataMode?: string
  selected?: boolean
  disabled?: boolean
  worldTimeMs?: number
  onToggle?: () => void
  href?: string
  openLabel?: string
  onOpen?: () => void
  checkbox?: boolean
  bulkMode?: boolean
  leadingControl?: ReactNode
  imageTopRight?: ReactNode
  lockLabelOverride?: string | null
  statusLabel?: string | null
  promoBadge?: ReactNode
  topBadges?: ReactNode
  cornerActions?: ReactNode
  onInspect?: () => void
  onInspectLabel?: string
  favorite?: boolean
  onToggleFavorite?: () => void
  footer?: ReactNode
  belowPrice?: ReactNode
  priceText?: string
  priceCaption?: string
  priceSuffix?: ReactNode
  meta?: ReactNode
  variantLineOverride?: string
  variantExtra?: string | null
  showSteamLine?: boolean
  cardClassName?: string
  testId?: string
  onKeyDown?: (event: KeyboardEvent<HTMLElement>) => void
  tabIndex?: number
  children?: ReactNode
}

const MODE_TEST_IDS: Record<SkinCardMode, string> = {
  trade: 'trade-item-card',
  market: 'market-card',
  vault: 'vault-card',
  inventory: 'inventory-tile',
}

function StickerRow({ stickers }: { stickers: StickerPreview[] }) {
  if (stickers.length === 0) {
    return null
  }
  const visible = stickers.slice(0, 5)
  return (
    <div className="flex min-w-0 items-center gap-1">
      {visible.map((sticker) => (
        <span
          key={`${sticker.slot}:${sticker.sticker_sku}`}
          title={itemDisplayName({ name: sticker.name, sku: sticker.sticker_sku })}
          className="flex size-[22px] shrink-0 items-center justify-center rounded-[5px] border border-line bg-canvas/70 p-0.5"
        >
          {sticker.image ? (
            <img
              src={`/images/${encodeURIComponent(sticker.image)}`}
              alt=""
              loading="lazy"
              decoding="async"
              className="max-h-full max-w-full object-contain"
            />
          ) : (
            <span className="text-[9px] font-bold text-text3" aria-hidden>
              S
            </span>
          )}
        </span>
      ))}
      {stickers.length > visible.length && (
        <span className="num text-[10px] text-text3">+{stickers.length - visible.length}</span>
      )}
    </div>
  )
}

/**
 * Shared CS.MONEY-style skin card used by Trade, Market, VAULT730 and
 * Inventory. One visual contract everywhere: `#282633` surface, 9px radius,
 * 8px padding, lavender hover border, 4:3 image, 2-line name, compact variant
 * line (`ST / FN / 0.0673` or `×N`), bold price and Below Steam badge.
 */
export function SkinCard({
  mode,
  item,
  layout = 'grid',
  dataMode,
  selected = false,
  disabled = false,
  worldTimeMs = 0,
  onToggle,
  href,
  openLabel,
  onOpen,
  checkbox = false,
  bulkMode = false,
  leadingControl,
  imageTopRight,
  lockLabelOverride,
  statusLabel,
  promoBadge,
  topBadges,
  cornerActions,
  onInspect,
  onInspectLabel,
  favorite = false,
  onToggleFavorite,
  footer,
  belowPrice,
  priceText,
  priceCaption,
  priceSuffix,
  meta,
  variantLineOverride,
  variantExtra,
  showSteamLine = mode !== 'inventory',
  cardClassName,
  testId,
  onKeyDown,
  tabIndex,
  children,
}: SkinCardProps) {
  const remainingLock =
    item.unlock_at_ms != null && worldTimeMs > 0
      ? formatTradeLockRemaining(item.unlock_at_ms, worldTimeMs)
      : ''
  const autoLockLabel =
    remainingLock ||
    (item.locked ? 'Locked' : item.status === 'listed' ? 'Listed' : '')
  const lockLabel = lockLabelOverride !== undefined ? lockLabelOverride : autoLockLabel
  const listedStatus =
    item.status === 'listed' || Boolean(lockLabel?.toLowerCase().includes('listed'))
  const lockAriaLabel = lockLabel
    ? listedStatus
      ? 'Listed in open order'
      : mode === 'trade' && item.locked
        ? item.unlock_at_ms != null && item.unlock_at_ms > worldTimeMs
          ? `Trade locked until ${formatWorldTime(item.unlock_at_ms)}`
          : 'Trade locked'
        : `Status: ${lockLabel}`
    : undefined
  const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
  const variant =
    variantLineOverride ??
    tradeVariantLine({
      kind: item.kind,
      edition: item.edition,
      wear: item.wear,
      float_micro: item.float_micro,
      qty: item.qty,
    })
  const discount = item.discount_vs_reference_bps ?? 0
  const below = Boolean(
    item.below_steam &&
      item.reference_price_cents != null &&
      item.price_cents < item.reference_price_cents,
  )
  const referenceDiffers =
    item.reference_price_cents != null && item.reference_price_cents !== item.price_cents
  const above =
    referenceDiffers && !below && (item.reference_price_cents ?? 0) < item.price_cents
  const price = priceText ?? formatUsd(item.price_cents)
  const accessibleAction = selected ? 'Remove' : 'Add'
  const isDisabled = disabled || Boolean(item.locked) || item.status === 'listed'

  const topRow = (
    <div className="flex min-h-[22px] items-center justify-between gap-1">
      <div className="flex min-w-0 items-center gap-1">
        {leadingControl && <span className="size-4 shrink-0" aria-hidden />}
        {(checkbox || bulkMode) && (
          <span
            aria-hidden
            data-testid={mode === 'trade' ? 'trade-card-checkbox' : 'skin-card-checkbox'}
            className={cn(
              'flex size-3.5 shrink-0 items-center justify-center rounded border',
              selected
                ? 'border-purple-strong bg-purple-strong text-white'
                : 'border-line-strong bg-bg/70',
            )}
          >
            {selected && <Check className="size-2.5" strokeWidth={3} />}
          </span>
        )}
        <StickerRow stickers={item.stickers} />
      </div>
      <div className="ml-auto flex shrink-0 items-center gap-1">
        {lockLabel && (
          <span
            className="inline-flex items-center gap-1 rounded-md border border-line bg-canvas/80 px-1.5 py-0.5 text-[10px] leading-none font-semibold text-text2"
            aria-label={lockAriaLabel}
          >
            <Lock className="size-2.5" aria-hidden /> {lockLabel}
          </span>
        )}
        {selected && (
          <span
            className="flex size-4 items-center justify-center rounded-full bg-purple-strong text-white"
            aria-hidden
          >
            <Check className="size-2.5" strokeWidth={3} />
          </span>
        )}
      </div>
    </div>
  )

  const imageBox = (
    <div
      className={cn(
        'relative isolate flex aspect-[4/3] w-full items-center justify-center overflow-hidden rounded-[6px]',
        layout === 'grid' && 'mt-1',
      )}
      style={{
        background: `radial-gradient(90% 80% at 50% 35%, ${item.rarity_color}24, rgba(28,26,36,0.7) 75%)`,
      }}
    >
      {(promoBadge || topBadges) && (
        <span
          data-testid="skin-card-badges"
          className="pointer-events-none absolute inset-x-1.5 top-1.5 z-20 flex flex-col items-start gap-1"
        >
          {promoBadge}
          {topBadges}
        </span>
      )}
      {imageTopRight && (
        <span
          data-testid="skin-card-top-right"
          className="pointer-events-none absolute top-1.5 right-1.5 z-20"
        >
          {imageTopRight}
        </span>
      )}
      <ItemImage
        image={item.image}
        alt={displayName}
        className="size-full p-1.5"
        imgClassName="group-hover:scale-[1.06]"
        glowColor={item.rarity_color}
      />
    </div>
  )

  const infoBlock = (
    <div className={cn('min-w-0', layout === 'grid' ? 'mt-1.5' : 'mt-1')}>
      <p
        className="line-clamp-2 min-h-[2.1em] text-[13px] leading-[1.08] font-semibold text-white"
        title={displayName}
      >
        {displayName}
      </p>
      <p className="num mt-1 truncate text-[10px] font-medium tracking-wide text-text3 uppercase">
        {variant}
        {variantExtra ? ` · ${variantExtra}` : ''}
        {item.pattern_tier ? ` · ${patternTierLabel(item.pattern_tier) ?? item.pattern_tier}` : ''}
      </p>
      <FloatBadges
        badges={item.float_badges}
        tier={item.float_tier}
        testId="skin-card-float-badges"
        className="mt-1"
      />
      {statusLabel && (
        <p className="mt-0.5 text-[10px] text-warn capitalize">{statusLabel}</p>
      )}
    </div>
  )

  const priceRow = (
    <div className="mt-1.5 flex items-end justify-between gap-1">
      <div className="min-w-0">
        <p className="num text-[16px] leading-none font-bold tracking-tight text-white">
          {price} {priceSuffix}
        </p>
        {priceCaption && (
          <p className="mt-1 text-[10px] leading-none text-text3">{priceCaption}</p>
        )}
        {belowPrice}
        {showSteamLine && (
          <div className="mt-1 flex min-h-[14px] flex-wrap items-center gap-1">
            {below ? (
              <span className="num text-[10px] leading-none font-semibold text-mint">
                Below Steam
                {discount > 0
                  ? ` · -${formatPercentBps(discount, { signed: false, decimals: 1 })}`
                  : ''}
              </span>
            ) : above ? (
              <span className="num text-[10px] leading-none font-semibold text-text2">
                +{formatPercentBps(Math.abs(discount), { signed: false, decimals: 1 })} over
                Steam
              </span>
            ) : null}
            {referenceDiffers && (
              <span
                className={cn(
                  'num text-[10px] leading-none text-text3',
                  below && 'line-through decoration-text3/60',
                )}
              >
                Steam {formatUsd(item.reference_price_cents!)}
              </span>
            )}
          </div>
        )}
      </div>
      {meta && <div className="shrink-0 text-right text-[10px] leading-tight text-text3">{meta}</div>}
    </div>
  )

  const cardBody =
    layout === 'list' ? (
      <div className="flex w-full min-w-0 flex-1 items-start gap-3">
        <div className="w-[112px] shrink-0 sm:w-[144px]">{imageBox}</div>
        <div className="min-w-0 flex-1">
          {topRow}
          {infoBlock}
          {priceRow}
        </div>
      </div>
    ) : (
      <>
        {topRow}
        {imageBox}
        {infoBlock}
        {priceRow}
      </>
    )

  const mainClass = cn(
    'relative flex w-full min-w-0 flex-col text-left outline-none',
    isDisabled ? 'cursor-not-allowed' : 'cursor-pointer',
  )
  const interactiveDisabled = Boolean(onToggle && isDisabled)

  let main: ReactNode
  if (onToggle && mode !== 'market' && mode !== 'vault') {
    main = (
      <button
        type="button"
        aria-pressed={selected}
        disabled={interactiveDisabled}
        onClick={onToggle}
        className={mainClass}
      >
        <span className="sr-only">{accessibleAction} </span>
        {cardBody}
      </button>
    )
  } else if (href) {
    main = (
      <Link to={href} className={mainClass}>
        <span className="sr-only">View </span>
        {cardBody}
      </Link>
    )
  } else if (onOpen) {
    main = (
      <button type="button" onClick={onOpen} className={mainClass}>
        <span className="sr-only">{openLabel ?? `Open ${displayName} details`} </span>
        {cardBody}
      </button>
    )
  } else {
    main = <div className={mainClass}>{cardBody}</div>
  }

  return (
    <article
      className={cn(
        'group relative flex flex-col rounded-[9px] border bg-surface p-2 transition-all duration-150',
        selected
          ? 'border-purple shadow-[0_0_0_1px_rgba(128,108,245,0.65)]'
          : 'border-line hover:border-lavender-dim/55 hover:shadow-card',
        isDisabled && mode === 'trade' && 'opacity-55',
        cardClassName,
      )}
      data-testid={testId ?? MODE_TEST_IDS[mode]}
      data-mode={dataMode ?? mode}
      data-card-mode={mode}
      data-layout={layout}
      data-sku={item.sku}
      data-kind={item.kind}
      data-instance-id={item.instance_id ?? undefined}
      tabIndex={tabIndex}
      onKeyDown={onKeyDown}
    >
      {main}

      {leadingControl && (
        <div className="absolute top-2 left-2 z-20" data-no-open>
          {leadingControl}
        </div>
      )}

      {(cornerActions || onInspect || onToggleFavorite) && (
        <div
          data-testid="skin-card-corner-actions"
          className="absolute top-[30px] right-1 z-20 flex flex-col gap-1"
        >
          {cornerActions}
          {onInspect && (
            <button
              type="button"
              onClick={(event) => {
                event.stopPropagation()
                onInspect()
              }}
              aria-label={onInspectLabel ?? `Inspect ${displayName}`}
              title="Inspect item"
              className="flex size-6 items-center justify-center rounded-md border border-line bg-canvas/85 text-text2 transition-colors hover:border-lavender-dim/60 hover:text-lavender"
            >
              <Maximize2 className="size-3" aria-hidden />
            </button>
          )}
          {onToggleFavorite && (
            <button
              type="button"
              onClick={(event) => {
                event.stopPropagation()
                onToggleFavorite()
              }}
              aria-label={
                favorite
                  ? `Remove ${displayName} from favorites`
                  : `Add ${displayName} to favorites`
              }
              aria-pressed={favorite}
              title={favorite ? 'Remove from favorites' : 'Add to favorites'}
              className={cn(
                'flex size-6 items-center justify-center rounded-md border bg-canvas/85 transition-colors',
                favorite
                  ? 'border-warn/50 text-warn'
                  : 'border-line text-text2 hover:border-warn/50 hover:text-warn',
              )}
            >
              <Star className="size-3" fill={favorite ? 'currentColor' : 'none'} aria-hidden />
            </button>
          )}
        </div>
      )}

      {footer && (
        <div className={cn(layout === 'list' ? 'mt-1.5 border-t border-line/60 pt-1.5' : 'mt-2')}>
          {footer}
        </div>
      )}
      {children}
    </article>
  )
}
