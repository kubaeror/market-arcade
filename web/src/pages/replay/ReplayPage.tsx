import { useEffect, useMemo, useReducer, useRef, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import {
  ArrowLeft,
  ArrowRight,
  CalendarClock,
  ChevronLeft,
  ChevronRight,
  Clock3,
  Pause,
  Play,
  Radio,
  SkipBack,
  SkipForward,
  Layers,
  Newspaper,
  ClipboardList,
} from 'lucide-react'

import { useMarketCandles, useMarketTape, useMyOrders, useMe } from '../../hooks/queries'
import { useNewsList } from '../../hooks/newsQueries'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import {
  INITIAL_REPLAY_STATE,
  REPLAY_SCOPE_NOTE,
  buildReplayEvents,
  replayReducer,
  replaySnapshot,
  replayTimelineBounds,
  type ReplayEventKind,
  type ReplayEventOption,
} from '../../lib/replay'
import { newsCategoryLabel, newsCategoryTone, VENUE_LABEL, VENUE_TONE } from '../../lib/news'
import { Badge, type BadgeTone } from '../../components/ui/Badge'
import { Button, buttonClasses } from '../../components/ui/Button'
import { Panel } from '../../components/ui/Card'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { LineChart } from '../../components/ui/LineChart'
import { SkeletonRows } from '../../components/ui/Skeleton'
import { Table, TBody, TD, TH, THead, TR } from '../../components/ui/Table'

const KIND_META: Record<ReplayEventKind, { label: string; tone: BadgeTone }> = {
  big_print: { label: 'Big print', tone: 'gold' },
  auction: { label: 'Auction / lot', tone: 'warn' },
  quiet_leak: { label: 'Quiet leak', tone: 'loss' },
  event: { label: 'Macro / news', tone: 'cyan' },
  own_trade: { label: 'Your trade', tone: 'profit' },
}

const EVENT_KIND_FILTERS: Array<{ id: ReplayEventKind | 'all'; label: string }> = [
  { id: 'all', label: 'All events' },
  { id: 'big_print', label: 'Big prints' },
  { id: 'auction', label: 'Auctions' },
  { id: 'quiet_leak', label: 'Quiet leaks' },
  { id: 'event', label: 'Macro / events' },
  { id: 'own_trade', label: 'Own trades' },
]

const PLAYBACK_STEP_MS = 900_000 // 250ms interval → 1h of world time per real second at 1x

export function ReplayPage() {
  const [searchParams] = useSearchParams()
  const querySku = searchParams.get('sku')?.trim() ?? ''
  const queryAtRaw = Number(searchParams.get('at') ?? '')
  const queryAt = Number.isFinite(queryAtRaw) && queryAtRaw > 0 ? queryAtRaw : 0
  const queryArticle = searchParams.get('article')?.trim() ?? ''

  const me = useMe(true)
  const [fallbackAt] = useState(() => Date.now())
  const bigTape = useMarketTape({ big_only: true, limit: 60 })
  const auctionTape = useMarketTape({ venue: 'auction', limit: 40 })
  const ownTape = useMarketTape(
    { actor: me.data?.id, limit: 60 },
    Boolean(me.data?.id),
  )
  const newsQuery = useNewsList({ per_page: 50, page: 1 })

  const [state, dispatch] = useReducer(replayReducer, INITIAL_REPLAY_STATE)
  const [kindFilter, setKindFilter] = useState<ReplayEventKind | 'all'>('all')
  const boundsAppliedFor = useRef<string | null>(null)
  const autoSelectedRef = useRef(false)

  const events = useMemo<ReplayEventOption[]>(() => {
    const base = buildReplayEvents({
      tape: [...(bigTape.data?.items ?? []), ...(auctionTape.data?.items ?? [])],
      ownTape: ownTape.data?.items ?? [],
      news: newsQuery.data?.items ?? [],
      profileId: me.data?.id,
    })
    const prefill: ReplayEventOption[] = []
    if (querySku) {
      const at = queryAt > 0 ? queryAt : fallbackAt
      prefill.push({
        id: `prefill-${querySku}-${at}`,
        kind: 'own_trade',
        label: `Replay ${querySku}`,
        detail: 'Opened from a tape print / trade link',
        sku: querySku,
        atMs: at,
      })
    }
    const seen = new Set<string>()
    return [...prefill, ...base].filter((event) => {
      if (seen.has(event.id)) return false
      seen.add(event.id)
      return true
    })
  }, [
    bigTape.data?.items,
    auctionTape.data?.items,
    ownTape.data?.items,
    newsQuery.data?.items,
    me.data?.id,
    querySku,
    queryAt,
    fallbackAt,
  ])

  const filteredEvents = useMemo(
    () => events.filter((event) => kindFilter === 'all' || event.kind === kindFilter),
    [events, kindFilter],
  )

  // Auto-open the linked event (from Tape/Trade/News deep links) once.
  useEffect(() => {
    if (autoSelectedRef.current || state.eventId) {
      return
    }
    if (querySku) {
      const prefill = events.find((event) => event.id.startsWith('prefill-'))
      if (prefill) {
        autoSelectedRef.current = true
        boundsAppliedFor.current = null
        dispatch({ type: 'select_event', event: prefill })
      }
      return
    }
    if (queryArticle) {
      const match = events.find((event) => event.sourceId === queryArticle)
      if (match) {
        autoSelectedRef.current = true
        boundsAppliedFor.current = null
        dispatch({ type: 'select_event', event: match })
      }
    }
  }, [events, querySku, queryArticle, state.eventId])

  const selectedEvent = useMemo(
    () => events.find((event) => event.id === state.eventId) ?? null,
    [events, state.eventId],
  )
  const activeSku = state.sku

  const candlesQuery = useMarketCandles(activeSku ?? undefined, '5m', 200)
  const printsQuery = useMarketTape({ sku: activeSku ?? undefined, limit: 200 }, Boolean(activeSku))
  const headlinesQuery = useNewsList(
    activeSku ? { sku: activeSku, per_page: 40, page: 1 } : { per_page: 40, page: 1 },
    Boolean(state.eventId),
  )
  const ordersQuery = useMyOrders('all', Boolean(state.eventId))

  // Compute the replay window once data for the selected event arrives.
  useEffect(() => {
    if (!state.eventId) {
      return
    }
    if (boundsAppliedFor.current === state.eventId && state.windowStartMs != null) {
      return
    }
    if (activeSku && (candlesQuery.isLoading || printsQuery.isLoading)) {
      return
    }
    const candles = activeSku ? (candlesQuery.data?.items ?? []) : []
    const bounds = replayTimelineBounds(candles, state.atMs, 6 * 3_600_000)
    dispatch({ type: 'set_window', startMs: bounds.startMs, endMs: bounds.endMs })
    boundsAppliedFor.current = state.eventId
  }, [
    state.eventId,
    state.atMs,
    state.windowStartMs,
    activeSku,
    candlesQuery.isLoading,
    candlesQuery.data?.items,
    printsQuery.isLoading,
  ])

  // Playback timer; the reducer handles speed, clamping and auto-pause at the end.
  useEffect(() => {
    if (!state.playing) {
      return
    }
    const id = window.setInterval(() => {
      dispatch({ type: 'tick', deltaMs: PLAYBACK_STEP_MS })
    }, 250)
    return () => window.clearInterval(id)
  }, [state.playing])

  const prints = useMemo(() => printsQuery.data?.items ?? [], [printsQuery.data?.items])
  const headlines = useMemo(
    () => headlinesQuery.data?.items ?? [],
    [headlinesQuery.data?.items],
  )
  const orders = useMemo(() => ordersQuery.data?.items ?? [], [ordersQuery.data?.items])
  const candles = useMemo(
    () => candlesQuery.data?.items ?? [],
    [candlesQuery.data?.items],
  )

  const snapshot = useMemo(
    () => replaySnapshot(state, { prints, headlines, orders, candles }),
    [state, prints, headlines, orders, candles],
  )

  const selectEvent = (event: ReplayEventOption) => {
    boundsAppliedFor.current = null
    dispatch({ type: 'select_event', event })
  }

  const cursor = state.cursorMs ?? state.atMs ?? 0
  const windowStart = state.windowStartMs ?? cursor
  const windowEnd = state.windowEndMs ?? cursor
  const chartData = useMemo(
    () => snapshot.candles.map((candle) => ({ t: candle.start_ms, v: candle.close_cents })),
    [snapshot.candles],
  )
  const timelinePrints = useMemo(
    () => prints.slice().sort((a, b) => a.world_time_ms - b.world_time_ms),
    [prints],
  )
  const rangeSpan = Math.max(1, windowEnd - windowStart)
  const selectedKind = selectedEvent ? KIND_META[selectedEvent.kind] : null

  return (
    <div className="mx-auto max-w-[1520px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(60% 120% at 4% 0%, rgba(57,208,195,0.14), transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(245,196,81,0.11), transparent 62%), linear-gradient(125deg, #12171f 0%, #0d1117 62%, #12171f 100%)',
          }}
        />
        <div className="relative flex flex-wrap items-start justify-between gap-4 p-4 lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-cyan/35 bg-cyan/10 text-cyan shadow-[0_0_28px_-10px_rgba(57,208,195,0.8)]">
              <Radio className="size-5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-cyan/80">Tape Replay</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                Scrub the tape. Relive the print.
              </h1>
              <p className="mt-1 max-w-3xl text-xs leading-relaxed text-text2">{REPLAY_SCOPE_NOTE}</p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <Badge tone="cyan">Read-only</Badge>
                <Badge tone="gold">Big prints · auctions · leaks · macro · own trades</Badge>
                <Badge tone="neutral">Order-book depth snapshots unavailable in v1</Badge>
              </div>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Link to="/news?tab=tape" className={buttonClasses('secondary', 'sm')}>
              <ArrowLeft className="size-3.5" aria-hidden /> Global Tape
            </Link>
            <Link to={`/news?tab=tape&sku=${encodeURIComponent(querySku)}`} className={buttonClasses('ghost', 'sm')}>
              Tape tab <ArrowRight className="size-3.5" aria-hidden />
            </Link>
          </div>
        </div>
      </section>

      <div className="grid gap-4 xl:grid-cols-[330px_minmax(0,1fr)] xl:items-start">
        <section className="panel-surface overflow-hidden xl:sticky xl:top-24">
          <header className="border-b border-line px-4 py-3">
            <h2 className="font-display text-sm font-semibold text-text">Events</h2>
            <p className="text-[11px] text-text3">
              Pick a recent big print, auction, leak, macro story or your own fill
            </p>
            <div className="mt-2 flex flex-wrap gap-1">
              {EVENT_KIND_FILTERS.map((entry) => (
                <button
                  key={entry.id}
                  type="button"
                  aria-pressed={kindFilter === entry.id}
                  onClick={() => setKindFilter(entry.id)}
                  className={cn(
                    'rounded-full border px-2 py-0.5 text-[10px] font-medium transition-colors',
                    kindFilter === entry.id
                      ? 'border-cyan/40 bg-cyan/12 text-cyan'
                      : 'border-line bg-white/4 text-text3 hover:text-text2',
                  )}
                >
                  {entry.label}
                </button>
              ))}
            </div>
          </header>
          <div className="max-h-[680px] overflow-y-auto p-2.5">
            {(bigTape.isLoading || newsQuery.isLoading) && events.length === 0 ? (
              <SkeletonRows rows={8} />
            ) : filteredEvents.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-[11px] text-text3">
                No events match this filter yet. Big prints, auction settlements, Quiet Desk leaks,
                macro headlines and your own fills will appear as the world ticks.
              </p>
            ) : (
              <ul className="space-y-1.5">
                {filteredEvents.map((event) => {
                  const meta = KIND_META[event.kind]
                  const active = event.id === state.eventId
                  return (
                    <li key={event.id}>
                      <button
                        type="button"
                        onClick={() => selectEvent(event)}
                        aria-pressed={active}
                        className={cn(
                          'w-full rounded-card border p-2.5 text-left transition-colors',
                          active
                            ? 'border-cyan/50 bg-cyan/[0.07]'
                            : 'border-line bg-bg/35 hover:border-line-strong hover:bg-white/[0.025]',
                        )}
                      >
                        <div className="flex flex-wrap items-center justify-between gap-1.5">
                          <Badge tone={meta.tone} className="px-1.5 py-0 text-[9px]">
                            {meta.label}
                          </Badge>
                          <span className="num text-[9px] text-text3">
                            {formatWorldTime(event.atMs)}
                          </span>
                        </div>
                        <p className="mt-1 line-clamp-2 text-[11px] leading-snug font-medium text-text">
                          {event.label}
                        </p>
                        <p className="mt-0.5 line-clamp-1 text-[10px] text-text3">{event.detail}</p>
                      </button>
                    </li>
                  )
                })}
              </ul>
            )}
          </div>
        </section>

        <div className="min-w-0 space-y-4">
          {!selectedEvent ? (
            <EmptyState
              icon={<Radio className="size-5" />}
              title="Select an event to replay"
              description="Choose a recent big print, auction settlement, Quiet Desk leak, macro headline or one of your own fills from the list. Replay reconstructs price candles, tape prints, headlines and your own orders up to a scrubbable world-time cursor — without changing the world."
              action={
                <Link to="/news?tab=tape" className={buttonClasses('market', 'sm')}>
                  Browse Global Tape
                </Link>
              }
            />
          ) : (
            <>
              <section className="panel-surface overflow-hidden">
                <header className="flex flex-wrap items-start justify-between gap-3 border-b border-line px-4 py-3">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-1.5">
                      {selectedKind && <Badge tone={selectedKind.tone}>{selectedKind.label}</Badge>}
                      <Badge tone="neutral">Read-only replay</Badge>
                      {activeSku && (
                        <Link
                          to={`/market/${encodeURIComponent(activeSku)}`}
                          className="num text-[10px] text-cyan hover:underline"
                        >
                          {activeSku}
                        </Link>
                      )}
                    </div>
                    <h2 className="mt-1.5 font-display text-base leading-snug font-semibold text-text">
                      {selectedEvent.label}
                    </h2>
                    <p className="mt-0.5 text-[11px] text-text3">
                      {selectedEvent.detail} · focus {formatWorldTime(selectedEvent.atMs)}
                    </p>
                  </div>
                  {activeSku && (
                    <Link
                      to={`/market/${encodeURIComponent(activeSku)}`}
                      className={buttonClasses('secondary', 'sm')}
                    >
                      Open live market <ArrowRight className="size-3.5" aria-hidden />
                    </Link>
                  )}
                </header>

                <div className="space-y-3 p-4">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-1.5">
                      <Button
                        variant="secondary"
                        size="sm"
                        onClick={() =>
                          dispatch({
                            type: 'scrub',
                            cursorMs: cursor - Math.max(60_000, Math.round(rangeSpan / 12)),
                          })
                        }
                        aria-label="Step backwards"
                        leftIcon={<SkipBack className="size-3.5" />}
                      >
                        Step back
                      </Button>
                      <Button
                        variant="primary"
                        size="sm"
                        onClick={() => {
                          if (state.cursorMs != null && state.windowEndMs != null && state.cursorMs >= state.windowEndMs) {
                            dispatch({ type: 'scrub', cursorMs: windowStart })
                          }
                          dispatch({ type: 'toggle_play' })
                        }}
                        leftIcon={
                          state.playing ? (
                            <Pause className="size-3.5" aria-hidden />
                          ) : (
                            <Play className="size-3.5" aria-hidden />
                          )
                        }
                      >
                        {state.playing ? 'Pause' : 'Play'}
                      </Button>
                      <Button
                        variant="secondary"
                        size="sm"
                        onClick={() =>
                          dispatch({
                            type: 'scrub',
                            cursorMs: cursor + Math.max(60_000, Math.round(rangeSpan / 12)),
                          })
                        }
                        aria-label="Step forwards"
                        rightIcon={<SkipForward className="size-3.5" />}
                      >
                        Step forward
                      </Button>
                    </div>
                    <div className="flex items-center gap-1.5">
                      <span className="text-[10px] tracking-wide text-text3 uppercase">Speed</span>
                      {([1, 2, 4] as const).map((speed) => (
                        <button
                          key={speed}
                          type="button"
                          aria-pressed={state.speed === speed}
                          onClick={() => dispatch({ type: 'set_speed', speed })}
                          className={cn(
                            'h-7 rounded-lg border px-2.5 font-display text-[11px] font-semibold transition-colors',
                            state.speed === speed
                              ? 'border-cyan/40 bg-cyan/12 text-cyan'
                              : 'border-line bg-white/4 text-text3 hover:text-text2',
                          )}
                        >
                          {speed}x
                        </button>
                      ))}
                      <Button
                        variant="ghost"
                        size="sm"
                        onClick={() => dispatch({ type: 'scrub', cursorMs: selectedEvent.atMs })}
                        leftIcon={<Clock3 className="size-3.5" />}
                      >
                        Jump to event
                      </Button>
                    </div>
                  </div>

                  <div>
                    <div className="mb-1.5 flex flex-wrap items-center justify-between gap-2 text-[11px]">
                      <span className="num font-semibold text-text">
                        Cursor: {formatWorldTime(cursor)}
                      </span>
                      <span className="num text-text3">
                        Window {formatWorldTime(windowStart)} → {formatWorldTime(windowEnd)}
                      </span>
                    </div>
                    <div className="relative pt-1">
                      {timelinePrints.length > 0 && (
                        <div
                          aria-hidden
                          className="pointer-events-none absolute inset-x-0 top-0 h-2"
                        >
                          {timelinePrints.slice(0, 200).map((entry) => {
                            if (entry.world_time_ms < windowStart || entry.world_time_ms > windowEnd) {
                              return null
                            }
                            const percent = ((entry.world_time_ms - windowStart) / rangeSpan) * 100
                            return (
                              <span
                                key={entry.id}
                                className={cn(
                                  'absolute top-0 h-1.5 w-0.5 -translate-x-1/2 rounded-full',
                                  entry.big_print ? 'bg-gold' : 'bg-cyan/50',
                                )}
                                style={{ left: `${percent}%` }}
                              />
                            )
                          })}
                        </div>
                      )}
                      <input
                        type="range"
                        min={windowStart}
                        max={Math.max(windowStart + 1, windowEnd)}
                        step={1_000}
                        value={Math.min(windowEnd, Math.max(windowStart, cursor))}
                        onChange={(event) =>
                          dispatch({ type: 'scrub', cursorMs: Number(event.target.value) })
                        }
                        aria-label="Replay timeline scrubber"
                        className="w-full accent-cyan"
                      />
                    </div>
                    <div className="mt-1 flex flex-wrap items-center justify-between gap-2 text-[10px] text-text3">
                      <span>
                        Gold ticks = BIG PRINT · cyan ticks = prints · cursor{' '}
                        {(snapshot.progressBps / 100).toFixed(1)}%
                      </span>
                      <span className="num">
                        {snapshot.prints.length} prints · {snapshot.headlines.length} headlines ·{' '}
                        {snapshot.orders.length} own orders · {snapshot.candles.length} candles
                      </span>
                    </div>
                  </div>
                </div>
              </section>

              <div className="grid gap-4 2xl:grid-cols-[minmax(950px,1.35fr)_minmax(0,1fr)] 2xl:items-start">
                <div className="min-w-0 space-y-4">
                  <Panel
                    title="Synced price candles (close)"
                    subtitle={
                      activeSku
                        ? `${activeSku} · ${snapshot.candles.length} candles up to the cursor`
                        : 'Select an event with a related SKU to see price candles'
                    }
                    icon={<Layers className="size-4" aria-hidden />}
                    tone="cyan"
                  >
                    {activeSku ? (
                      candlesQuery.isError && candles.length === 0 ? (
                        <ErrorState
                          error={candlesQuery.error}
                          title="Candles unavailable"
                          onRetry={() => void candlesQuery.refetch()}
                          compact
                        />
                      ) : (
                        <LineChart
                          data={chartData}
                          height={250}
                          color="cyan"
                          markerT={cursor}
                          formatValue={(value) => formatUsd(value)}
                          formatTime={(value) => formatWorldTime(value)}
                          ariaLabel={`Replay price chart for ${activeSku} up to cursor ${formatWorldTime(cursor)}`}
                          emptyLabel={
                            candlesQuery.isLoading
                              ? 'Loading stored candles…'
                              : 'No candles exist for this SKU at or before the cursor.'
                          }
                        />
                      )
                    ) : (
                      <p className="rounded-card border border-dashed border-line px-3 py-6 text-center text-xs text-text3">
                        This event has no related SKU. The tape, headline and order timeline is
                        still available below — pick a market-linked event to replay price candles.
                      </p>
                    )}
                  </Panel>

                  <Panel
                    title="Book snapshot estimate"
                    subtitle="Historical order-book depth"
                    icon={<Layers className="size-4" aria-hidden />}
                  >
                    <div className="rounded-card border border-dashed border-line bg-bg/35 px-4 py-5 text-center text-xs">
                      <p className="font-display font-semibold text-text2">
                        Historical order-book snapshots are not available in v1
                      </p>
                      <p className="mx-auto mt-1.5 max-w-xl text-[11px] leading-relaxed text-text3">
                        The world snapshot stores bounded candles, Global Tape prints, news articles
                        and your own orders, but not historical book depth per tick. Replay therefore
                        shows the price, tape, headline and own-order timeline only — no synthetic
                        depth is fabricated.
                        {activeSku && (
                          <>
                            {' '}
                            You can view the current live book on the{' '}
                            <Link
                              to={`/market/${encodeURIComponent(activeSku)}`}
                              className="text-cyan hover:underline"
                            >
                              live market page
                            </Link>
                            .
                          </>
                        )}
                      </p>
                    </div>
                  </Panel>

                  <Panel
                    title="Tape prints at or before cursor"
                    subtitle={`${snapshot.prints.length} public print${snapshot.prints.length === 1 ? '' : 's'}${activeSku ? ` for ${activeSku}` : ''}`}
                    icon={<Radio className="size-4" aria-hidden />}
                  >
                    {printsQuery.isLoading && prints.length === 0 ? (
                      <SkeletonRows rows={5} />
                    ) : snapshot.prints.length === 0 ? (
                      <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                        {activeSku
                          ? 'No recorded tape prints for this SKU at or before the cursor. Scrub forward or check the tape tab.'
                          : 'Select a market-linked event to load its tape prints.'}
                      </p>
                    ) : (
                      <Table>
                        <THead>
                          <TR>
                            <TH>Time</TH>
                            <TH>Venue</TH>
                            <TH>Qty</TH>
                            <TH className="text-right">Price</TH>
                            <TH className="text-right">Value</TH>
                            <TH>Buyer → Seller</TH>
                          </TR>
                        </THead>
                        <TBody>
                          {snapshot.prints.slice(0, 80).map((entry) => (
                            <TR key={entry.id} className={cn(entry.big_print && 'bg-gold/[0.055]')}>
                              <TD className="num whitespace-nowrap text-[10px] text-text3">
                                {formatWorldTime(entry.world_time_ms)}
                              </TD>
                              <TD>
                                <div className="flex flex-wrap items-center gap-1">
                                  <Badge tone={VENUE_TONE[entry.venue] ?? 'neutral'} className="text-[9px]">
                                    {VENUE_LABEL[entry.venue] ?? entry.venue.toUpperCase()}
                                  </Badge>
                                  {entry.big_print && (
                                    <Badge tone="gold" className="text-[9px] font-bold">
                                      BIG
                                    </Badge>
                                  )}
                                </div>
                              </TD>
                              <TD className="num">{formatQty(entry.qty)}</TD>
                              <TD className="num text-right">{formatUsd(entry.unit_price_cents)}</TD>
                              <TD className="num text-right font-medium">{formatUsd(entry.gross_cents)}</TD>
                              <TD className="num max-w-[150px] truncate text-[10px] text-text3">
                                {entry.buyer_id} → {entry.seller_id}
                              </TD>
                            </TR>
                          ))}
                        </TBody>
                      </Table>
                    )}
                  </Panel>
                </div>

                <div className="min-w-0 space-y-4">
                  <Panel
                    title="Headlines at or before cursor"
                    subtitle={`${snapshot.headlines.length} stor${snapshot.headlines.length === 1 ? 'y' : 'ies'} in scope`}
                    icon={<Newspaper className="size-4" aria-hidden />}
                    tone="gold"
                  >
                    {headlinesQuery.isLoading && headlines.length === 0 ? (
                      <SkeletonRows rows={4} />
                    ) : snapshot.headlines.length === 0 ? (
                      <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                        No newsroom stories recorded at or before the cursor for this scope.
                      </p>
                    ) : (
                      <ul className="max-h-[360px] space-y-2 overflow-y-auto pr-1">
                        {snapshot.headlines.map((article) => (
                          <li key={article.id} className="rounded-card border border-line bg-bg/35 px-3 py-2 text-xs">
                            <div className="flex flex-wrap items-center gap-1.5">
                              <Badge tone={newsCategoryTone(article.category)} className="text-[9px]">
                                {newsCategoryLabel(article.category)}
                              </Badge>
                              {article.is_rumor && <Badge tone="warn" className="text-[9px]">Rumour</Badge>}
                              <span className="num text-[10px] text-text3">
                                {formatWorldTime(article.world_time_ms)}
                              </span>
                            </div>
                            <Link
                              to={`/news?article=${encodeURIComponent(article.id)}`}
                              className="mt-1 block font-display text-[11px] leading-snug font-semibold text-text hover:text-cyan"
                            >
                              {article.headline}
                            </Link>
                            <p className="mt-0.5 line-clamp-2 text-[10px] leading-relaxed text-text2">
                              {article.lead}
                            </p>
                          </li>
                        ))}
                      </ul>
                    )}
                  </Panel>

                  <Panel
                    title="Your orders at or before cursor"
                    subtitle="Own order history for this SKU (public replay never exposes other profiles' private orders)"
                    icon={<ClipboardList className="size-4" aria-hidden />}
                  >
                    {ordersQuery.isLoading && orders.length === 0 ? (
                      <SkeletonRows rows={4} />
                    ) : snapshot.orders.length === 0 ? (
                      <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                        No own orders created at or before the cursor{activeSku ? ` for ${activeSku}` : ''}.
                      </p>
                    ) : (
                      <Table>
                        <THead>
                          <TR>
                            <TH>Created</TH>
                            <TH>SKU</TH>
                            <TH>Side</TH>
                            <TH>Kind</TH>
                            <TH className="text-right">Price</TH>
                            <TH className="text-right">Filled</TH>
                            <TH>Status</TH>
                          </TR>
                        </THead>
                        <TBody>
                          {snapshot.orders.slice(0, 50).map((order) => (
                            <TR key={order.id}>
                              <TD className="num whitespace-nowrap text-[10px] text-text3">
                                {formatWorldTime(order.created_at_ms)}
                              </TD>
                              <TD className="num max-w-[120px] truncate text-[10px]">{order.sku}</TD>
                              <TD>
                                <Badge tone={order.side === 'buy' ? 'cyan' : 'gold'} className="text-[9px] uppercase">
                                  {order.side}
                                </Badge>
                              </TD>
                              <TD className="text-[11px] capitalize">{order.kind}</TD>
                              <TD className="num text-right">
                                {order.price_cents != null ? formatUsd(order.price_cents) : 'market'}
                              </TD>
                              <TD className="num text-right">
                                {order.filled_qty}/{order.qty}
                              </TD>
                              <TD>
                                <Badge
                                  tone={
                                    order.status === 'filled'
                                      ? 'profit'
                                      : order.status === 'open' || order.status === 'partially_filled'
                                        ? 'cyan'
                                        : 'neutral'
                                  }
                                  className="text-[9px]"
                                >
                                  {humanizeKey(order.status)}
                                </Badge>
                              </TD>
                            </TR>
                          ))}
                        </TBody>
                      </Table>
                    )}
                  </Panel>

                  {selectedEvent.kind === 'event' && (
                    <p className="flex items-start gap-2 rounded-card border border-line/70 bg-surface/60 px-3.5 py-2.5 text-[11px] text-text3">
                      <CalendarClock className="mt-0.5 size-3.5 shrink-0 text-gold" aria-hidden />
                      Macro/news events have no tape prints of their own here; use linked SKU chips
                      in the Newsroom article to open a market-specific replay.
                    </p>
                  )}
                  <div className="flex items-center justify-between gap-2 px-1 text-[10px] text-text3">
                    <span className="inline-flex items-center gap-1">
                      <ChevronLeft className="size-3" aria-hidden /> Select events on the left
                    </span>
                    <span className="num">Replay is purely read-only — no world state is mutated.</span>
                    <ChevronRight className="size-3" aria-hidden />
                  </div>
                </div>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  )
}
