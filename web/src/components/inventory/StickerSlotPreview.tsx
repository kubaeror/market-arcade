import { Sparkles } from 'lucide-react'

import type { InventoryItem, StickerCraftPreviewResponse, StickerPreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { resolvedStickerName } from '../../lib/stickerSlots'
import { Badge } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'

/** Instance header + dynamic sticker placement preview for the sticker craft modal. */
export function StickerSlotPreview({
  instance,
  existingStickers,
  planned,
  totalSelected,
  freeSlots,
  slotsTotal,
  stickerPreviews,
  stickerNames,
}: {
  instance: InventoryItem
  existingStickers: InventoryItem['stickers']
  planned: StickerCraftPreviewResponse['planned'] | undefined
  totalSelected: number
  freeSlots: number
  slotsTotal: number
  stickerPreviews?: StickerPreview[]
  stickerNames?: Record<string, string>
}) {
  const slotIndexes = Array.from({ length: Math.max(0, slotsTotal) }, (_, index) => index)
  return (
    <>
      <div className="flex items-center gap-3 rounded-card border border-line bg-bg/45 p-3">
        <span
          className="flex size-14 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line"
          style={{
            background: `radial-gradient(100% 100% at 50% 0%, ${instance.rarity_color}30, var(--color-hero-to) 72%)`,
          }}
        >
          <ItemImage
            image={instance.image}
            alt={itemDisplayName({ name: instance.name, sku: instance.sku })}
            className="size-full p-1"
            glowColor={instance.rarity_color}
          />
        </span>
        <div className="min-w-0 flex-1">
          <p
            className="truncate font-display text-sm font-semibold text-text"
            title={itemDisplayName({ name: instance.name, sku: instance.sku })}
          >
            {itemDisplayName({ name: instance.name, sku: instance.sku })}
          </p>
          <p className="mt-0.5 text-micro text-text3">
            {existingStickers.length}/{slotsTotal} slots used · {freeSlots} free
          </p>
          <div className="mt-1.5">
            <Badge tone="lavender" className="px-1.5 py-0 text-micro">
              <Sparkles className="size-2.5" aria-hidden /> {totalSelected} / {freeSlots} picked
            </Badge>
          </div>
        </div>
      </div>

      <div className="grid grid-cols-5 gap-2" aria-label="Sticker slot preview">
        {slotIndexes.map((slot) => {
          const existing = existingStickers.find((sticker) => sticker.slot === slot)
          const plannedSlot = planned?.find((plan) => plan.slot === slot)
          const existingName = existing
            ? resolvedStickerName(existing.sticker_sku, stickerPreviews, stickerNames)
            : null
          const plannedName = plannedSlot
            ? resolvedStickerName(plannedSlot.sticker_sku, stickerPreviews, stickerNames)
            : null
          return (
            <div
              key={slot}
              className={cn(
                'flex min-h-[72px] flex-col items-center justify-center rounded-lg border px-1.5 py-2 text-center text-micro',
                existing
                  ? 'border-line bg-bg/45 text-text2'
                  : plannedSlot
                    ? 'border-lavender/45 bg-lavender/10 text-lavender'
                    : 'border-dashed border-line text-text3',
              )}
            >
              <span className="micro-label text-micro text-text3">Slot {slot + 1}</span>
              <span
                className="mt-1 line-clamp-2 break-all"
                title={existingName ?? plannedName ?? undefined}
              >
                {existingName ?? plannedName ?? 'Open slot'}
              </span>
              {plannedSlot && (
                <span className="num mt-0.5 text-micro text-text3">
                  basis {formatUsd(plannedSlot.cost_basis_cents)}
                </span>
              )}
            </div>
          )
        })}
      </div>
    </>
  )
}
