import { useEffect, useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { ArrowUpRight, Flame, Radio, Sparkles, Tag, TrendingUp, Zap } from 'lucide-react'

import type { TapeEntry, WorldStatusResponse } from '../../api/types'
import { useCalendar, useMarketTape, useTickerMovers } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { useVaultPromos } from '../../hooks/vaultQueries'
import { cn } from '../../lib/cn'
import { formatDiscountBps, formatIndexMicros, formatQty, formatUsd, humanizeKey } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { ChangeBadge } from '../ui/Usd'
import { Countdown } from '../ui/Countdown'
import { Badge } from '../ui/Badge'
import { ProgressBar } from '../ui/ProgressBar'

const REGIME_TONE: Record<string, string> = {
  calm: 'text-profit border-profit/30 bg-profit/10',
  bull: 'text-profit border-profit/30 bg-profit/10',
  euphoria: 'text-warn border-warn/30 bg-warn/10',
  fear: 'text-warn border-warn/30 bg-warn/10',
  crash: 'text-loss border-loss/30 bg-loss/10',
  recovery: 'text-lavender-dim border-lavender-dim/30 bg-lavender-dim/10',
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

const TAPE_PAGE_SIZE = 2
const TAPE_ROTATE_MS = 5_000

function prefersReducedMotion(): boolean {
  return (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  )
}

function usePrefersReducedMotion(): boolean {
  const [reduced, setReduced] = useState(prefersReducedMotion)
  useEffect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
      return
    }
    const query = window.matchMedia('(prefers-reduced-motion: reduce)')
    const update = () => setReduced(query.matches)
    update()
    if (typeof query.addEventListener === 'function') {
      query.addEventListener('change', update)
      return () => query.removeEventListener('change', update)
    }
    query.addListener?.(update)
    return () => query.removeListener?.(update)
  }, [])
  return reduced
}

