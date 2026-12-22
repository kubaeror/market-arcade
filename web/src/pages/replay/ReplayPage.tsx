import { useEffect, useMemo, useReducer, useRef, useState } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { ArrowLeft, ArrowRight, Radio } from 'lucide-react'

import { useMarketCandles, useMarketTape, useMyOrders, useMe } from '../../hooks/queries'
import { useNewsList } from '../../hooks/newsQueries'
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
import { skuDisplayName } from '../../lib/skuDisplay'
import { ReplayEventList } from '../../components/replay/ReplayEventList'
import { ReplayPricePanels } from '../../components/replay/ReplayPricePanels'
import { ReplayPrintsPanel } from '../../components/replay/ReplayPrintsPanel'
import { ReplaySidePanels } from '../../components/replay/ReplaySidePanels'
import { ReplayTimelineControls } from '../../components/replay/ReplayTimelineControls'
import { Badge } from '../../components/ui/Badge'
import { buttonClasses } from '../../components/ui/buttonClasses'
import { EmptyState } from '../../components/ui/States'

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
        label: `Replay ${skuDisplayName(querySku)}`,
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
  const chartData = useMemo(
    () => snapshot.candles.map((candle) => ({ t: candle.start_ms, v: candle.close_cents })),
    [snapshot.candles],
  )
  const timelinePrints = useMemo(
    () => prints.slice().sort((a, b) => a.world_time_ms - b.world_time_ms),
    [prints],
  )

  return (
    <div className="mx-auto max-w-[1520px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(60% 120% at 4% 0%, rgba(183,167,255,0.14), transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(128,108,245,0.11), transparent 62%), linear-gradient(125deg, #221f2c 0%, #16141d 62%, #221f2c 100%)',
          }}
        />
        <div className="relative flex flex-wrap items-start justify-between gap-4 p-4 lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-lavender-dim/35 bg-lavender-dim/10 text-lavender-dim shadow-[0_0_28px_-10px_rgba(183,167,255,0.8)]">
              <Radio className="size-5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-lavender-dim/80">Tape Replay</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                Scrub the tape. Relive the print.
              </h1>
              <p className="mt-1 max-w-3xl text-xs leading-relaxed text-text2">{REPLAY_SCOPE_NOTE}</p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <Badge tone="lavender-dim">Read-only</Badge>
                <Badge tone="lavender">Big prints · auctions · leaks · macro · own trades</Badge>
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
        <ReplayEventList
          loadingEmpty={(bigTape.isLoading || newsQuery.isLoading) && events.length === 0}
          filteredEvents={filteredEvents}
          selectedEventId={state.eventId}
          kindFilter={kindFilter}
          onKindFilterChange={setKindFilter}
          onSelectEvent={selectEvent}
        />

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
              <ReplayTimelineControls
                selectedEvent={selectedEvent}
                activeSku={activeSku}
                state={state}
                snapshot={snapshot}
                timelinePrints={timelinePrints}
                onScrub={(cursorMs) => dispatch({ type: 'scrub', cursorMs })}
                onTogglePlay={() => {
                  if (state.cursorMs != null && state.windowEndMs != null && state.cursorMs >= state.windowEndMs) {
                    dispatch({ type: 'scrub', cursorMs: state.windowStartMs ?? state.cursorMs })
                  }
                  dispatch({ type: 'toggle_play' })
                }}
                onSetSpeed={(speed) => dispatch({ type: 'set_speed', speed })}
              />

              <div className="grid gap-4 2xl:grid-cols-[minmax(950px,1.35fr)_minmax(0,1fr)] 2xl:items-start">
                <div className="min-w-0 space-y-4">
                  <ReplayPricePanels
                    activeSku={activeSku}
                    candleCount={snapshot.candles.length}
                    chartData={chartData}
                    cursor={cursor}
                    candlesLoading={candlesQuery.isLoading}
                    candlesFailed={candlesQuery.isError && candles.length === 0}
                    candlesError={candlesQuery.error}
                    onRetryCandles={() => void candlesQuery.refetch()}
                  />
                  <ReplayPrintsPanel
                    activeSku={activeSku}
                    printsLoading={printsQuery.isLoading && prints.length === 0}
                    snapshotPrints={snapshot.prints}
                  />
                </div>

                <div className="min-w-0 space-y-4">
                  <ReplaySidePanels
                    activeSku={activeSku}
                    selectedEventKind={selectedEvent.kind}
                    headlinesLoading={headlinesQuery.isLoading && headlines.length === 0}
                    snapshotHeadlines={snapshot.headlines}
                    ordersLoading={ordersQuery.isLoading && orders.length === 0}
                    snapshotOrders={snapshot.orders}
                  />
                </div>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  )
}
