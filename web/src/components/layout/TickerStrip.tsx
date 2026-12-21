import { Link } from 'react-router-dom'
import { ArrowUpRight, Flame, Radio, Sparkles, Tag, TrendingUp } from 'lucide-react'

import type { TapeEntry, WorldStatusResponse } from '../../api/types'
import { useCalendar, useMarketTape, useTickerMovers } from '../../hooks/queries'
import { useVaultPromos } from '../../hooks/vaultQueries'
import { cn } from '../../lib/cn'
import { formatDiscountBps, formatIndexMicros, formatQty, formatUsd, humanizeKey } from '../../lib/format'
import { ChangeBadge } from '../ui/Usd'
import { Countdown } from '../ui/Countdown'
import { Badge } from '../ui/Badge'
import { ProgressBar } from '../ui/ProgressBar'

const REGIME_TONE: Record<string, string> = {
  calm: 'text-profit border-profit/30 bg-profit/10',
  bull: 'text-profit border-profit/30 bg-profit/10',
  euphoria: 'text-gold border-gold/30 bg-gold/10',
  fear: 'text-warn border-warn/30 bg-warn/10',
  crash: 'text-loss border-loss/30 bg-loss/10',
  recovery: 'text-cyan border-cyan/30 bg-cyan/10',
}

const VENUE_LABEL: Record<string, string> = {
  market: 'MARKET',
  vault_retail: 'VAULT',
  vault_buyback: 'BUYBACK',
  exchange: 'EXCHANGE',
  wanted: 'WANTED',
  otc: 'OTC',
  bundle: 'BUNDLE',
  auction: 'AUCTION',
  liquidation: 'LIQUIDATION',
}

