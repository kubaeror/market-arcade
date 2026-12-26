import { AlertTriangle, Sparkles } from 'lucide-react'

import type { StickerCraftPreviewResponse, StickerPreview } from '../../api/types'
import { formatPercentBps, formatUsd } from '../../lib/format'
import { resolvedStickerName } from '../../lib/stickerSlots'
import { InlineError } from '../ui/States'
import { SkeletonRows } from '../ui/Skeleton'

/** Right-hand craft preview (basis, uplift, slot plan) and irreversibility warning. */
export function StickerCraftSummary({
  freeSlots,
  totalSelected,
  previewLoading,
  activePreview,
  previewError,
  stickerPreviews,
  stickerNames,
}: {
  freeSlots: number
  totalSelected: number
  previewLoading: boolean
  activePreview: StickerCraftPreviewResponse | null
  previewError: unknown
  stickerPreviews?: StickerPreview[]
  stickerNames?: Record<string, string>
}) {
  return (
    <div className="space-y-2.5">
      <div className="rounded-card border border-lavender/25 bg-lavender/[0.035] p-3 text-[11px]">
        <p className="micro-label mb-2 flex items-center gap-1.5 text-lavender">
          <Sparkles className="size-3.5" aria-hidden /> Craft preview
        </p>
        {totalSelected === 0 ? (
          <p className="leading-relaxed text-text3">
            Pick up to {freeSlots} sticker{freeSlots === 1 ? '' : 's'} from your stacks to preview
            slot placement, cost basis and collector uplift.
          </p>
        ) : previewLoading && !activePreview ? (
          <SkeletonRows rows={4} label="Loading sticker craft preview…" />
        ) : previewError != null ? (
          <InlineError error={previewError} />
        ) : activePreview ? (
          <dl className="grid grid-cols-2 gap-x-3 gap-y-2">
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Planned stickers</dt>
              <dd className="num mt-0.5 text-text">
                {activePreview.requested_qty} · slots {activePreview.slots_used} →{' '}
                {activePreview.slots_used + activePreview.requested_qty}
              </dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Sticker basis</dt>
              <dd className="num mt-0.5 text-text">
                {formatUsd(activePreview.sticker_cost_basis_cents)}
              </dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Cost basis</dt>
              <dd className="num mt-0.5 text-text">
                {formatUsd(activePreview.current_basis_cents)} →{' '}
                <span className="text-lavender">{formatUsd(activePreview.new_basis_cents)}</span>
              </dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Estimated value</dt>
              <dd className="num mt-0.5 text-text">
                {formatUsd(activePreview.current_value_cents)} →{' '}
                <span className="text-profit">{formatUsd(activePreview.new_value_cents)}</span>
              </dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Collector uplift</dt>
              <dd className="num mt-0.5 font-semibold text-lavender">
                {formatUsd(activePreview.sticker_uplift_cents)}
              </dd>
            </div>
            <div>
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Sticker premium</dt>
              <dd className="num mt-0.5 text-text">
                {formatPercentBps(activePreview.sticker_premium_bps, { signed: false, decimals: 2 })}
              </dd>
            </div>
            {activePreview.planned.length > 0 && (
              <div className="col-span-2 border-t border-line pt-2">
                <dt className="text-[10px] tracking-wide text-text3 uppercase">Slot plan</dt>
                <dd className="mt-1 space-y-0.5">
                  {activePreview.planned.map((plan) => (
                    <p
                      key={`${plan.slot}-${plan.sticker_sku}`}
                      className="text-[11px] text-text2"
                    >
                      Slot {plan.slot + 1}:{' '}
                      {resolvedStickerName(plan.sticker_sku, stickerPreviews, stickerNames)}
                    </p>
                  ))}
                </dd>
              </div>
            )}
          </dl>
        ) : null}
      </div>

      <p className="flex items-start gap-2 rounded-card border border-warn/25 bg-warn/[0.04] p-2.5 text-[11px] text-warn">
        <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        Irreversible: stickers are consumed from stacks; applied stickers can only be removed by
        scraping from the item inspect Overview, which destroys them with no refund and leaves cost
        basis unchanged. Cost basis increases by the consumed sticker bases; uplift is not
        guaranteed at resale.
      </p>
    </div>
  )
}
