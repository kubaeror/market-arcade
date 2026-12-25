import { Shield } from 'lucide-react'

import type { LotView, MarketItemSummary } from '../../api/types'
import { formatQty } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { ItemImage } from '../ui/ItemImage'

export function AuctionHighlights({
  items: lot,
  lookup,
}: {
  items: LotView
  lookup: Map<string, MarketItemSummary>
}) {
  const shown = lot.items.slice(0, 3)
  const extra = lot.items.length - shown.length
  if (lot.preview_locked) {
    return (
      <div className="flex items-start gap-2 rounded-card border border-dashed border-line-strong bg-bg/50 px-3 py-2 text-body-lg text-text3">
        <Shield className="mt-0.5 size-3.5 shrink-0 text-warn" aria-hidden />
        <span>Contents hidden — requires Elias Ward Trust L{lot.preview_requires_trust ?? 2}.</span>
      </div>
    )
  }
  if (lot.items.length === 0) {
    return (
      <div className="rounded-card border border-dashed border-line bg-bg/40 px-3 py-4 text-center text-body-lg text-text3">
        No items listed.
      </div>
    )
  }
  return (
    <div className="flex items-center gap-2">
      <div className="flex -space-x-2">
        {shown.map((item, index) => {
          const detail = lookup.get(item.sku)
          const displayName = itemDisplayName({ name: detail?.name, sku: item.sku })
          return (
            <div
              key={`${item.instance_id ?? item.sku}:${index}`}
              className="relative flex size-12 items-center justify-center overflow-hidden rounded-card border border-line bg-bg"
              style={{
                background: detail
                  ? `radial-gradient(circle at 50% 30%, ${detail.rarity_color}32, var(--color-canvas) 82%)`
                  : undefined,
              }}
              title={displayName}
            >
              <ItemImage image={detail?.image} alt={displayName} className="size-full p-1" />
              {item.qty > 1 && (
                <span className="num absolute right-0.5 bottom-0.5 rounded bg-black/75 px-1 text-micro font-bold text-lavender">
                  ×{item.qty}
                </span>
              )}
            </div>
          )
        })}
      </div>
      <div className="min-w-0 text-body-lg">
        <p className="truncate font-semibold text-text2">
          {shown[0]
            ? itemDisplayName({ name: lookup.get(shown[0].sku)?.name, sku: shown[0].sku })
            : 'Collector items'}
        </p>
        <p className="text-text3">
          {lot.item_count} position{lot.item_count === 1 ? '' : 's'} · {formatQty(lot.unit_count)} units
          {extra > 0 ? ` · +${extra} more` : ''}
        </p>
      </div>
    </div>
  )
}
