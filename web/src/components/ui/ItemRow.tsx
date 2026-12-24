import type { ReactNode } from 'react'
import { Check } from 'lucide-react'

import { cn } from '../../lib/cn'
import { ItemImage } from './ItemImage'
import { QuantityStepper } from './QuantityControls'

export interface ItemRowProps {
  label: string
  image?: string | null
  rarityColor?: string | null
  /** Instances toggle selection on the media button; stacks use the quantity stepper. */
  toggleable?: boolean
  selected: boolean
  onToggle?: () => void
  toggleLabel?: string
  meta?: ReactNode
  price: string
  priceLabel?: string
  secondaryPrice?: ReactNode
  stackQty?: number
  maxQty?: number
  onStackQtyChange?: (qty: number) => void
  quantityLabel?: string
  className?: string
}

/**
 * Shared compact item row for Exchange/Quiet/Lot pickers. Keeps media,
 * Add/Remove selection, meta badges, price block and stack quantity stepper
 * identical across venues while preserving per-picker selection semantics.
 */
export function ItemRow({
  label,
  image,
  rarityColor,
  toggleable = false,
  selected,
  onToggle,
  toggleLabel,
  meta,
  price,
  priceLabel = 'FVM',
  secondaryPrice,
  stackQty = 0,
  maxQty,
  onStackQtyChange,
  quantityLabel,
  className,
}: ItemRowProps) {
  const tint = rarityColor ? `${rarityColor}30` : 'rgb(129 126 143 / 0.19)'
  const mediaBackground = `radial-gradient(circle at 50% 30%, ${tint}, var(--color-canvas) 80%)`
  const media = (
    <>
      <ItemImage image={image ?? undefined} alt={label} className="size-full p-1" />
      {selected && (
        <span className="absolute inset-0 flex items-center justify-center bg-lavender-dim/35">
          <Check className="size-4 text-white" aria-hidden />
        </span>
      )}
    </>
  )
  const showStackFooter = !toggleable && onStackQtyChange != null

  return (
    <div
      data-testid="item-row"
      className={cn(
        'rounded-card border bg-bg/50 transition-colors',
        selected ? 'border-lavender-dim/40 bg-lavender-dim/6' : 'border-line hover:border-line-strong',
        className,
      )}
    >
      <div className="flex items-center gap-2.5 p-2">
        {toggleable ? (
          <button
            type="button"
            aria-pressed={selected}
            aria-label={toggleLabel ?? `${selected ? 'Remove' : 'Add'} ${label}`}
            onClick={onToggle}
            className={cn(
              'relative flex size-11 shrink-0 items-center justify-center overflow-hidden rounded-card border transition-colors',
              selected ? 'border-lavender-dim' : 'border-line',
            )}
            style={{ background: mediaBackground }}
          >
            {media}
          </button>
        ) : (
          <div
            className="relative flex size-11 shrink-0 items-center justify-center overflow-hidden rounded-card border border-line"
            style={{ background: mediaBackground }}
          >
            {media}
          </div>
        )}
        <div className="min-w-0 flex-1">
          <p className="truncate font-display text-xs font-semibold text-text" title={label}>
            {label}
          </p>
          <div className="mt-1 flex flex-wrap items-center gap-1">{meta}</div>
        </div>
        <div className="shrink-0 text-right">
          <p className="num text-xs font-semibold text-text">{price}</p>
          <p className="text-micro tracking-wide text-text3 uppercase">{priceLabel}</p>
          {secondaryPrice}
        </div>
      </div>
      {showStackFooter && (
        <div className="flex items-center justify-between gap-2 border-t border-line/70 px-2 py-1.5">
          <span className="text-micro text-text3">
            {stackQty > 0 ? `${stackQty} selected` : 'Pick quantity'}
          </span>
          <QuantityStepper
            value={stackQty}
            min={0}
            max={maxQty ?? 1}
            onChange={(next) => onStackQtyChange?.(next)}
            label={quantityLabel ?? `${label} quantity`}
            className="[&_button]:size-7 [&_button]:text-xs [&_input]:h-7 [&_input]:w-12 [&_input]:text-xs"
          />
        </div>
      )}
    </div>
  )
}
