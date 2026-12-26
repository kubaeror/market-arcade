import { useEffect, useMemo, useReducer, useRef, useState } from 'react'
import { useSearchParams } from 'react-router-dom'
import { ArrowLeft, ArrowRight, Radio } from 'lucide-react'

import { useMarketCandles, useMarketTape, useMyOrders, useMe } from '../../hooks/queries'
import { useNewsList } from '../../hooks/newsQueries'
import { useCatalogNames } from '../../hooks/useCatalogNames'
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
import { resolveSkuName } from '../../lib/itemNames'
import { ReplayEventList } from '../../components/replay/ReplayEventList'
import { ReplayPricePanels } from '../../components/replay/ReplayPricePanels'
import { ReplayPrintsPanel } from '../../components/replay/ReplayPrintsPanel'
import { ReplaySidePanels } from '../../components/replay/ReplaySidePanels'
import { ReplayTimelineControls } from '../../components/replay/ReplayTimelineControls'
import { Badge } from '../../components/ui/Badge'
import { ButtonLink } from '../../components/ui/ButtonLink'
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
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

  const replaySkus = useMemo(() => {
    const skus = new Set<string>()
    if (querySku) skus.add(querySku)
    for (const entry of [...(bigTape.data?.items ?? []), ...(auctionTape.data?.items ?? [])]) {
      skus.add(entry.sku)
    }
    for (const entry of ownTape.data?.items ?? []) skus.add(entry.sku)
    for (const article of newsQuery.data?.items ?? []) {
      for (const sku of article.related_skus ?? []) skus.add(sku)
    }
    return [...skus]
  }, [
    querySku,
    bigTape.data?.items,
    auctionTape.data?.items,
    ownTape.data?.items,
    newsQuery.data?.items,
  ])
  const catalogNames = useCatalogNames(replaySkus)

  const events = useMemo<ReplayEventOption[]>(() => {
    const base = buildReplayEvents({
      tape: [...(bigTape.data?.items ?? []), ...(auctionTape.data?.items ?? [])],
      ownTape: ownTape.data?.items ?? [],
      news: newsQuery.data?.items ?? [],
      profileId: me.data?.id,
      names: catalogNames,
    })
    const prefill: ReplayEventOption[] = []
    if (querySku) {
      const at = queryAt > 0 ? queryAt : fallbackAt
      prefill.push({
        id: `prefill-${querySku}-${at}`,
        kind: 'own_trade',
        label: `Replay ${resolveSkuName(querySku, catalogNames)}`,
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
    catalogNames,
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
  const replayNames = useMemo(() => {
    const names = new Map(catalogNames)
    if (activeSku) {
      const name = resolveSkuName(activeSku, catalogNames)
      names.set(activeSku, name)
    }
    return names
  }, [catalogNames, activeSku])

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
    <PageShell width="wide">
      <PageHeader
        hero
        icon={<Radio className="size-5" aria-hidden />}
        eyebrow="Tape Replay"
        title="Scrub the tape. Relive the print."
        subtitle={REPLAY_SCOPE_NOTE}
        badges={
          <>
            <Badge tone="info">Read-only</Badge>
            <Badge tone="lavender">Big prints · auctions · leaks · macro · own trades</Badge>
            <Badge tone="neutral">Order-book depth snapshots unavailable in v1</Badge>
          </>
        }
        actions={
          <>
            <ButtonLink
              to="/news?tab=tape"
              variant="secondary"
              size="sm"
              leftIcon={<ArrowLeft className="size-3.5" aria-hidden />}
            >
              Global Tape
            </ButtonLink>
            <ButtonLink
              to={`/news?tab=tape&sku=${encodeURIComponent(querySku)}`}
              variant="ghost"
              size="sm"
              rightIcon={<ArrowRight className="size-3.5" aria-hidden />}
            >
              Tape tab
            </ButtonLink>
          </>
        }
      />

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
                <ButtonLink to="/news?tab=tape" variant="market" size="sm">
                  Browse Global Tape
                </ButtonLink>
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
                names={replayNames}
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
                    names={replayNames}
                  />
                  <ReplayPrintsPanel
                    activeSku={activeSku}
                    printsLoading={printsQuery.isLoading && prints.length === 0}
                    snapshotPrints={snapshot.prints}
                    names={replayNames}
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
                    names={replayNames}
                  />
                </div>
              </div>
            </>
          )}
        </div>
      </div>
    </PageShell>
  )
}
