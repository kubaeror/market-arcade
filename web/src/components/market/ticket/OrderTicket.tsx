import { useEffect, useState } from 'react'
import { Layers, Snowflake, TrendingUp, Zap } from 'lucide-react'

import type { MarketItemSummary, OrderSide } from '../../../api/types'
import { cn } from '../../../lib/cn'
import { formatUsd } from '../../../lib/format'
import { Badge } from '../../ui/Badge'
import { Tabs } from '../../ui/Tabs'
import { IcebergTicket } from './IcebergTicket'
import { LadderTicket } from './LadderTicket'
import { LimitTicket } from './LimitTicket'
import { MarketTicket } from './MarketTicket'
import { SideToggle } from './TicketParts'
import { useOwnedInventory } from './useOwnedInventory'

export type TicketMode = 'limit' | 'market' | 'ladder' | 'iceberg'

export function OrderTicket({
  item,
  bestBidCents,
  bestAskCents,
  lastCents,
  initialMode,
  initialSide,
}: {
  item: MarketItemSummary
  bestBidCents: number | null
  bestAskCents: number | null
  lastCents: number | null
  initialMode?: TicketMode
  initialSide?: OrderSide
}) {
  const [mode, setMode] = useState<TicketMode>(initialMode ?? 'limit')
  const [side, setSide] = useState<OrderSide>(initialSide ?? 'buy')
  const [selectedIds, setSelectedIds] = useState<string[]>([])
  const owned = useOwnedInventory(item.sku, side === 'sell')

  useEffect(() => {
    setSelectedIds([])
  }, [item.sku, side])

  const common = {
    sku: item.sku,
    side,
    stackable: item.stackable,
    bestBidCents,
    bestAskCents,
    referenceCents: item.reference_price_cents,
    lastCents,
    owned,
    selectedIds,
    onSelectedIdsChange: setSelectedIds,
  }

  return (
    <section
      className="panel-surface overflow-hidden"
      aria-label="Order ticket"
      data-testid="order-ticket"
    >
      <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
        <div>
          <h2 className="flex items-center gap-2 font-display text-sm font-semibold tracking-tight">
            <Zap className="size-4 text-cyan" aria-hidden /> Order ticket
          </h2>
          <p className="mt-0.5 text-[11px] text-text3">
            Server-matched · preview before submit · fees and locks shown upfront
          </p>
        </div>
        <Badge tone={item.stackable ? 'neutral' : 'cyan'}>
          {item.stackable ? 'Stackable' : 'Unique instances'}
        </Badge>
      </header>

      <div className="space-y-3 p-3.5">
        <div className="flex items-center justify-between gap-2 rounded-control border border-line bg-bg/45 px-3 py-2 text-[11px]">
          <span className="text-text3">
            Bid{' '}
            <span className={cn('num font-semibold', bestBidCents != null ? 'text-profit' : 'text-text3')}>
              {bestBidCents != null ? formatUsd(bestBidCents) : '—'}
            </span>
          </span>
          <span className="text-text3">
            Ask{' '}
            <span className={cn('num font-semibold', bestAskCents != null ? 'text-loss' : 'text-text3')}>
              {bestAskCents != null ? formatUsd(bestAskCents) : '—'}
            </span>
          </span>
          <span className="text-text3">
            Last{' '}
            <span className="num font-semibold text-text2">
              {lastCents != null ? formatUsd(lastCents) : '—'}
            </span>
          </span>
        </div>

        <SideToggle side={side} onChange={setSide} />

        <Tabs
          ariaLabel="Order ticket modes"
          variant="segment"
          size="sm"
          fullWidth
          value={mode}
          onChange={(value) => setMode(value as TicketMode)}
          items={[
            {
              id: 'limit',
              label: (
                <span className="inline-flex items-center gap-1">
                  <TrendingUp className="size-3.5" aria-hidden /> Limit
                </span>
              ),
            },
            {
              id: 'market',
              label: (
                <span className="inline-flex items-center gap-1">
                  <Zap className="size-3.5" aria-hidden /> Market
                </span>
              ),
            },
            {
              id: 'ladder',
              label: (
                <span className="inline-flex items-center gap-1">
                  <Layers className="size-3.5" aria-hidden /> Ladder
                </span>
              ),
            },
            {
              id: 'iceberg',
              label: (
                <span className="inline-flex items-center gap-1">
                  <Snowflake className="size-3.5" aria-hidden /> Iceberg
                </span>
              ),
            },
          ]}
          className="rounded-control border border-line bg-bg/50 p-1"
        />

        {mode === 'limit' && (
          <LimitTicket key={`limit-${side}-${item.sku}`} {...common} />
        )}
        {mode === 'market' && (
          <MarketTicket key={`market-${side}-${item.sku}`} {...common} />
        )}
        {mode === 'ladder' && (
          <LadderTicket key={`ladder-${side}-${item.sku}`} {...common} />
        )}
        {mode === 'iceberg' && (
          <IcebergTicket key={`iceberg-${side}-${item.sku}`} {...common} />
        )}
      </div>
    </section>
  )
}
