import { useState } from 'react'
import { Layers, Snowflake, TrendingUp, Zap } from 'lucide-react'

import type { MarketItemSummary, OrderSide } from '../../../api/types'
import { useResetOnChange } from '../../../hooks/useResetOnChange'
import { cn } from '../../../lib/cn'
import { formatUsd } from '../../../lib/format'
import { DEFAULT_MARKET_ORDER_PROFILE, advancedTicketKinds } from '../../../lib/marketProfile'
import { Badge } from '../../ui/Badge'
import { Tabs } from '../../ui/Tabs'
import { AdvancedTicket } from './AdvancedTicket'
import { IcebergTicket } from './IcebergTicket'
import { LadderTicket } from './LadderTicket'
import { LimitTicket } from './LimitTicket'
import { MarketTicket } from './MarketTicket'
import { SideToggle } from './TicketParts'
import { useOwnedInventory } from './useOwnedInventory'
import type { TicketPrefill } from './types'

export type TicketMode = 'limit' | 'market' | 'ladder' | 'iceberg' | 'advanced'

export function OrderTicket({
  item,
  bestBidCents,
  bestAskCents,
  lastCents,
  initialMode,
  initialSide,
  worldTimeMs = 0,
  prefill,
}: {
  item: MarketItemSummary
  bestBidCents: number | null
  bestAskCents: number | null
  lastCents: number | null
  initialMode?: TicketMode
  initialSide?: OrderSide
  worldTimeMs?: number
  prefill?: TicketPrefill | null
}) {
  const profile = item.order_profile ?? DEFAULT_MARKET_ORDER_PROFILE
  const advancedKinds = advancedTicketKinds(profile)
  const clampMode = (candidate: TicketMode | undefined): TicketMode =>
    candidate === 'advanced' && advancedKinds.length === 0
      ? 'limit'
      : (candidate ?? 'limit')
  const [mode, setMode] = useState<TicketMode>(() =>
    prefill ? 'limit' : clampMode(initialMode),
  )
  const activeMode: TicketMode =
    mode === 'advanced' && advancedKinds.length === 0 ? 'limit' : mode
  const [side, setSide] = useState<OrderSide>(
    prefill?.side ?? initialSide ?? 'buy',
  )
  const [selectedIds, setSelectedIds] = useState<string[]>([])
  const owned = useOwnedInventory(item.sku, side === 'sell', worldTimeMs)

  useResetOnChange(`${item.sku}:${side}`, () => {
    setSelectedIds([])
  })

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
    prefill: prefill && prefill.side === side ? prefill : null,
  }

  return (
    <section
      className="overflow-hidden rounded-panel border border-line bg-surface shadow-card"
      aria-label="Order ticket"
      data-testid="order-ticket"
    >
      <header className="flex items-center justify-between gap-2 border-b border-line bg-raised/30 px-4 py-3">
        <div>
          <h2 className="flex items-center gap-2 text-sm font-semibold tracking-tight text-white">
            <span className="flex size-6 items-center justify-center rounded-lg border border-mint/30 bg-mint/10">
              <Zap className="size-3.5 text-mint" aria-hidden />
            </span>
            Order ticket
          </h2>
          <p className="mt-1 text-[11px] text-text3">
            Server-matched · preview before submit · fees and locks shown upfront
          </p>
        </div>
        <Badge tone={item.stackable ? 'neutral' : 'lavender'}>
          {item.stackable ? 'Stackable' : 'Unique instances'}
        </Badge>
      </header>

      <div className="space-y-3 p-3.5">
        <div className="grid grid-cols-3 gap-2 text-[11px]">
          <div className="rounded-lg border border-line bg-canvas/50 px-2.5 py-2">
            <p className="text-micro font-semibold tracking-wide text-text3 uppercase">Bid</p>
            <p className={cn('num mt-0.5 font-semibold', bestBidCents != null ? 'text-mint' : 'text-text3')}>
              {bestBidCents != null ? formatUsd(bestBidCents) : '—'}
            </p>
          </div>
          <div className="rounded-lg border border-line bg-canvas/50 px-2.5 py-2">
            <p className="text-micro font-semibold tracking-wide text-text3 uppercase">Ask</p>
            <p className={cn('num mt-0.5 font-semibold', bestAskCents != null ? 'text-loss' : 'text-text3')}>
              {bestAskCents != null ? formatUsd(bestAskCents) : '—'}
            </p>
          </div>
          <div className="rounded-lg border border-line bg-canvas/50 px-2.5 py-2">
            <p className="text-micro font-semibold tracking-wide text-text3 uppercase">Last</p>
            <p className="num mt-0.5 font-semibold text-text2">
              {lastCents != null ? formatUsd(lastCents) : '—'}
            </p>
          </div>
        </div>

        <SideToggle side={side} onChange={setSide} />

        <Tabs
          ariaLabel="Order ticket modes"
          variant="segment"
          size="sm"
          fullWidth
          value={activeMode}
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
            ...(advancedKinds.length > 0
              ? [
                  {
                    id: 'advanced',
                    label: (
                      <span className="inline-flex items-center gap-1">
                        <TrendingUp className="size-3.5" aria-hidden /> Advanced
                      </span>
                    ),
                  },
                ]
              : []),
          ]}
          className="rounded-control border border-line bg-canvas/50 p-1"
        />

        {activeMode === 'limit' && (
          <LimitTicket
            key={`limit-${side}-${item.sku}-${prefill?.nonce ?? 0}`}
            {...common}
          />
        )}
        {activeMode === 'market' && (
          <MarketTicket
            key={`market-${side}-${item.sku}-${prefill?.nonce ?? 0}`}
            {...common}
          />
        )}
        {activeMode === 'ladder' && (
          <LadderTicket key={`ladder-${side}-${item.sku}`} {...common} />
        )}
        {activeMode === 'iceberg' && (
          <IcebergTicket key={`iceberg-${side}-${item.sku}`} {...common} />
        )}
        {activeMode === 'advanced' && advancedKinds.length > 0 && (
          <AdvancedTicket
            key={`advanced-${side}-${item.sku}`}
            {...common}
            profile={profile}
          />
        )}
      </div>
    </section>
  )
}
