import { useMemo } from 'react'
import { Link, useParams } from 'react-router-dom'
import { ArrowLeft, ChevronRight, Clock3, Droplets, Gavel, Scale, TrendingUp } from 'lucide-react'

import { isApiError } from '../../api/client'
import { useMe } from '../../hooks/queries'
import { useCatalogNames } from '../../hooks/useCatalogNames'
import {
  usePredictionDetail,
  usePredictionHistory,
  usePredictionPositions,
} from '../../hooks/predictionsQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { resolveKindLabel } from '../../lib/enumLabels'
import {
  formatQty,
  formatRateBps,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import {
  formatPredictionCents,
  formatPredictionParam,
  formatPredictionPercent,
  formatSharesMicro,
  predictionOutcomeLabel,
  predictionStatusLabel,
  predictionStatusTone,
} from '../../lib/predictions'
import { MarketCardPriceSummary } from '../../components/predictions/MarketDetailParts'
import { PredictionTapeList } from '../../components/predictions/PredictionTape'
import { PredictionTradeTicket } from '../../components/predictions/PredictionTradeTicket'
import { RulesExplainer } from '../../components/predictions/RulesExplainer'
import { Badge } from '../../components/ui/Badge'
import { Panel } from '../../components/ui/Card'
import { Countdown } from '../../components/ui/Countdown'
import { LineChart } from '../../components/ui/LineChart'
import { Skeleton, SkeletonRows } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { PageShell } from '../../components/layout/PageShell'
import { ButtonLink } from '../../components/ui/ButtonLink'

export function PredictionDetailPage() {
  const { id } = useParams<{ id: string }>()
  const detailQuery = usePredictionDetail(id)
  const historyQuery = usePredictionHistory(id)
  const positionsQuery = usePredictionPositions(true)
  const meQuery = useMe(true)
  const worldNow = useWorldNow()
  const paramSkus = useMemo(() => {
    const params = detailQuery.data?.market.params
    if (!params) {
      return []
    }
    const skus: string[] = []
    for (const [key, value] of Object.entries(params)) {
      if ((key === 'sku' || key.endsWith('_sku')) && typeof value === 'string' && value.trim()) {
        skus.push(value.trim())
      }
    }
    return skus
  }, [detailQuery.data?.market.params])
  const paramNames = useCatalogNames(paramSkus)

  if (detailQuery.isLoading && !detailQuery.data) {
    return (
      <PageShell width="reading">
        <Skeleton className="h-4 w-48" />
        <div className="panel-surface space-y-3 p-5">
          <Skeleton className="h-5 w-32" />
          <Skeleton className="h-8 w-2/3" />
          <Skeleton className="h-4 w-1/2" />
        </div>
        <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_380px]">
          <div className="space-y-4">
            <Panel title="YES price history">
              <Skeleton className="h-[220px] w-full" />
            </Panel>
            <Panel title="Rules & resolver">
              <SkeletonRows rows={4} label="Loading rules…" />
            </Panel>
          </div>
          <Panel title="Trade ticket">
            <SkeletonRows rows={8} label="Loading trade ticket…" />
          </Panel>
        </div>
      </PageShell>
    )
  }

  if (detailQuery.isError || !detailQuery.data) {
    const notFound =
      isApiError(detailQuery.error) && detailQuery.error.code === 'prediction_market_not_found'
    return (
      <PageShell width="reading">
        {notFound ? (
          <EmptyState
            title="Prediction market not found"
            description="That market id does not exist in this world. It may have been mistyped or belong to an older world snapshot."
            action={
              <ButtonLink to="/predictions" variant="market" size="sm">
                Back to Predictions
              </ButtonLink>
            }
          />
        ) : (
          <ErrorState
            error={detailQuery.error}
            title="Could not load prediction market"
            onRetry={() => void detailQuery.refetch()}
          />
        )}
      </PageShell>
    )
  }

  const detail = detailQuery.data
  const market = detail.market
  const history = historyQuery.data
  const priceHistory = history?.price_history ?? market.price_history ?? []
  const tape = history?.tape ?? []
  const positions = positionsQuery.data?.items ?? []
  const vaultBalance = meQuery.data?.balances.vault_cents ?? 0
  const closed = detail.status !== 'open' || detail.close_at_ms <= worldNow
  const series = priceHistory.map((point) => ({ t: point.at_ms, v: point.price_yes_cents }))
  const myPosition = detail.my_position
  const myPositionValue = detail.my_position_value_cents ?? 0

  return (
    <PageShell width="reading">
      <nav aria-label="Breadcrumb" className="flex flex-wrap items-center gap-1.5 text-micro text-text3">
        <Link
          to="/predictions"
          className="inline-flex items-center gap-1 text-text2 transition-colors hover:text-lavender-dim"
        >
          <ArrowLeft className="size-3.5" aria-hidden /> Predictions
        </Link>
        <ChevronRight className="size-3" aria-hidden />
        <span className="text-text2">{humanizeKey(detail.category || 'event')}</span>
        <ChevronRight className="size-3" aria-hidden />
        <span className="num truncate text-text3">{detail.market_id}</span>
      </nav>

      <section className="hero-surface panel-surface relative overflow-hidden">
        <div className="relative grid gap-5 p-4 lg:grid-cols-[minmax(0,1fr)_320px] lg:p-5">
          <div>
            <div className="flex flex-wrap items-center gap-1.5">
              <Badge tone="lavender">{humanizeKey(detail.category || 'event')}</Badge>
              <Badge tone={predictionStatusTone(detail.status)} dot>
                {predictionStatusLabel(detail.status)}
              </Badge>
              <span className="num rounded-full border border-line bg-bg/50 px-2 py-0.5 text-micro text-text3">
                resolve kind: {resolveKindLabel(market.resolve_kind)}
              </span>
            </div>
            <h1 className="mt-2.5 font-display text-xl leading-snug font-bold tracking-tight text-text sm:text-2xl">
              {detail.question}
            </h1>
            {market.description && (
              <p className="mt-2 max-w-3xl text-xs leading-relaxed text-text2">{market.description}</p>
            )}
            <div className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-1.5 text-micro text-text3">
              <span className="inline-flex items-center gap-1.5">
                <Clock3 className="size-3.5" aria-hidden />
                Closes {formatWorldTime(detail.close_at_ms)}
                {!closed && (
                  <Countdown targetMs={detail.close_at_ms} nowMs={worldNow} className="font-semibold text-text" />
                )}
              </span>
              <span>Resolves {formatWorldTime(detail.resolve_at_ms)}</span>
              <span className="inline-flex items-center gap-1.5">
                <Droplets className="size-3.5" aria-hidden /> Pool {formatUsd(market.pool_cash_cents)}
              </span>
              <span className="inline-flex items-center gap-1.5">
                <TrendingUp className="size-3.5" aria-hidden /> Volume {formatUsd(detail.total_volume_cents)}
              </span>
            </div>
            {(myPositionValue > 0 || (myPosition && (myPosition.yes_micro > 0 || myPosition.no_micro > 0))) && (
              <div className="mt-3 flex flex-wrap items-center gap-2 rounded-card border border-line bg-bg/45 px-3 py-2 text-micro">
                <span className="text-text3">Your position:</span>
                {myPosition && myPosition.yes_micro > 0 && (
                  <Badge tone="profit" mono>
                    {formatSharesMicro(myPosition.yes_micro)} YES
                  </Badge>
                )}
                {myPosition && myPosition.no_micro > 0 && (
                  <Badge tone="loss" mono>
                    {formatSharesMicro(myPosition.no_micro)} NO
                  </Badge>
                )}
                <span className="num text-text2">mark {formatUsd(myPositionValue)}</span>
                {myPosition && myPosition.realized_pnl_cents !== 0 && (
                  <span className="num text-text3">
                    realized {formatUsd(myPosition.realized_pnl_cents)}
                  </span>
                )}
              </div>
            )}
          </div>
          <MarketCardPriceSummary
            yesCents={detail.price_yes_cents}
            noCents={detail.price_no_cents}
            status={detail.status}
            outcome={market.resolved_outcome}
            resolutionDetail={market.resolution_detail}
          />
        </div>
      </section>

      {detail.status === 'resolved' || detail.status === 'void' ? (
        <section className="rounded-panel border border-lavender/25 bg-lavender/[0.05] px-4 py-3 text-xs text-text2">
          <p className="font-display text-sm font-semibold text-lavender">
            {predictionOutcomeLabel(detail.status, market.resolved_outcome)}
          </p>
          <p className="mt-1">
            {market.resolution_detail ||
              'This market resolved deterministically from world state. Winning shares paid 100¢; losing shares 0¢.'}
          </p>
          <p className="num mt-1 text-micro text-text3">
            Resolved {formatWorldTime(market.resolved_at_ms ?? detail.resolve_at_ms)} · total payout{' '}
            {formatUsd(market.total_payout_cents)} · YES price at resolution{' '}
            {formatPredictionPercent(market.last_price_cents)}
          </p>
        </section>
      ) : null}

      <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_380px] lg:items-start">
        <div className="space-y-4">
          <Panel
            title="YES price history"
            subtitle={`${priceHistory.length} recorded points · prices in cents = implied probability`}
            icon={<TrendingUp className="size-4" aria-hidden />}
            tone="lavender-dim"
          >
            <LineChart
              data={series}
              height={240}
              color="lavender"
              formatValue={(value) => `${Math.round(value)}¢`}
              formatTime={(value) => formatWorldTime(value)}
              ariaLabel={`YES price history, latest ${formatPredictionCents(detail.price_yes_cents)} per share`}
              emptyLabel="No price points recorded yet — the first trade or tick will print history."
            />
          </Panel>

          <div className="grid gap-4 md:grid-cols-2">
            <Panel title="Pool & liquidity" icon={<Droplets className="size-4" aria-hidden />}>
              <dl className="space-y-2 text-xs">
                <InfoRow label="YES pool reserve" value={`${formatSharesMicro(market.yes_reserve_micro)} shares`} />
                <InfoRow label="NO pool reserve" value={`${formatSharesMicro(market.no_reserve_micro)} shares`} />
                <InfoRow label="Pool cash" value={formatUsd(market.pool_cash_cents)} />
                <InfoRow label="House bankroll earmarked" value={formatUsd(market.house_bankroll_cents)} />
                <InfoRow label="Total volume" value={formatUsd(detail.total_volume_cents)} />
                <InfoRow label="Total fees" value={formatUsd(market.total_fees_cents)} />
                <InfoRow label="Trade count" value={formatQty(market.trade_count)} />
                <InfoRow label="Trading fee" value={formatRateBps(market.fee_bps)} />
                <InfoRow label="Last YES price" value={formatPredictionCents(market.last_price_cents)} />
              </dl>
              <p className="mt-3 text-micro leading-relaxed text-text3">
                Prices are bounded between 1¢ and 99¢. The CPMM pool sets YES and NO prices; NO
                price is the complement of YES. Payouts are capped by the market payout limit and
                house bankroll.
              </p>
            </Panel>

            <Panel title="Rules & resolver" icon={<Gavel className="size-4" aria-hidden />}>
              <div className="space-y-2.5 text-xs leading-relaxed text-text2">
                {market.rules ? (
                  <p>{market.rules}</p>
                ) : (
                  <p>
                    This market resolves from deterministic world state at the resolve time. The
                    resolver outcome is recorded permanently when the resolution tick runs.
                  </p>
                )}
                <div className="rounded-card border border-line bg-bg/45 px-3 py-2 text-micro text-text3">
                  <p className="font-medium text-text2">Resolver explanation</p>
                  <p className="mt-1">
                    Resolver kind: <span className="text-text">{resolveKindLabel(market.resolve_kind)}</span>.
                    The world engine snapshots resolver targets when the market is created, so the
                    question text and resolution criteria cannot be changed after trading opens.
                  </p>
                  {market.resolved_outcome != null && (
                    <p className="mt-1">
                      Final outcome: <strong className="text-text">{market.resolved_outcome ? 'YES' : 'NO'}</strong>
                      {market.resolution_detail ? ` — ${market.resolution_detail}` : ''}
                    </p>
                  )}
                  {market.observed_yes && market.status === 'closed' && (
                    <p className="mt-1 text-warn">
                      Observation window recorded YES before close; final settlement runs at resolve time.
                    </p>
                  )}
                </div>
                {market.params && Object.keys(market.params).length > 0 && (
                  <div className="flex flex-wrap gap-1.5">
                    {Object.entries(market.params)
                      .map(([key, value]) => [key, formatPredictionParam(key, value, paramNames)] as const)
                      .filter(([, value]) => value != null)
                      .slice(0, 8)
                      .map(([key, value]) => (
                        <Badge key={key} tone="outline" mono>
                          {humanizeKey(key)}: {value}
                        </Badge>
                      ))}
                  </div>
                )}
                <div className="flex items-center gap-1.5 text-micro text-text3">
                  <Scale className="size-3.5" aria-hidden /> No shorting, no leverage — long YES/NO shares only.
                </div>
              </div>
            </Panel>
          </div>

          <Panel
            title="Market tape"
            subtitle="Trades and settlements for this market"
            icon={<Gavel className="size-4" aria-hidden />}
          >
            <PredictionTapeList
              entries={tape}
              marketQuestions={new Map([[detail.market_id, detail.question]])}
            />
          </Panel>

          <RulesExplainer />
        </div>

        <div className="lg:sticky lg:top-[var(--shell-sticky-top)]">
          <PredictionTradeTicket
            detail={detail}
            positions={positions}
            vaultBalanceCents={vaultBalance}
            worldNow={worldNow}
          />
          <p className="mt-2 px-1 text-micro leading-relaxed text-text3">
            Trades are final once confirmed and settle in Vault Balance. Positions and open orders
            on this market are not shown on the public skin Global Tape.
          </p>
        </div>
      </div>
    </PageShell>
  )
}

function InfoRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-3 border-b border-line/60 pb-1.5 last:border-0">
      <dt className="text-text3">{label}</dt>
      <dd className="num font-medium text-text">{value}</dd>
    </div>
  )
}
