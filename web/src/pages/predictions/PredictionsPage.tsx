import { useMemo, type ReactNode } from 'react'
import { Link, useSearchParams } from 'react-router-dom'
import { ChartSpline, CheckCircle2, Clock3, Layers, Wallet } from 'lucide-react'

import type { PredictionMarketItem } from '../../api/types'
import { useMe } from '../../hooks/queries'
import {
  usePredictionPositions,
  usePredictions,
} from '../../hooks/predictionsQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { formatPredictionCents } from '../../lib/predictions'
import {
  formatPredictionPercent,
  predictionOutcomeLabel,
  predictionStatusTone,
} from '../../lib/predictions'
import { MarketCard } from '../../components/predictions/MarketCard'
import { PositionsPanel } from '../../components/predictions/PositionsPanel'
import { PredictionTapePanel } from '../../components/predictions/PredictionTape'
import { RulesExplainer } from '../../components/predictions/RulesExplainer'
import { Badge } from '../../components/ui/Badge'
import { SkeletonCard } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { Tabs } from '../../components/ui/Tabs'
import { buttonClasses } from '../../components/ui/buttonClasses'

type PredictionsTab = 'markets' | 'positions' | 'resolved'

function parseTab(raw: string | null): PredictionsTab {
  return raw === 'positions' || raw === 'resolved' ? raw : 'markets'
}

function marketPhase(item: PredictionMarketItem, worldNow: number): 'open' | 'closed' | 'settled' {
  if (item.status === 'resolved' || item.status === 'void') {
    return 'settled'
  }
  if (item.status === 'closed' || item.close_at_ms <= worldNow) {
    return 'closed'
  }
  return 'open'
}

