import { CheckCircle2 } from 'lucide-react'

import type {
  AppliedSticker,
  StickerCraftResultResponse,
  StickerPreview,
} from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { resolvedStickerName } from '../../lib/stickerSlots'

export function StickerSuccessView({
  result,
  existingStickers,
  slotsTotal,
  stickerPreviews,
  stickerNames,
}: {
  result: StickerCraftResultResponse
  existingStickers: AppliedSticker[]
  slotsTotal: number
  stickerPreviews?: StickerPreview[]
  stickerNames?: Record<string, string>
}) {
  const success = result
  const slotIndexes = Array.from({ length: Math.max(0, slotsTotal) }, (_, index) => index)
  return (
        <div className="space-y-4" data-testid="sticker-success">
          <div className="mx-auto flex size-12 items-center justify-center rounded-full border border-profit/35 bg-profit/10 text-profit">
            <CheckCircle2 className="size-6" aria-hidden />
          </div>
          <div className="text-center">
            <p className="font-display text-base font-bold text-text">
              {success.applied_qty} sticker{success.applied_qty === 1 ? '' : 's'} applied
            </p>
            <p className="mt-1 text-xs text-text2">{success.message}</p>
          </div>
          <div className="grid grid-cols-2 gap-2 rounded-card border border-line bg-bg/50 p-3 text-xs sm:grid-cols-4">
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Slots used</p>
              <p className="num mt-0.5 text-text">
                {success.slots_used} / {slotsTotal}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">New cost basis</p>
              <p className="num mt-0.5 text-text">{formatUsd(success.cost_basis_cents)}</p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Sticker basis used</p>
              <p className="num mt-0.5 text-text2">
                {formatUsd(success.sticker_cost_basis_cents)}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Collector uplift</p>
              <p className="num mt-0.5 text-lavender">{formatUsd(success.sticker_uplift_cents)}</p>
            </div>
          </div>
          <div className="grid grid-cols-5 gap-2">
            {slotIndexes.map((slot) => {
              const applied = success.applied.find((sticker) => sticker.slot === slot)
              const existing = existingStickers.find((sticker) => sticker.slot === slot)
              const item = applied ?? existing
              const itemName = item
                ? resolvedStickerName(item.sticker_sku, stickerPreviews, stickerNames)
                : null
              return (
                <div
                  key={slot}
                  className={cn(
                    'flex min-h-16 flex-col items-center justify-center rounded-lg border px-1.5 py-2 text-center text-[10px]',
                    applied
                      ? 'border-lavender/45 bg-lavender/10 text-lavender'
                      : item
                        ? 'border-line bg-bg/45 text-text2'
                        : 'border-dashed border-line text-text3',
                  )}
                >
                  <span className="micro-label text-micro text-text3">Slot {slot + 1}</span>
                  <span
                    className="mt-1 line-clamp-2 break-all"
                    title={itemName ?? undefined}
                  >
                    {itemName ?? 'Empty'}
                  </span>
                </div>
              )
            })}
          </div>
        </div>
  )
}
