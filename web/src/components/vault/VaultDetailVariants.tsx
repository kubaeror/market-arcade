import { Link } from 'react-router-dom'

import type { VaultItemDetail } from '../../api/types'
import { editionLabel } from '../../lib/catalogFacets'
import { wearText } from '../../lib/enumLabels'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'

export function VaultDetailVariants({ detail }: { detail: VaultItemDetail }) {
  if (detail.variants.length <= 1) {
    return null
  }

  return (
    <div className="relative border-t border-line bg-canvas/35 px-4 py-3 md:px-5">
      <div className="mb-1.5 flex items-center justify-between">
        <span className="micro-label text-text3">
          Variants · {detail.variants.length} sibling SKUs
        </span>
        <span className="text-micro text-text3">Switch wear/edition without losing your place</span>
      </div>
      <div className="flex gap-1.5 overflow-x-auto pb-1 scrollbar-none">
        {detail.variants.map((variant) => {
          const active = variant.sku === detail.sku
          const label = [
            wearText(variant.wear),
            editionLabel(variant.edition ?? null) && variant.edition !== 'normal'
              ? editionLabel(variant.edition ?? null)
              : null,
          ]
            .filter(Boolean)
            .join(' · ')
          return (
            <Link
              key={variant.sku}
              to={`/vault/${encodeURIComponent(variant.sku)}`}
              aria-current={active ? 'page' : undefined}
              className={cn(
                'flex shrink-0 items-center gap-2 rounded-control border px-2.5 py-1.5 text-micro transition-colors',
                active
                  ? 'border-purple/55 bg-purple/15 text-lavender'
                  : 'border-line bg-surface/60 text-text2 hover:border-line-strong hover:text-text',
              )}
              title={itemDisplayName({ name: variant.name, sku: variant.sku })}
            >
              <span className="font-medium capitalize">{label || 'Variant'}</span>
              <span className="num text-text">{formatUsd(variant.sale_cents)}</span>
              <span className="num text-micro text-text3">{variant.stock_units} left</span>
            </Link>
          )
        })}
      </div>
    </div>
  )
}
