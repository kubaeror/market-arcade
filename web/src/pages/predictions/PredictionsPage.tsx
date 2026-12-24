import { useMemo } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { ChartSpline, Clock3 } from 'lucide-react'

import { useMe } from '../../hooks/queries'
import {
  usePredictionPositions,
  usePredictions,
} from '../../hooks/predictionsQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { formatSignedUsd, formatWorldTime } from '../../lib/format'
import { MarketCard } from '../../components/predictions/MarketCard'
import { PositionsPanel } from '../../components/predictions/PositionsPanel'
import { PredictionTapePanel } from '../../components/predictions/PredictionTape'
import { RulesExplainer } from '../../components/predictions/RulesExplainer'
import { SkeletonCard } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { Tabs } from '../../components/ui/Tabs'
import { buttonClasses } from '../../components/ui/buttonClasses'
import { PredictionsHero } from './PredictionsHero'
import { ResolvedMarketsSection } from './ResolvedMarketsSection'
import {
  activePredictionMarkets,
  countOpenPredictionMarkets,
  filterPredictionMarkets,
  parsePredictionTab,
  settledPredictionMarkets,
  type PredictionStatusFilter,
  type PredictionsTab,
} from './predictionPageModel'


export function PredictionsPage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const tab = parsePredictionTab(searchParams.get('tab'))
  const statusFilter = (searchParams.get('status') ?? 'all') as PredictionStatusFilter
  const worldNow = useWorldNow()
  const marketsQuery = usePredictions('all')
  const positionsQuery = usePredictionPositions(true)
  const meQuery = useMe(true)

  const setTab = (next: PredictionsTab) => {
    const params = new URLSearchParams(searchParams)
    if (next === 'markets') {
      params.delete('tab')
    } else {
      params.set('tab', next)
    }
    setSearchParams(params, { replace: true })
  }

  const setStatus = (next: 'all' | 'open' | 'closed') => {
    const params = new URLSearchParams(searchParams)
    if (next === 'all') {
      params.delete('status')
    } else {
      params.set('status', next)
    }
    setSearchParams(params, { replace: true })
  }

  const items = useMemo(() => marketsQuery.data?.items ?? [], [marketsQuery.data?.items])
  const positions = useMemo(
    () => positionsQuery.data?.items ?? [],
    [positionsQuery.data?.items],
  )
  const activeMarkets = useMemo(
    () => activePredictionMarkets(items, worldNow),
    [items, worldNow],
  )
  const settledMarkets = useMemo(
    () => settledPredictionMarkets(items, worldNow),
    [items, worldNow],
  )
  const filteredMarkets = useMemo(
    () => filterPredictionMarkets(activeMarkets, statusFilter, worldNow),
    [activeMarkets, statusFilter, worldNow],
  )

  const openCount = countOpenPredictionMarkets(activeMarkets, worldNow)
  const config = marketsQuery.data?.config
  const tape = marketsQuery.data?.prediction_tape ?? []
  const marketQuestions = useMemo(
    () => new Map(items.map((item) => [item.market_id, item.question])),
    [items],
  )
  const vaultBalance = meQuery.data?.balances.vault_cents ?? 0
  const positionValue = positionsQuery.data?.total_value_cents ?? 0
  const openPositions = positions.filter((position) => position.status === 'open').length
  const unrealized = positions
    .filter((position) => position.status === 'open')
    .reduce((sum, position) => sum + position.unrealized_pnl_cents, 0)

  if (marketsQuery.isLoading && !marketsQuery.data) {
    return (
      <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-5 lg:px-6">
        <div className="panel-surface h-40 animate-pulse" />
        <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
          {Array.from({ length: 6 }).map((_, index) => (
            <SkeletonCard key={index} />
          ))}
        </div>
      </div>
    )
  }
  if (marketsQuery.isError && !marketsQuery.data) {
    return (
      <div className="mx-auto max-w-3xl px-4 py-10">
        <ErrorState
          error={marketsQuery.error}
          title="Prediction markets unavailable"
          onRetry={() => void marketsQuery.refetch()}
        />
      </div>
    )
  }

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <PredictionsHero
        config={config}
        openCount={openCount}
        openPositions={openPositions}
        positionValue={positionValue}
        vaultBalance={vaultBalance}
      />

      <RulesExplainer config={config} />

      <div className="flex flex-wrap items-center justify-between gap-2">
        <Tabs
          ariaLabel="Predictions sections"
          value={tab}
          onChange={setTab}
          items={[
            { id: 'markets', label: 'Markets', count: activeMarkets.length },
            {
              id: 'positions',
              label: 'My positions',
              count: positions.length,
            },
            { id: 'resolved', label: 'Resolved', count: settledMarkets.length },
          ]}
        />
        <div className="flex items-center gap-2 text-[11px] text-text3">
          <Clock3 className="size-3.5" aria-hidden />
          <span className="num">World clock {formatWorldTime(worldNow)}</span>
        </div>
      </div>

      {tab === 'markets' && (
        <div className="space-y-3">
          <div className="flex flex-wrap items-center gap-1.5">
            {(['all', 'open', 'closed'] as const).map((option) => (
              <button
                key={option}
                type="button"
                onClick={() => setStatus(option)}
                aria-pressed={statusFilter === option}
                className={cn(
                  'rounded-full border px-2.5 py-1 text-[11px] font-medium capitalize transition-colors',
                  statusFilter === option
                    ? 'border-lavender-dim/40 bg-lavender-dim/12 text-lavender-dim'
                    : 'border-line bg-white/4 text-text2 hover:text-text',
                )}
              >
                {option === 'all' ? 'All markets' : option === 'open' ? 'Trading open' : 'Awaiting resolution'}
              </button>
            ))}
          </div>
          {activeMarkets.length === 0 ? (
            <EmptyState
              icon={<ChartSpline className="size-5" />}
              title="No prediction markets right now"
              description="The world director creates 3–6 active markets from event templates as the world clock advances. Advance time or check back after the next tick."
              action={
                <Link to="/news?tab=calendar" className={buttonClasses('secondary', 'sm')}>
                  View world calendar
                </Link>
              }
            />
          ) : filteredMarkets.length === 0 ? (
            <EmptyState
              title="No markets match this filter"
              description="Try another status filter or check the Resolved tab."
            />
          ) : (
            <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_340px]">
              <div className="grid gap-3 sm:grid-cols-2 2xl:grid-cols-2">
                {filteredMarkets.map((item) => (
                  <MarketCard key={item.market_id} item={item} worldNow={worldNow} />
                ))}
              </div>
              <PredictionTapePanel entries={tape} marketQuestions={marketQuestions} />
            </div>
          )}
          {activeMarkets.length > 0 && (
            <div className="xl:hidden">
              <PredictionTapePanel entries={tape} marketQuestions={marketQuestions} />
            </div>
          )}
        </div>
      )}

      {tab === 'positions' && (
        <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_340px]">
          <div className="space-y-3">
            {positionsQuery.isError && !positionsQuery.data ? (
              <ErrorState
                error={positionsQuery.error}
                title="Positions unavailable"
                onRetry={() => void positionsQuery.refetch()}
              />
            ) : (
              <PositionsPanel positions={positions} worldNow={worldNow} />
            )}
            {positions.length > 0 && (
              <p className="rounded-card border border-line bg-surface/60 px-3.5 py-2.5 text-[11px] text-text3">
                Open positions mark at current pool prices. Unrealized P&L is shown for open
                markets; settled payouts are credited to Vault Balance automatically. Total
                unrealized on open positions:{' '}
                <span className={cn('num font-medium', unrealized >= 0 ? 'text-profit' : 'text-loss')}>
                  {formatSignedUsd(unrealized)}
                </span>
                .
              </p>
            )}
          </div>
          <div className="hidden xl:block">
            <PredictionTapePanel entries={tape} marketQuestions={marketQuestions} />
          </div>
        </div>
      )}

      {tab === 'resolved' && (
        <ResolvedMarketsSection settledMarkets={settledMarkets} config={config} />
      )}
    </div>
  )
}
