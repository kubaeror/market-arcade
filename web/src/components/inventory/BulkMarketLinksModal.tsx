import { Link } from 'react-router-dom'
import { ExternalLink, Store } from 'lucide-react'

import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { itemDisplayName } from '../../lib/skuDisplay'

export interface MarketLinkEntry {
  sku: string
  name?: string
}

/**
 * Market order tickets are per-SKU, so multi-SKU bulk selections open this
 * helper listing one ticket link per SKU instead of pretending a single order
 * can span SKUs.
 */
export function BulkMarketLinksModal({
  open,
  onClose,
  entries,
  title = 'Sell on Market',
  description,
}: {
  open: boolean
  onClose: () => void
  entries: MarketLinkEntry[]
  title?: string
  description?: string
}) {
  const unique = new Map<string, string>()
  for (const entry of entries) {
    if (!unique.has(entry.sku)) {
      unique.set(entry.sku, itemDisplayName({ name: entry.name, sku: entry.sku }))
    }
  }
  const items = [...unique.entries()]
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        <span className="flex items-center gap-2">
          <Store className="size-4 text-lavender-dim" aria-hidden /> {title}
        </span>
      }
      description={
        description ??
        'Market order tickets work per SKU. Open a ticket for each SKU to choose Limit, Market, Ladder or Iceberg and manage your selection there.'
      }
      size="md"
      footer={
        <Button variant="secondary" onClick={onClose}>
          Close
        </Button>
      }
    >
      {items.length === 0 ? (
        <p className="rounded-card border border-dashed border-line px-4 py-6 text-center text-xs text-text3">
          Select items first.
        </p>
      ) : (
        <ul className="space-y-1.5">
          {items.map(([sku, name]) => (
            <li
              key={sku}
              className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line bg-bg/40 px-3 py-2"
            >
              <div className="min-w-0">
                <p
                  className="truncate text-xs font-semibold text-text"
                  title={`${name} · ${sku}`}
                >
                  {name}
                </p>
                <p className="num truncate text-[10px] text-text3">{sku}</p>
              </div>
              <div className="flex shrink-0 items-center gap-1.5">
                <Badge tone="lavender-dim" className="px-1.5 py-0 text-[9px]">
                  Ticket per SKU
                </Badge>
                <Link
                  to={`/market/${encodeURIComponent(sku)}?intent=sell`}
                  onClick={onClose}
                  className="inline-flex h-8 items-center gap-1.5 rounded-[9px] border border-lavender-dim/40 bg-lavender-dim/8 px-3 text-xs font-medium text-lavender-dim hover:bg-lavender-dim/12"
                >
                  Open ticket <ExternalLink className="size-3.5" aria-hidden />
                </Link>
              </div>
            </li>
          ))}
        </ul>
      )}
    </Modal>
  )
}