/** Slim ticker strip: index, regime, movers, campaign headline/booms, tape and events. */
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
  const movers = useMemo(
    () =>
      [...(moversQuery.data?.items ?? [])]
        .filter((item) => item.change_24h_bps != null)
        .sort((a, b) => Math.abs(b.change_24h_bps ?? 0) - Math.abs(a.change_24h_bps ?? 0))
        .slice(0, 2),
    [moversQuery.data?.items],
  )
  const tapeEntries = useMemo<TapeEntry[]>(() => tape.data?.items ?? [], [tape.data?.items])
  const activeEvents = useMemo(
    () => status.active_events ?? calendar.data?.active_events ?? [],
    [status.active_events, calendar.data?.active_events],
  )
  const macroIds = status.macro_state?.active_macro_ids ?? []
  const upcoming = useMemo(
    () =>
      [...(calendar.data?.known_events ?? [])]
        .filter((event) => !event.active && event.starts_at_ms > worldTime)
        .sort((a, b) => a.starts_at_ms - b.starts_at_ms)[0],
    [calendar.data?.known_events, worldTime],
  )
  const nextKnownEnd = useMemo(
    () =>
      activeEvents
        .filter((event) => event.end_at_ms > worldTime)
        .sort((a, b) => a.end_at_ms - b.end_at_ms)[0],
    [activeEvents, worldTime],
  )
  const progress = status.catchup_progress
  const activePromo = useMemo(
    () =>
      [...(promosQuery.data?.items ?? [])]
        .filter((promo) => promo.active && promo.end_at_ms > worldTime)
        .sort((a, b) => a.end_at_ms - b.end_at_ms)[0],
    [promosQuery.data?.items, worldTime],
  )
  const summary = status.campaign_summary
  const headline = summary?.headline ?? null
  const boom = (status.active_booms ?? [])[0]
  const boomKinds = status.active_boom_kinds ?? summary?.active_boom_kinds ?? []
  const promo = activePromo ?? null

  const lookupSkus = [
    ...new Set([
      ...tapeEntries.map((entry) => entry.sku),
      ...(promo?.sku ? [promo.sku] : []),
    ]),
  ]
  const skuLookup = useSkuLookup(lookupSkus)

  const reducedMotion = usePrefersReducedMotion()
  const [tapePage, setTapePage] = useState(0)
  const [tapeHovered, setTapeHovered] = useState(false)
  const [tapeFocused, setTapeFocused] = useState(false)
  const tapePaused = tapeHovered || tapeFocused
  const tapePageCount = Math.max(1, Math.ceil(tapeEntries.length / TAPE_PAGE_SIZE))
  const safeTapePage = tapePage >= tapePageCount ? 0 : tapePage

  useEffect(() => {
    if (tapeEntries.length <= TAPE_PAGE_SIZE || tapePageCount <= 1 || tapePaused) {
      return
    }
    if (reducedMotion) {
      return
    }
    const timer = window.setInterval(() => {
      setTapePage((page) => (page + 1) % tapePageCount)
    }, TAPE_ROTATE_MS)
    return () => window.clearInterval(timer)
  }, [tapeEntries.length, tapePageCount, tapePaused, reducedMotion])

  const tapeStart = safeTapePage * TAPE_PAGE_SIZE
  const visiblePrints = useMemo(() => {
    if (tapeEntries.length <= TAPE_PAGE_SIZE || tapePageCount <= 1) {
      return tapeEntries
    }
    return tapeEntries.slice(tapeStart, tapeStart + TAPE_PAGE_SIZE)
  }, [tapeEntries, tapePageCount, tapeStart])

  return (
    <div className="relative overflow-x-clip border-b border-line bg-canvas/90">
      <div className="mx-auto flex h-8 max-w-[1720px] items-center gap-3 overflow-x-auto px-3 text-[10.5px] scrollbar-none lg:px-5">
        {status.catching_up ? (
          <div className="flex min-w-[260px] shrink-0 items-center gap-2">
            <span className="font-semibold text-warn">Catch-up x1</span>
            <ProgressBar
              value={progress?.progress_bps ?? 0}
              max={10_000}
              tone="warn"
              size="xs"
              className="w-28"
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
            className="flex shrink-0 items-center gap-1.5 rounded-md px-1 py-0.5 transition-colors hover:bg-white/5"
            title="V730 Index — cap-weighted fair value vs catalog seed (base 1,000.00)"
          >
            <span className="font-semibold tracking-wide text-text3 uppercase">V730</span>
            <span className="num font-semibold text-text">{formatIndexMicros(index.index_value_micros)}</span>
            <ChangeBadge bps={index.change_24h_bps} compact />
            <span
              className={cn(
                'rounded-full border px-1.5 py-px text-micro font-semibold tracking-wide uppercase',
                regimeClass,
              )}
            >
              {humanizeKey(regime)}
            </span>
          </Link>
        )}

        <span className="h-3.5 w-px shrink-0 bg-line" aria-hidden />

        {headline ? (
          <Link
            to={`/vault?campaign=${encodeURIComponent(headline.id)}&promo_only=true`}
            className="inline-flex shrink-0 items-center gap-1.5 rounded-md px-1 py-0.5 text-text2 transition-colors hover:bg-purple/15"
            title={`${headline.title} · ${headline.badge}`}
          >
            <Zap className="size-3 fill-current text-mint" aria-hidden />
            <span className="font-semibold text-lavender">{headline.title}</span>
            <span className="rounded bg-purple/25 px-1 py-px text-micro font-bold text-lavender">
              {headline.badge}
            </span>
            <span className="text-text3">ends in</span>
            <Countdown targetMs={headline.ends_at_ms} nowMs={worldTime} className="text-lavender" />
          </Link>
        ) : boom ? (
          <Link
            to="/sticker-boom"
            className="inline-flex shrink-0 items-center gap-1.5 rounded-md px-1 py-0.5 text-text2 transition-colors hover:bg-warn/10"
          >
            <Flame className="size-3 text-warn" aria-hidden />
            <span className="font-semibold text-lavender">{boom.title}</span>
            <span className="text-text3">ends in</span>
            <Countdown targetMs={boom.ends_at_ms} nowMs={worldTime} className="text-lavender" />
          </Link>
        ) : (
          boomKinds.length > 0 && (
            <Link
              to="/sticker-boom"
              className="inline-flex shrink-0 items-center gap-1.5 rounded-md px-1 py-0.5 text-lavender transition-colors hover:bg-warn/10"
            >
              <Flame className="size-3" aria-hidden /> {humanizeKey(boomKinds[0])}
            </Link>
          )
        )}

        {movers.length > 0 && (
          <>
            <span className="h-3.5 w-px shrink-0 bg-line" aria-hidden />
            <div className="flex shrink-0 items-center gap-2">
              <span className="inline-flex items-center gap-1 text-text3">
                <TrendingUp className="size-3" aria-hidden /> Movers
              </span>
              {movers.map((item) => {
                const displayName = itemDisplayName({ name: item.name, sku: item.sku })
                return (
                  <Link
                    key={item.sku}
                    to={`/market/${encodeURIComponent(item.sku)}`}
                    className="flex items-center gap-1 rounded-md px-1 py-0.5 transition-colors hover:bg-white/5"
                    title={`${displayName} · 24h change`}
                  >
                    <span className="max-w-[110px] truncate text-text2">{displayName}</span>
                    <ChangeBadge bps={item.change_24h_bps} compact />
                  </Link>
                )
              })}
            </div>
          </>
        )}

        <span className="h-3.5 w-px shrink-0 bg-line" aria-hidden />

        <div
          className="flex shrink-0 items-center gap-2"
          data-testid="ticker-tape-window"
          onPointerEnter={() => setTapeHovered(true)}
          onPointerLeave={() => setTapeHovered(false)}
          onFocus={() => setTapeFocused(true)}
          onBlur={(event) => {
            if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
              setTapeFocused(false)
            }
          }}
        >
          <Link
            to="/news?tab=tape"
            className="inline-flex shrink-0 items-center gap-1 text-text3 transition-colors hover:text-lavender-dim"
          >
            <Radio className="size-3" aria-hidden /> Tape
          </Link>
          {tapeEntries.length > 0 ? (
            <div
              key={safeTapePage}
              className="flex shrink-0 items-center gap-2 motion-safe:animate-fade-in"
              data-testid="ticker-tape-page"
            >
              {visiblePrints.map((entry, index) => (
                <TapeChip
                  key={`${entry.id}:${index}`}
                  entry={entry}
                  name={itemDisplayName({
                    name: skuLookup.get(entry.sku)?.name,
                    sku: entry.sku,
                  })}
                />
              ))}
            </div>
          ) : (
            <span className="text-text3">No public prints yet</span>
          )}
        </div>

        {macroIds.length > 0 && (
          <>
            <span className="h-3.5 w-px shrink-0 bg-line" aria-hidden />
            <div className="flex shrink-0 items-center gap-1">
              {macroIds.slice(0, 2).map((id) => (
                <Badge key={id} tone="warn" className="px-1.5 py-0 text-micro">
                  <Sparkles className="size-2.5" aria-hidden /> {humanizeKey(id)}
                </Badge>
              ))}
            </div>
          </>
        )}

        {!headline && promo && (
          <>
            <span className="h-3.5 w-px shrink-0 bg-line" aria-hidden />
            <Link
              to={`/vault/${encodeURIComponent(promo.sku)}`}
              className="inline-flex shrink-0 items-center gap-1.5 rounded-md px-1 py-0.5 text-text3 transition-colors hover:bg-purple/15"
              title={`${itemDisplayName({ name: skuLookup.get(promo.sku)?.name, sku: promo.sku })} · VAULT730 promo`}
            >
              <Flame className="size-3 text-lavender-dim" aria-hidden />
              <span className="text-lavender">Promo {formatDiscountBps(promo.discount_bps)}</span>
              <span className="max-w-[96px] truncate text-text2">
                {itemDisplayName({ name: skuLookup.get(promo.sku)?.name, sku: promo.sku })}
              </span>
              <Countdown targetMs={promo.end_at_ms} nowMs={worldTime} className="text-lavender" />
            </Link>
          </>
        )}

        {(nextKnownEnd || upcoming) && (
          <>
            <span className="ml-auto h-3.5 w-px shrink-0 bg-line" aria-hidden />
            <div className="flex shrink-0 items-center gap-1.5 text-text3">
              <Tag className="size-3" aria-hidden />
              {nextKnownEnd ? (
                <span className="inline-flex items-center gap-1">
                  <span className="text-text2">{nextKnownEnd.name}</span>
                  <span>ends in</span>
                  <Countdown targetMs={nextKnownEnd.end_at_ms} nowMs={worldTime} className="text-lavender" />
                </span>
              ) : upcoming ? (
                <span className="inline-flex items-center gap-1">
                  <span className="text-text2">{upcoming.name}</span>
                  <span>in</span>
                  <Countdown targetMs={upcoming.starts_at_ms} nowMs={worldTime} className="text-lavender" />
                </span>
              ) : null}
            </div>
          </>
        )}

        {activeEvents.length > 0 && (
          <Link
            to="/news?tab=calendar"
            className="inline-flex shrink-0 items-center gap-1 rounded-md px-1 py-0.5 text-lavender-dim transition-colors hover:bg-purple/15"
          >
            {activeEvents[0].name}
            <ArrowUpRight className="size-3" aria-hidden />
          </Link>
        )}
      </div>
    </div>
  )
}

function TapeChip({ entry, name }: { entry: TapeEntry; name: string }) {
  const displayName = name
  return (
    <Link
      to={`/market/${encodeURIComponent(entry.sku)}`}
      className="inline-flex shrink-0 items-center gap-1 rounded-md px-1 py-0.5 transition-colors hover:bg-white/5"
      title={`${displayName} · ${entry.qty} × ${formatUsd(entry.unit_price_cents)} on ${entry.venue}`}
    >
      <span className="rounded bg-white/8 px-1 py-px text-micro font-semibold tracking-wide text-text3">
        {VENUE_LABEL[entry.venue] ?? entry.venue.toUpperCase()}
      </span>
      <span className="max-w-[120px] truncate text-text2">{displayName}</span>
      <span className="num text-text">{formatUsd(entry.unit_price_cents)}</span>
      {entry.big_print && (
        <span className="rounded bg-warn/15 px-1 text-micro font-bold text-warn">BIG</span>
      )}
    </Link>
  )
}
