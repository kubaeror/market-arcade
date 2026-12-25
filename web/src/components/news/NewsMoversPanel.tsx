import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, TrendingDown, TrendingUp } from 'lucide-react'

import type { MarketItemSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Panel } from '../ui/Card'
import { ItemImage } from '../ui/ItemImage'
import { SkeletonRows } from '../ui/Skeleton'
import { ChangeBadge } from '../ui/Usd'

export function NewsMoversPanel({
  loading,
  gainers,
  losers,
}: {
  loading: boolean
  gainers: MarketItemSummary[]
  losers: MarketItemSummary[]
}) {
  return (
    <Panel
      title="Top movers · 24h"
      subtitle="Largest percentage moves across the catalog"
      icon={<TrendingUp className="size-4" aria-hidden />}
      tone="lavender-dim"
      action={
        <Link
          to="/market"
          className="inline-flex items-center gap-1 text-[11px] text-lavender-dim hover:underline"
        >
          Open Market <ArrowRight className="size-3" aria-hidden />
        </Link>
      }
    >
      {loading ? (
        <SkeletonRows rows={4} label="Loading market movers…" />
      ) : gainers.length === 0 && losers.length === 0 ? (
        <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
          No 24h movers recorded yet — prices update as ticks and trades print marks.
        </p>
      ) : (
        <div className="grid gap-4 md:grid-cols-2">
          <MoverColumn
            title="Gainers"
            tone="profit"
            items={gainers}
            icon={<TrendingUp className="size-3.5" aria-hidden />}
          />
          <MoverColumn
            title="Losers"
            tone="loss"
            items={losers}
            icon={<TrendingDown className="size-3.5" aria-hidden />}
          />
        </div>
      )}
    </Panel>
  )
}

function MoverColumn({
  title,
  tone,
  items,
  icon,
}: {
  title: string
  tone: 'profit' | 'loss'
  items: MarketItemSummary[]
  icon: ReactNode
}) {
  return (
    <div className="min-w-0">
      <p
        className={cn(
          'mb-2 flex items-center gap-1.5 font-display text-[11px] font-semibold tracking-wide uppercase',
          tone === 'profit' ? 'text-profit' : 'text-loss',
        )}
      >
        {icon} {title}
      </p>
      {items.length === 0 ? (
        <p className="text-[11px] text-text3">No moves in this direction yet.</p>
      ) : (
        <ul className="space-y-1.5">
          {items.map((item) => {
            const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
            return (
              <li key={item.sku}>
                <Link
                  to={`/market/${encodeURIComponent(item.sku)}`}
                  className="flex items-center gap-2.5 rounded-lg border border-line bg-bg/35 px-2 py-1.5 transition-colors hover:border-line-strong"
                >
                  <ItemImage
                    image={item.image}
                    alt={displayName}
                    className="size-9 shrink-0 rounded-lg border border-line/60 bg-bg/50"
                  />
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-xs font-medium text-text" title={displayName}>
                      {displayName}
                    </p>
                    <p className="num text-[10px] text-text3">
                      {formatUsd(item.reference_price_cents)} ref
                    </p>
                  </div>
                  <ChangeBadge bps={item.change_24h_bps} />
                </Link>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
