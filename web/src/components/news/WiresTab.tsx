import { useState } from 'react'
import { Link } from 'react-router-dom'
import {
  AlertTriangle,
  ArrowRight,
  MessageSquare,
  PackageOpen,
  Radio,
  Shield,
  type LucideIcon,
} from 'lucide-react'

import { useWires } from '../../hooks/newsQueries'
import { cn } from '../../lib/cn'
import { formatWorldTime, humanizeKey } from '../../lib/format'
import { WIRE_CHANNELS } from '../../lib/news'
import { skuDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'

const WIRE_ICONS: Record<string, LucideIcon> = {
  unboxing_wire: PackageOpen,
  armory_wire: Shield,
  liquidation_wire: AlertTriangle,
  market_wire: MessageSquare,
}

const WIRE_BLURBS: Record<string, string> = {
  unboxing_wire: 'Rare opens and big pulls from containers across the world.',
  armory_wire: 'Armory Pass purchases, redemptions, rotation reveals and credit sinks.',
  liquidation_wire: 'Firm bankruptcies, forced liquidations and distressed lots.',
  market_wire: 'Bot and rival commentary on big prints, pulses and market structure.',
}

export function WiresTab() {
  const [channel, setChannel] = useState<string>('unboxing_wire')
  const wiresQuery = useWires(channel, true)
  const items = wiresQuery.data?.items ?? []
  const ActiveIcon = WIRE_ICONS[channel] ?? Radio

  return (
    <div className="space-y-3">
      <div className="grid gap-2 sm:grid-cols-2 xl:grid-cols-4" role="tablist" aria-label="Wire channels">
        {WIRE_CHANNELS.map((entry) => {
          const Icon = WIRE_ICONS[entry.id] ?? Radio
          const active = entry.id === channel
          return (
            <button
              key={entry.id}
              type="button"
              role="tab"
              aria-selected={active}
              onClick={() => setChannel(entry.id)}
              className={cn(
                'rounded-card border p-3 text-left transition-all',
                active
                  ? 'border-lavender-dim/40 bg-lavender-dim/[0.06] shadow-glow'
                  : 'border-line bg-surface hover:border-line-strong',
              )}
            >
              <div className="flex items-center justify-between gap-2">
                <span
                  className={cn(
                    'flex size-8 items-center justify-center rounded-[9px] border',
                    active
                      ? 'border-lavender-dim/35 bg-lavender-dim/10 text-lavender-dim'
                      : 'border-line bg-raised text-text2',
                  )}
                >
                  <Icon className="size-4" aria-hidden />
                </span>
                <Badge tone={entry.tone} className="text-[9px]">
                  WIRE
                </Badge>
              </div>
              <p className="mt-2 font-display text-sm font-semibold text-text">{entry.label}</p>
              <p className="mt-0.5 text-[11px] leading-snug text-text3">{WIRE_BLURBS[entry.id]}</p>
            </button>
          )
        })}
      </div>

      <section className="panel-surface overflow-hidden">
        <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2.5">
            <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-lavender-dim">
              <ActiveIcon className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">
                {WIRE_CHANNELS.find((entry) => entry.id === channel)?.label ?? humanizeKey(channel)}
              </h2>
              <p className="text-[11px] text-text3">{WIRE_BLURBS[channel]}</p>
            </div>
          </div>
          <Badge tone="neutral" mono>
            {items.length} entries
          </Badge>
        </header>
        <div className="p-4">
          {wiresQuery.isLoading && !wiresQuery.data ? (
            <SkeletonRows rows={6} />
          ) : wiresQuery.isError && !wiresQuery.data ? (
            <ErrorState
              error={wiresQuery.error}
              title="Wire feed unavailable"
              onRetry={() => void wiresQuery.refetch()}
              compact
            />
          ) : items.length === 0 ? (
            <EmptyState
              icon={<Radio className="size-5" />}
              title="No wire entries yet"
              description="World events, container opens, Armory actions, liquidations and big prints feed these live wires as they happen."
            />
          ) : (
            <ul className="space-y-2.5">
              {items.map((entry) => {
                const Icon = WIRE_ICONS[entry.channel] ?? Radio
                return (
                  <li
                    key={entry.id}
                    className="rounded-card border border-line bg-bg/35 p-3.5 transition-colors hover:border-line-strong"
                  >
                    <div className="flex items-start gap-3">
                      <span className="mt-0.5 flex size-8 shrink-0 items-center justify-center rounded-[9px] border border-line bg-raised text-text2">
                        <Icon className="size-4" aria-hidden />
                      </span>
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <h3 className="font-display text-sm leading-snug font-semibold text-text">
                            {entry.headline}
                          </h3>
                          <span className="num shrink-0 text-[10px] text-text3">
                            {formatWorldTime(entry.world_time_ms)}
                          </span>
                        </div>
                        <p className="mt-1 text-xs leading-relaxed text-text2">{entry.body}</p>
                        <div className="mt-2 flex flex-wrap items-center gap-1.5 text-[10px] text-text3">
                          <span className="font-medium text-text2">{entry.author || 'Wire Desk'}</span>
                          {entry.trigger && (
                            <Badge tone="outline" mono>
                              {humanizeKey(entry.trigger)}
                            </Badge>
                          )}
                          {entry.related_skus.slice(0, 4).map((sku) => (
                            <Link
                              key={sku}
                              to={`/market/${encodeURIComponent(sku)}`}
                              className="inline-flex items-center gap-0.5 rounded-full border border-line bg-surface px-2 py-0.5 text-lavender-dim hover:border-lavender-dim/40"
                              title={sku}
                            >
                              {skuDisplayName(sku)}
                              <ArrowRight className="size-2.5" aria-hidden />
                            </Link>
                          ))}
                        </div>
                      </div>
                    </div>
                  </li>
                )
              })}
            </ul>
          )}
        </div>
      </section>
    </div>
  )
}
