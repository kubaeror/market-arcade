import { Link } from 'react-router-dom'
import { Plus, X } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import { formatFloatMicro, formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { RarityPill } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'

/**
 * Presentational contract slot grid: 10 slots for standard contracts or 5
 * slots for Covert → knife/glove contracts. Filled slots show the input and
 * allow removal before signing.
 */
export function TradeUpSlots({
  slotCount,
  selected,
  onRemove,
  disabled = false,
}: {
  slotCount: number
  selected: InventoryItem[]
  onRemove: (index: number) => void
  disabled?: boolean
}) {
  return (
    <div
      role="list"
      aria-label="Trade-Up contract slots"
      data-testid="tradeup-slots"
      data-slot-count={slotCount}
      className={cn(
        'grid gap-2',
        slotCount === 5 ? 'grid-cols-2 sm:grid-cols-5' : 'grid-cols-2 sm:grid-cols-5 lg:grid-cols-5',
      )}
    >
      {Array.from({ length: slotCount }, (_, index) => {
        const item = selected[index]
        if (!item) {
          return (
            <div
              key={index}
              role="listitem"
              data-testid="tradeup-slot"
              data-filled="false"
              className="flex min-h-[112px] flex-col items-center justify-center rounded-card border border-dashed border-line-strong bg-bg/30 px-2 py-3 text-center"
            >
              <span className="flex size-7 items-center justify-center rounded-full border border-line bg-raised text-text3">
                <Plus className="size-3.5" aria-hidden />
              </span>
              <span className="micro-label mt-2 text-micro text-text3">Slot {index + 1}</span>
              <span className="mt-0.5 text-[10px] text-text3">Pick an input</span>
            </div>
          )
        }
        const id = item.instance_id ?? item.id
        const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
        return (
          <div
            key={id}
            role="listitem"
            data-testid="tradeup-slot"
            data-filled="true"
            className="group relative flex min-h-[112px] flex-col overflow-hidden rounded-card border border-lavender/40 bg-lavender/[0.04] p-1.5"
            title={displayName}
          >
            <div
              className="relative flex h-14 items-center justify-center overflow-hidden rounded-lg border border-line/80"
              style={{
                background: `radial-gradient(100% 100% at 50% 0%, ${item.rarity_color}28, #16141d 72%)`,
              }}
            >
              <Link
                to={`/inventory?search=${encodeURIComponent(item.sku)}`}
                className="absolute inset-0 z-10"
                aria-label={`Open ${displayName} in inventory`}
              />
              <ItemImage image={item.image} alt={displayName} className="size-full p-1" glowColor={item.rarity_color} />
            </div>
            {!disabled && (
              <button
                type="button"
                onClick={() => onRemove(index)}
                aria-label={`Remove ${displayName} from slot ${index + 1}`}
                className="absolute top-1 right-1 z-20 flex size-6 items-center justify-center rounded-full border border-line bg-black/70 text-text2 transition-colors hover:border-loss/50 hover:text-loss"
              >
                <X className="size-3" />
              </button>
            )}
            <p className="mt-1 line-clamp-1 text-[10px] leading-tight font-semibold text-text" title={displayName}>{displayName}</p>
            <div className="mt-0.5 flex items-center justify-between gap-1">
              <span className="num text-micro text-text3">
                {formatFloatMicro(item.float_micro)}
              </span>
              <span className="num text-micro text-text2">{formatUsd(item.unit_value_cents)}</span>
            </div>
            <div className="mt-1 flex flex-wrap items-center gap-1">
              <RarityPill
                label={item.rarity_name}
                color={item.rarity_color}
                className="max-w-full truncate px-1 py-0 text-micro"
              />
              <span className="truncate text-micro text-text3">
                {[wearLabel(item.wear), editionLabel(item.edition)].filter(Boolean).join(' · ')}
              </span>
            </div>
          </div>
        )
      })}
    </div>
  )
}
