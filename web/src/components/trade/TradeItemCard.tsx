import { Check, Lock } from 'lucide-react'

import type { StickerPreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatUsd } from '../../lib/format'
import { formatTradeLockRemaining, tradeVariantLine, type TradeCardData } from '../../lib/trade'
import { QuantityStepper } from '../ui/QuantityControls'
import { ItemImage } from '../ui/ItemImage'

export interface TradeItemCardProps {
  item: TradeCardData
  mode: 'site' | 'inventory'
  selected: boolean
  disabled?: boolean
  worldTimeMs: number
  onToggle: () => void
  onQtyChange?: (qty: number) => void
  maxQty?: number
}

function StickerRow({ stickers }: { stickers: StickerPreview[] }) {
  if (stickers.length === 0) {
    return null
  }
  const visible = stickers.slice(0, 5)
  return (
    <div
      className="flex min-w-0 items-center gap-1"
      aria-label={`${stickers.length} applied sticker${stickers.length === 1 ? '' : 's'}`}
    >
      {visible.map((sticker) => (
        <span
          key={`${sticker.slot}:${sticker.sticker_sku}`}
          title={sticker.name}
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

/** CS.MONEY-style Trade card used for both partner stock and Your inventory. */
export function TradeItemCard({
  item,
  mode,
  selected,
  disabled = false,
  worldTimeMs,
  onToggle,
  onQtyChange,
  maxQty,
}: TradeItemCardProps) {
  const remainingLock =
    item.unlock_at_ms != null
      ? formatTradeLockRemaining(item.unlock_at_ms, worldTimeMs)
      : ''
  const lockLabel =
    remainingLock ||
    (item.locked ? 'Locked' : item.status === 'listed' ? 'Listed' : '')
  const variant = tradeVariantLine(item)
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
  const price = formatUsd(item.price_cents)
  const isStack = item.kind === 'stack'
  const accessibleAction = selected ? 'Remove' : 'Add'
  const isDisabled = disabled || Boolean(item.locked) || item.status === 'listed'

  return (
    <article
      className={cn(
        'group relative flex flex-col rounded-[9px] border bg-surface p-2 transition-all duration-150',
        selected
          ? 'border-purple shadow-[0_0_0_1px_rgba(128,108,245,0.65)]'
          : 'border-line hover:border-lavender-dim/55 hover:shadow-card',
        isDisabled && 'opacity-55',
      )}
      data-testid="trade-item-card"
      data-mode={mode}
      data-sku={item.sku}
      data-kind={item.kind}
      data-instance-id={item.instance_id ?? undefined}
    >
      <button
        type="button"
        aria-pressed={selected}
        aria-label={`${accessibleAction} ${item.name} — ${price}`}
        disabled={isDisabled}
        onClick={onToggle}
        className={cn(
          'relative flex w-full min-w-0 flex-col text-left outline-none',
          isDisabled ? 'cursor-not-allowed' : 'cursor-pointer',
        )}
      >
        <div className="flex min-h-[22px] items-center justify-between gap-1">
          <StickerRow stickers={item.stickers} />
          <div className="ml-auto flex shrink-0 items-center gap-1">
            {lockLabel && (
              <span
                className="inline-flex items-center gap-1 rounded-md border border-line bg-canvas/80 px-1.5 py-0.5 text-[10px] leading-none font-semibold text-text2"
                aria-label={`Trade locked: ${lockLabel}`}
              >
                <Lock className="size-2.5" aria-hidden /> {lockLabel}
              </span>
            )}
            {selected && (
              <span
                className="flex size-4 items-center justify-center rounded-full bg-purple text-white"
                aria-hidden
              >
                <Check className="size-2.5" strokeWidth={3} />
              </span>
            )}
          </div>
        </div>

        <div
          className="mt-1 flex aspect-[4/3] w-full items-center justify-center overflow-hidden rounded-[6px]"
          style={{
            background: `radial-gradient(90% 80% at 50% 35%, ${item.rarity_color}24, rgba(28,26,36,0.7) 75%)`,
          }}
        >
          <ItemImage
            image={item.image}
            alt={item.name}
            className="size-full p-1.5"
            imgClassName="group-hover:scale-[1.06]"
            glowColor={item.rarity_color}
          />
        </div>

        <div className="mt-1.5 min-w-0">
          <p
            className="line-clamp-2 min-h-[2.1em] text-[13px] leading-[1.08] font-semibold text-white"
            title={item.name}
          >
            {item.name}
          </p>
          <p className="num mt-1 truncate text-[10px] font-medium tracking-wide text-text3 uppercase">
            {variant}
            {item.pattern_tier ? ` · ${item.pattern_tier.replace(/_/g, ' ')}` : ''}
          </p>
          {mode === 'inventory' && item.status && item.status !== 'available' && !item.locked && (
            <p className="mt-0.5 text-[10px] text-warn capitalize">{item.status}</p>
          )}
        </div>

        <div className="mt-1.5 flex items-end justify-between gap-1">
          <div className="min-w-0">
            <p className="num text-[16px] leading-none font-bold tracking-tight text-white">
              {price}
            </p>
            {mode === 'site' && (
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
            {mode === 'inventory' && (
              <p className="mt-1 text-[10px] leading-none text-text3">Inventory value</p>
            )}
          </div>
        </div>
      </button>

      {isStack && selected && onQtyChange && (
        <div className="mt-2 border-t border-line/70 pt-1.5">
          <QuantityStepper
            value={Math.max(1, Math.min(maxQty ?? item.qty, item.qty))}
            min={1}
            max={Math.max(1, maxQty ?? item.qty)}
            onChange={onQtyChange}
            label={`${item.name} quantity`}
            showSlider={false}
            quickMax={false}
            className="[&_button]:size-6 [&_button]:rounded-md [&_input]:h-6 [&_input]:w-9 [&_input]:text-[11px]"
          />
        </div>
      )}
    </article>
  )
}