export function PredictionsPage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const tab = parseTab(searchParams.get('tab'))
  const statusFilter = (searchParams.get('status') ?? 'all') as 'all' | 'open' | 'closed'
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
    () => items.filter((item) => marketPhase(item, worldNow) !== 'settled'),
    [items, worldNow],
  )
  const settledMarkets = useMemo(
    () =>
      items
        .filter((item) => marketPhase(item, worldNow) === 'settled')
        .sort((a, b) => b.resolve_at_ms - a.resolve_at_ms),
    [items, worldNow],
  )
  const filteredMarkets = useMemo(() => {
    const list = activeMarkets.filter((item) => {
      const phase = marketPhase(item, worldNow)
      if (statusFilter === 'all') {
        return true
      }
      return phase === statusFilter
    })
    return list.sort((a, b) => {
      const rank = (item: PredictionMarketItem) =>
        marketPhase(item, worldNow) === 'open' ? 0 : 1
      return rank(a) - rank(b) || a.close_at_ms - b.close_at_ms || a.market_id.localeCompare(b.market_id)
    })
  }, [activeMarkets, statusFilter, worldNow])

  const openCount = activeMarkets.filter((item) => marketPhase(item, worldNow) === 'open').length
  const config = marketsQuery.data?.config
  const tape = marketsQuery.data?.prediction_tape ?? []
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
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(65% 120% at 4% 0%, rgba(183,167,255,0.16), transparent 58%), radial-gradient(60% 110% at 96% 0%, rgba(38,255,133,0.12), transparent 62%), linear-gradient(125deg, #221f2c 0%, #16141d 62%, #221f2c 100%)',
          }}
        />
        <div className="relative grid gap-4 p-4 lg:grid-cols-[minmax(0,1fr)_420px] lg:items-center lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-lavender-dim/35 bg-lavender-dim/10 text-lavender-dim shadow-[0_0_28px_-10px_rgba(183,167,255,0.8)]">
              <ChartSpline className="size-5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-lavender-dim/80">Vault Predictions</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                Trade world outcomes, settled in Vault Balance.
              </h1>
              <p className="mt-1 max-w-2xl text-xs leading-relaxed text-text2">
                Binary YES/NO markets on verifiable world events — regime shifts, vault intake,
                Armory rotations, market prices, rivals and leagues. A CPMM pool prices each side
                between 1¢ and 99¢; every trade is server-priced and deterministic.
              </p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                <Badge tone="lavender-dim" mono>
                  {config ? `${(config.fee_bps / 100).toFixed(2)}% fee` : '1.00% fee'}
                </Badge>
                <Badge tone="lavender">Settled in Vault Balance</Badge>
                <Badge tone="neutral">Separate Prediction Tape</Badge>
              </div>
            </div>
          </div>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <HeroStat label="Open markets" value={String(openCount)} icon={<Layers className="size-3.5" />} />
            <HeroStat label="Your positions" value={String(openPositions)} icon={<ChartSpline className="size-3.5" />} />
            <HeroStat
              label="Position value"
              value={formatUsd(positionValue)}
              icon={<Wallet className="size-3.5" />}
            />
            <HeroStat
              label="Vault Balance"
              value={formatUsd(vaultBalance)}
              icon={<Wallet className="size-3.5" />}
              tone="lavender"
            />
          </div>
        </div>
      </section>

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
              <PredictionTapePanel entries={tape} />
            </div>
          )}
          {activeMarkets.length > 0 && (
            <div className="xl:hidden">
              <PredictionTapePanel entries={tape} />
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
                  {unrealized >= 0 ? '+' : '-'}${Math.abs(unrealized / 100).toFixed(2)}
                </span>
                .
              </p>
            )}
          </div>
          <div className="hidden xl:block">
            <PredictionTapePanel entries={tape} />
          </div>
        </div>
      )}

      {tab === 'resolved' && (
        <section className="panel-surface overflow-hidden">
          <header className="flex items-center gap-2 border-b border-line px-4 py-3">
            <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-profit">
              <CheckCircle2 className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Resolved history</h2>
              <p className="text-[11px] text-text3">
                Deterministic outcomes and void fallbacks — winning shares paid 100¢; void pays{' '}
                {config ? `${formatUsd(config.void_payout_cents)} / share` : 'the configured payout'}.
              </p>
            </div>
          </header>
          {settledMarkets.length === 0 ? (
            <div className="p-4">
              <EmptyState
                icon={<CheckCircle2 className="size-5" />}
                title="Nothing resolved yet"
                description="Markets settle automatically at their resolve time from world state. Outcomes and payouts will be listed here."
              />
            </div>
          ) : (
            <ul className="divide-y divide-line/70">
              {settledMarkets.map((item) => {
                const market = item.market
                const isVoid = item.status === 'void'
                return (
                  <li key={item.market_id} className="p-4">
                    <div className="flex flex-wrap items-start justify-between gap-3">
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <Badge tone="lavender">{humanizeKey(item.category || 'event')}</Badge>
                          <Badge tone={predictionStatusTone(item.status)}>
                            {isVoid
                              ? config
                                ? `Void · ${formatPredictionCents(config.void_payout_cents)} / share`
                                : 'Void'
                              : 'Resolved'}
                          </Badge>
                          <Link
                            to={`/predictions/${encodeURIComponent(item.market_id)}`}
                            className="font-display text-sm font-semibold text-text hover:text-lavender-dim"
                          >
                            {item.question}
                          </Link>
                        </div>
                        <p className="mt-1.5 text-xs text-text2">
                          {predictionOutcomeLabel(item.status, market.resolved_outcome, config?.void_payout_cents)}
                          {market.resolution_detail ? ` — ${market.resolution_detail}` : ''}
                        </p>
                        <p className="num mt-1 text-[10px] text-text3">
                          {item.market_id} · closed {formatWorldTime(market.close_at_ms)} · resolved{' '}
                          {formatWorldTime(market.resolved_at_ms ?? item.resolve_at_ms)}
                        </p>
                      </div>
                      <div className="grid shrink-0 grid-cols-3 gap-2 text-right text-[11px]">
                        <div className="rounded-lg border border-line bg-bg/45 px-2.5 py-1.5">
                          <p className="text-[9px] tracking-wide text-text3 uppercase">Outcome</p>
                          <p
                            className={cn(
                              'num mt-0.5 font-semibold',
                              isVoid
                                ? 'text-warn'
                                : market.resolved_outcome
                                  ? 'text-profit'
                                  : 'text-loss',
                            )}
                          >
                            {isVoid ? 'VOID' : market.resolved_outcome ? 'YES' : 'NO'}
                          </p>
                        </div>
                        <div className="rounded-lg border border-line bg-bg/45 px-2.5 py-1.5">
                          <p className="text-[9px] tracking-wide text-text3 uppercase">Final YES</p>
                          <p className="num mt-0.5 font-semibold text-text">
                            {formatPredictionPercent(item.price_yes_cents)}
                          </p>
                        </div>
                        <div className="rounded-lg border border-line bg-bg/45 px-2.5 py-1.5">
                          <p className="text-[9px] tracking-wide text-text3 uppercase">Payout</p>
                          <p className="num mt-0.5 font-semibold text-text">
                            {formatUsd(market.total_payout_cents)}
                          </p>
                        </div>
                      </div>
                    </div>
                  </li>
                )
              })}
            </ul>
          )}
        </section>
      )}
    </div>
  )
}

function HeroStat({
  label,
  value,
  icon,
  tone = 'default',
}: {
  label: string
  value: string
  icon: ReactNode
  tone?: 'default' | 'lavender'
}) {
  return (
    <div className="rounded-card border border-line bg-bg/45 px-3 py-2.5">
      <p className="flex items-center gap-1 text-[9px] tracking-wide text-text3 uppercase">
        <span className={tone === 'lavender' ? 'text-lavender' : 'text-lavender-dim'}>{icon}</span> {label}
      </p>
      <p
        className={cn(
          'num mt-1 text-sm font-semibold',
          tone === 'lavender' ? 'text-lavender' : 'text-text',
        )}
      >
        {value}
      </p>
    </div>
  )
}