export function TickerStrip({
  status,
  worldTime,
}: {
  status: WorldStatusResponse
  worldTime: number
}) {
  const tape = useMarketTape({ limit: 8 }, true)
  const moversQuery = useTickerMovers()
  const calendar = useCalendar()
  const promosQuery = useVaultPromos()

  const index = status.index_summary
  const regime = status.regime || index.regime
  const regimeClass = REGIME_TONE[regime] ?? 'text-text2 border-line bg-white/5'
  const movers = [...(moversQuery.data?.items ?? [])]
    .filter((item) => item.change_24h_bps != null)
    .sort((a, b) => Math.abs(b.change_24h_bps ?? 0) - Math.abs(a.change_24h_bps ?? 0))
    .slice(0, 2)
  const prints = (tape.data?.items ?? []).slice(0, 3)
  const activeEvents = status.active_events ?? calendar.data?.active_events ?? []
  const macroIds = status.macro_state?.active_macro_ids ?? []
  const upcoming = [...(calendar.data?.known_events ?? [])]
    .filter((event) => !event.active && event.starts_at_ms > worldTime)
    .sort((a, b) => a.starts_at_ms - b.starts_at_ms)[0]
  const nextEvent = upcoming ?? null
  const nextKnownEnd = activeEvents
    .filter((event) => event.end_at_ms > worldTime)
    .sort((a, b) => a.end_at_ms - b.end_at_ms)[0]
  const progress = status.catchup_progress
  const promos = promosQuery.data?.items ?? []
  const activePromo = [...promos]
    .filter((promo) => promo.active && promo.end_at_ms > worldTime)
    .sort((a, b) => a.end_at_ms - b.end_at_ms)[0]
  const upcomingPromo = [...promos]
    .filter((promo) => !promo.active && promo.start_at_ms > worldTime)
    .sort((a, b) => a.start_at_ms - b.start_at_ms)[0]
  const promo = activePromo ?? upcomingPromo ?? null

  return (
    <div className="relative overflow-x-clip border-b border-line bg-[#0d1117]/95">
      <div className="mx-auto flex h-9 max-w-[1720px] items-center gap-4 overflow-x-auto px-4 text-[11px] scrollbar-none lg:px-6">
        {status.catching_up ? (
          <div className="flex min-w-[260px] shrink-0 items-center gap-2.5">
            <span className="font-display font-semibold text-warn">Catch-up x1</span>
            <ProgressBar
              value={progress?.progress_bps ?? 0}
              max={10_000}
              tone="warn"
              size="xs"
              className="w-32"
            />
            <span className="num text-text2">
              {progress
                ? `${formatQty(progress.processed_ticks)} / ${formatQty(progress.total_ticks)} ticks`
                : 'Preparing…'}
            </span>
          </div>
        ) : (
          <Link
            to="/news"
            className="flex shrink-0 items-center gap-2 rounded-md px-1.5 py-1 transition-colors hover:bg-white/5"
            title="V730 Index — cap-weighted fair value vs catalog seed (base 1,000.00)"
          >
            <span className="micro-label text-text3">V730</span>
            <span className="num font-semibold text-text">{formatIndexMicros(index.index_value_micros)}</span>
            <ChangeBadge bps={index.change_24h_bps} compact />
            <span
              className={cn(
                'rounded-full border px-1.5 py-0.5 text-[9px] font-semibold tracking-wide uppercase',
                regimeClass,
              )}
            >
              {humanizeKey(regime)}
            </span>
          </Link>
        )}

        <span className="h-4 w-px shrink-0 bg-line" aria-hidden />

        {movers.length > 0 ? (
          <div className="flex shrink-0 items-center gap-3">
            <span className="inline-flex items-center gap-1 text-text3">
              <TrendingUp className="size-3.5" aria-hidden /> Movers
            </span>
            {movers.map((item) => (
              <Link
                key={item.sku}
                to={`/market/${encodeURIComponent(item.sku)}`}
                className="flex items-center gap-1.5 rounded-md px-1 py-0.5 transition-colors hover:bg-white/5"
                title={`${item.name} · 24h change`}
              >
                <span className="max-w-[120px] truncate text-text2">{item.name}</span>
                <ChangeBadge bps={item.change_24h_bps} compact />
              </Link>
            ))}
          </div>
        ) : (
          <span className="shrink-0 text-text3">Movers warming up…</span>
        )}

        <span className="h-4 w-px shrink-0 bg-line" aria-hidden />

        <div className="flex shrink-0 items-center gap-2.5">
          <Link
            to="/news?tab=tape"
            className="inline-flex items-center gap-1 text-text3 transition-colors hover:text-cyan"
          >
            <Radio className="size-3.5" aria-hidden /> Tape
          </Link>
          {prints.length > 0 ? (
            prints.map((entry) => <TapeChip key={entry.id} entry={entry} />)
          ) : (
            <span className="text-text3">No public prints yet</span>
          )}
        </div>

        {macroIds.length > 0 && (
          <>
            <span className="h-4 w-px shrink-0 bg-line" aria-hidden />
            <div className="flex shrink-0 items-center gap-1.5">
              {macroIds.map((id) => (
                <Badge key={id} tone="warn" className="text-[10px]">
                  <Sparkles className="size-2.5" aria-hidden /> {humanizeKey(id)}
                </Badge>
              ))}
            </div>
          </>
        )}

        {promo && (
          <>
            <span className="h-4 w-px shrink-0 bg-line" aria-hidden />
            <Link
              to={`/vault/${encodeURIComponent(promo.sku)}`}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-md px-1 py-0.5 text-text3 transition-colors hover:bg-gold/10 hover:text-gold"
              title={`VAULT730 promo · ${promo.sku}`}
            >
              <Flame className="size-3.5 text-gold" aria-hidden />
              <span className="text-gold">Promo {formatDiscountBps(promo.discount_bps)}</span>
              <span className="max-w-[110px] truncate text-text2">{promo.sku}</span>
              <span>{activePromo ? 'ends in' : 'starts in'}</span>
              <Countdown
                targetMs={activePromo ? promo.end_at_ms : promo.start_at_ms}
                nowMs={worldTime}
                className="text-gold"
              />
            </Link>
          </>
        )}

        {(nextEvent || nextKnownEnd) && (
          <>
            <span className="ml-auto h-4 w-px shrink-0 bg-line" aria-hidden />
            <div className="flex shrink-0 items-center gap-2 text-text3">
              <Tag className="size-3.5" aria-hidden />
              {nextKnownEnd ? (
                <span className="inline-flex items-center gap-1.5">
                  <span className="text-text2">{nextKnownEnd.name}</span>
                  <span>ends in</span>
                  <Countdown targetMs={nextKnownEnd.end_at_ms} nowMs={worldTime} className="text-gold" />
                </span>
              ) : nextEvent ? (
                <span className="inline-flex items-center gap-1.5">
                  <span className="text-text2">{nextEvent.name}</span>
                  <span>in</span>
                  <Countdown targetMs={nextEvent.starts_at_ms} nowMs={worldTime} className="text-cyan" />
                </span>
              ) : null}
            </div>
          </>
        )}

        {activeEvents.length > 0 && (
          <Link
            to="/news?tab=calendar"
            className="inline-flex shrink-0 items-center gap-1 rounded-md px-1 py-0.5 text-cyan transition-colors hover:bg-cyan/10"
          >
            {activeEvents[0].name}
            <ArrowUpRight className="size-3" aria-hidden />
          </Link>
        )}
      </div>
    </div>
  )
}

function TapeChip({ entry }: { entry: TapeEntry }) {
  return (
    <Link
      to={`/market/${encodeURIComponent(entry.sku)}`}
      className="inline-flex shrink-0 items-center gap-1.5 rounded-md px-1 py-0.5 transition-colors hover:bg-white/5"
      title={`${entry.sku} · ${entry.qty} × ${formatUsd(entry.unit_price_cents)} on ${entry.venue}`}
    >
      <span className="rounded bg-white/6 px-1 py-0.5 text-[9px] font-semibold tracking-wide text-text3">
        {VENUE_LABEL[entry.venue] ?? entry.venue.toUpperCase()}
      </span>
      <span className="max-w-[140px] truncate text-text2">{entry.sku}</span>
      <span className="num text-text">{formatUsd(entry.unit_price_cents)}</span>
      <span className="num text-text3">×{formatQty(entry.qty)}</span>
      {entry.big_print && (
        <span className="rounded bg-gold/15 px-1 text-[9px] font-bold text-gold">BIG</span>
      )}
      {entry.side === 'buy' ? (
        <span className="text-[9px] text-profit" title="Aggressor buy">
          B
        </span>
      ) : (
        <span className="text-[9px] text-loss" title="Aggressor sell">
          S
        </span>
      )}
    </Link>
  )
}
