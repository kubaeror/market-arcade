import { Link } from 'react-router-dom'
import { Activity, ArrowRight, Flame, Gauge, Sparkles, Timer } from 'lucide-react'

import { useWorldStatus } from '../../hooks/queries'
import { useWorldClock } from '../../hooks/useWorldClock'
import { cn } from '../../lib/cn'
import { formatIndexMicros, formatPercentBps, humanizeKey } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Countdown } from '../ui/Countdown'
import { CampaignBoomBadges } from '../storefront/CampaignBoomBadges'

/** Market pulse / active macro strip shown at the top of the catalog and detail pages (§13.5). */
export function MarketPulseBar({ compact = false }: { compact?: boolean } = {}) {
  const { data: status } = useWorldStatus()
  const worldTime = useWorldClock(
    status?.world_time_ms,
    status?.speed ?? 1,
    Boolean(status?.active_session),
    Boolean(status?.catching_up),
  )
  if (!status) {
    return (
      <div className="flex h-10 items-center rounded-card border border-line bg-surface/60 px-3 text-xs text-text3">
        Loading market pulse…
      </div>
    )
  }
  const events = status.active_events ?? []
  const macroIds = status.macro_state?.active_macro_ids ?? []
  const index = status.index_summary
  const change = index.change_24h_bps
  if (compact) {
    return (
      <div
        data-testid="market-pulse-compact"
        className="flex min-w-0 flex-wrap items-center gap-2 rounded-card border border-line bg-surface/60 px-3 py-1.5 text-[11px]"
      >
        <span className="inline-flex shrink-0 items-center gap-1.5 font-semibold text-text2">
          <Activity className="size-3.5 text-lavender" aria-hidden />
          V730 <span className="num text-text">{formatIndexMicros(index.index_value_micros)}</span>
          <span className={change >= 0 ? 'num text-profit' : 'num text-loss'}>
            {formatPercentBps(change, { signed: true })}
          </span>
        </span>
        <Badge
          tone={
            status.regime === 'crash' || status.regime === 'fear'
              ? 'loss'
              : status.regime === 'euphoria'
                ? 'lavender'
                : 'profit'
          }
          className="px-1.5 py-0 text-[9px]"
        >
          <Gauge className="size-2.5" aria-hidden /> {humanizeKey(status.regime)}
        </Badge>
        {events.slice(0, 2).map((event) => (
          <span
            key={event.id}
            className="inline-flex max-w-[220px] items-center gap-1 truncate rounded-full border border-purple/35 bg-purple/10 px-2 py-0.5 text-[10px] text-lavender"
            title={event.summary || event.description}
          >
            <Flame className="size-2.5 shrink-0" aria-hidden />
            <span className="truncate">{event.name}</span>
          </span>
        ))}
        <CampaignBoomBadges status={status} maxBooms={1} />
        <Link to="/news" className="ml-auto inline-flex shrink-0 items-center gap-1 text-lavender-dim hover:underline">
          Newsroom <ArrowRight className="size-3" aria-hidden />
        </Link>
      </div>
    )
  }
  return (
    <div className="flex flex-col gap-2 rounded-card border border-line bg-surface/70 px-3 py-2 lg:flex-row lg:items-center">
      <div className="flex shrink-0 items-center gap-2">
        <span className="flex size-7 items-center justify-center rounded-lg border border-purple/35 bg-purple/15 text-lavender">
          <Activity className="size-3.5" aria-hidden />
        </span>
        <div className="leading-tight">
          <p className="micro-label text-text3">Market pulse</p>
          <p className="num text-xs font-semibold text-text">
            V730 {formatIndexMicros(index.index_value_micros)}{' '}
            <span className={change >= 0 ? 'text-profit' : 'text-loss'}>
              {formatPercentBps(change, { signed: true })}
            </span>
          </p>
        </div>
        <Badge
          tone={
            status.regime === 'crash' || status.regime === 'fear'
              ? 'loss'
              : status.regime === 'euphoria'
                ? 'lavender'
                : 'profit'
          }
          className="ml-1"
        >
          <Gauge className="size-3" aria-hidden /> {humanizeKey(status.regime)}
        </Badge>
      </div>

      <div className="hidden h-7 w-px bg-line lg:block" aria-hidden />

      <div className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
        {events.length === 0 && macroIds.length === 0 && (
          <span className="text-[11px] text-text3">
            No active macro events · fees, locks and intake at baseline
          </span>
        )}
        {events.slice(0, 3).map((event) => (
          <span
            key={event.id}
            className={cn(
              'inline-flex max-w-full items-center gap-1.5 rounded-full border px-2 py-1 text-[11px]',
              event.tier === 'macro'
                ? 'border-warn/35 bg-warn/10 text-warn'
                : 'border-purple/35 bg-purple/10 text-lavender',
            )}
            title={event.summary || event.description}
          >
            {event.tier === 'macro' ? (
              <Sparkles className="size-3 shrink-0" aria-hidden />
            ) : (
              <Flame className="size-3 shrink-0" aria-hidden />
            )}
            <span className="truncate font-medium">{event.name}</span>
            <span className="inline-flex shrink-0 items-center gap-0.5 text-text2">
              <Timer className="size-2.5" aria-hidden />
              <Countdown targetMs={event.end_at_ms} nowMs={worldTime} />
            </span>
          </span>
        ))}
        {macroIds.map((id) => (
          <Badge key={id} tone="warn">
            {humanizeKey(id)}
          </Badge>
        ))}
        <CampaignBoomBadges status={status} maxBooms={1} />
      </div>

      <div className="flex shrink-0 items-center gap-3 text-[11px] text-text3">
        <span className="hidden items-center gap-1 sm:inline-flex">
          Breadth <span className="num text-text2">
            {formatPercentBps(index.breadth_bps, { signed: false, decimals: 0 })}
          </span>
        </span>
        <Link to="/news" className="inline-flex items-center gap-1 text-lavender-dim hover:underline">
          Newsroom <ArrowRight className="size-3" aria-hidden />
        </Link>
      </div>
    </div>
  )
}
