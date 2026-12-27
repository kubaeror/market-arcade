import { useEffect, useMemo, useState, type CSSProperties } from 'react'
import { Link, useParams } from 'react-router-dom'
import { ArrowLeft, ExternalLink, Gamepad2, Package, RefreshCw, Sparkles, Star } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type { OpenCaseResponse } from '../../api/games'
import {
  useGameCase,
  useGamePreferences,
  useOpenGameCase,
  useToggleFavoriteGameCase,
} from '../../hooks/gamesQueries'
import { useMe } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { PageShell } from '../../components/layout/PageShell'
import {
  isAmbiguousGameMutationError,
  pendingRequestAfterError,
  resolveGameRequest,
  type PendingGameRequest,
} from '../../lib/gameRequests'
import { prefersReducedMotion } from '../../lib/gameReplay'
import {
  gameFamilyLabel,
  gamePoolLabel,
  gameRarityLabel,
  gameUnavailableReasonLabel,
} from '../../lib/gameFilters'
import { formatPercentBps, formatUsd } from '../../lib/format'
import { GameCaseOddsTable } from '../../components/games/GameCaseOddsTable'
import { GameCaseOpenPanel } from '../../components/games/GameCaseOpenPanel'
import { GameEvCalculator } from '../../components/games/GameEvCalculator'
import { GameOpeningReel } from '../../components/games/GameOpeningReel'
import { GameOutcomeGrid } from '../../components/games/GameOutcomeGrid'
import { GameAutoSellSummary } from '../../components/games/GameAutoSellSummary'
import { GamePreferencesPanel } from '../../components/games/GamePreferencesPanel'
import { GameResultActions } from '../../components/games/GameResultActions'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { Skeleton } from '../../components/ui/Skeleton'
import { ErrorState } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'

/** Game case detail: explicit drop table, read-only EV/RTP calculator,
 * bounded bulk quantity picker and chunked/reduced-motion-safe reveal with
 * idempotent opens and quick repeat actions. */
export function GameCaseDetailPage() {
  const { caseId } = useParams<{ caseId: string }>()
  const detailQuery = useGameCase(caseId)
  const preferencesQuery = useGamePreferences(true)
  const meQuery = useMe(true)
  const openCase = useOpenGameCase()
  const toggleFavorite = useToggleFavoriteGameCase()
  const toast = useToast()

  const [qty, setQty] = useState(1)
  const [pending, setPending] = useState<PendingGameRequest<{ qty: number }> | null>(null)
  const [submitting, setSubmitting] = useState(false)
  const [openError, setOpenError] = useState<unknown>(null)
  const [result, setResult] = useState<OpenCaseResponse | null>(null)
  const [lastQty, setLastQty] = useState<number | null>(null)
  const [skippedRecordId, setSkippedRecordId] = useState<string | null>(null)
  const [reveal, setReveal] = useState<{ recordId: string; count: number } | null>(null)

  const detail = detailQuery.data
  const card = detail?.card
  const dropTable = useMemo(() => detail?.drop_table ?? [], [detail?.drop_table])
  const dropSkus = useMemo(() => dropTable.map((entry) => entry.sku), [dropTable])
  const dropLookup = useSkuLookup(dropSkus)

  const outcomes = useMemo(() => result?.outcomes ?? [], [result?.outcomes])
  const outcomeSkus = useMemo(
    () => [...new Set(outcomes.map((outcome) => outcome.sku))],
    [outcomes],
  )
  const outcomeLookup = useSkuLookup(outcomeSkus)

  const instantResolve = preferencesQuery.data?.instant_resolve ?? false
  const reducedMotion = prefersReducedMotion()
  const resultId = result?.record_id ?? ''
  const totalOutcomes = outcomes.length
  const animateReveal = Boolean(result) && !instantResolve && !reducedMotion && skippedRecordId !== resultId
  const chunkSize = Math.max(1, Math.ceil(totalOutcomes / 10))
  const initialRevealed = animateReveal ? Math.min(totalOutcomes, chunkSize) : totalOutcomes
  const revealedCount = reveal?.recordId === resultId ? reveal.count : initialRevealed

  useEffect(() => {
    if (!result || !animateReveal || totalOutcomes <= 0) {
      return
    }
    const id = result.record_id
    const timer = window.setInterval(() => {
      setReveal((current) => {
        const base = current?.recordId === id ? current.count : Math.min(totalOutcomes, chunkSize)
        return { recordId: id, count: Math.min(totalOutcomes, base + chunkSize) }
      })
    }, 1_200)
    return () => window.clearInterval(timer)
  }, [result, animateReveal, totalOutcomes, chunkSize])

  const performOpen = async (targetQty: number) => {
    if (!card || submitting || !Number.isFinite(targetQty)) {
      return
    }
    const body = { qty: Math.min(100, Math.max(1, Math.round(targetQty))) }
    const request = resolveGameRequest(pending, body)
    setPending(request)
    setOpenError(null)
    setSubmitting(true)
    try {
      const response = await openCase.mutateAsync({
        caseId: card.id,
        body: request.body,
        idempotencyKey: request.key,
      })
      setResult(response)
      setLastQty(request.body.qty)
      setPending(null)
      setSkippedRecordId(null)
      setReveal(null)
    } catch (error) {
      setOpenError(error)
      setPending(pendingRequestAfterError(request, error))
    } finally {
      setSubmitting(false)
    }
  }

  const changeQty = (next: number) => {
    setQty(next)
    setPending(null)
    setOpenError(null)
  }

  const retryOpen =
    openError != null && isAmbiguousGameMutationError(openError)
      ? () => {
          void performOpen(qty)
        }
      : null

  if (detailQuery.isLoading && !detail) {
    return (
      <PageShell width="wide" className="games-theme">
        <Skeleton className="h-5 w-40" />
        <div className="games-panel games-panel-glow space-y-3 p-5">
          <Skeleton className="h-8 w-72" />
          <Skeleton className="h-4 w-96 max-w-full" />
          <Skeleton className="h-28 w-full" />
        </div>
        <Skeleton className="h-64 w-full rounded-panel" />
      </PageShell>
    )
  }

  if (detailQuery.isError && !detail) {
    return (
      <PageShell width="wide" className="games-theme">
        <Link
          to="/games/cases"
          className="inline-flex h-8 w-fit items-center gap-1.5 rounded-full border border-game-line bg-game-panel/70 px-3 text-xs font-semibold text-game-cyan transition-colors hover:border-game-line-strong hover:text-white"
        >
          <ArrowLeft className="size-3.5" aria-hidden /> Case browser
        </Link>
        <ErrorState
          className="games-panel"
          error={detailQuery.error}
          title={
            isApiError(detailQuery.error) && detailQuery.error.code === 'game_case_not_found'
              ? 'Game case not found'
              : 'Could not load this game case'
          }
          onRetry={() => void detailQuery.refetch()}
        />
      </PageShell>
    )
  }

  if (!card) {
    return null
  }

  const vaultCents = meQuery.data?.balances.vault_cents ?? null
  const lockLabel = gameUnavailableReasonLabel(card.unavailable_reason)
  const totalCost = qty * card.price_cents
  const accent = card.theme.accent || '#806cf5'
  const firstOutcome = outcomes[0]
  const favoriteIds = preferencesQuery.data?.favorite_case_ids ?? []
  const isFavorite = favoriteIds.includes(card.id)
  const toggleCaseFavorite = () => {
    if (!preferencesQuery.data || toggleFavorite.isPending) {
      return
    }
    if (!isFavorite && favoriteIds.length >= 50) {
      toast.error('You can favorite at most 50 cases.', 'Favorites full')
      return
    }
    toggleFavorite.mutate(
      {
        caseId: card.id,
        favorite: !isFavorite,
        currentFavoriteIds: favoriteIds,
      },
      {
        onError: (error) => toast.error(errorMessage(error), 'Favorite update failed'),
      },
    )
  }

  return (
    <PageShell width="wide" className="games-theme">
      <nav aria-label="Breadcrumb" className="flex flex-wrap items-center gap-1.5 text-[11px] text-text3">
        <Link to="/games" className="inline-flex items-center gap-1 text-text2 hover:text-game-cyan">
          <ArrowLeft className="size-3.5" aria-hidden /> Games
        </Link>
        <span aria-hidden>·</span>
        <Link to="/games/cases" className="text-text2 hover:text-game-cyan">
          Cases
        </Link>
        <span aria-hidden>·</span>
        <span className="truncate text-text2">{card.name}</span>
      </nav>

      <section
        data-testid="game-case-detail-card"
        data-case-id={card.id}
        className="games-card games-card-accent games-panel-glow relative min-w-0 overflow-hidden rounded-panel border border-line-strong bg-surface p-4 shadow-card lg:p-5"
        style={{ '--games-accent': accent } as CSSProperties}
      >
        <div className="relative z-[2] flex flex-col gap-4 lg:flex-row lg:items-start lg:justify-between">
          <div className="min-w-0 max-w-3xl">
            <div className="flex flex-wrap items-center gap-2.5">
              <span
                className="games-art-stage flex size-11 items-center justify-center rounded-xl border border-white/10 bg-black/25"
                style={{ color: accent }}
              >
                <Gamepad2 className="size-5" aria-hidden />
              </span>
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <h1 className="games-title text-2xl font-extrabold tracking-tight sm:text-3xl">
                    {card.name}
                  </h1>
                  {preferencesQuery.data && (
                    <button
                      type="button"
                      data-testid="game-detail-favorite"
                      aria-pressed={isFavorite}
                      aria-label={
                        isFavorite
                          ? `Remove ${card.name} from favorites`
                          : `Add ${card.name} to favorites`
                      }
                      disabled={toggleFavorite.isPending}
                      onClick={toggleCaseFavorite}
                      className={`flex size-8 items-center justify-center rounded-lg border transition-all disabled:opacity-50 ${
                        isFavorite
                          ? 'border-game-gold/60 bg-game-gold/10 text-game-gold shadow-[0_0_16px_-4px_rgba(255,209,102,0.7)]'
                          : 'border-game-line bg-game-bg/45 text-text2 hover:border-game-gold/55 hover:text-game-gold'
                      }`}
                    >
                      <Star className="size-4" fill={isFavorite ? 'currentColor' : 'none'} aria-hidden />
                    </button>
                  )}
                </div>
                <p className="num text-[11px] text-text3">{card.id}</p>
              </div>
            </div>
            <p className="mt-3 text-xs leading-relaxed text-text2">{card.description}</p>
            <div className="mt-3 flex flex-wrap items-center gap-1.5">
              <Badge tone="info" data-tone="info" className="games-chip">
                {gameRarityLabel(card.rarity)}
              </Badge>
              <Badge tone="outline" data-tone="outline" className="games-chip">
                {gameFamilyLabel(card.family)}
              </Badge>
              <Badge tone="neutral" data-tone="outline" className="games-chip">
                {gamePoolLabel(card.pool_type)}
              </Badge>
              <Badge tone="lavender" mono data-tone="lavender" className="games-chip">
                Top {formatPercentBps(card.top_chance_bps, { signed: false })}
              </Badge>
              {card.season_id && (
                <Badge tone="info" data-tone="info" className="games-chip">
                  Season: {card.season_id}
                </Badge>
              )}
              {card.event_tag && (
                <Badge tone="warn" data-tone="warn" className="games-chip">
                  Event: {card.event_tag}
                </Badge>
              )}
              {card.available ? (
                <Badge tone="profit" data-tone="profit" className="games-chip">
                  Available
                </Badge>
              ) : (
                <Badge tone="warn" data-tone="warn" className="games-chip">
                  {lockLabel || 'Unavailable'}
                </Badge>
              )}
            </div>
            {card.tags.length > 0 && (
              <p className="mt-2 text-[10px] text-text3">Tags: {card.tags.join(' · ')}</p>
            )}
          </div>

          <dl className="grid w-full max-w-xl shrink-0 grid-cols-2 gap-2 text-xs sm:grid-cols-3">
            <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Price per open</dt>
              <dd className="num mt-0.5 text-base font-bold text-game-cyan">
                {formatUsd(card.price_cents)}
              </dd>
            </div>
            <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Reference EV / RTP</dt>
              <dd className="num mt-0.5 font-semibold text-text2">
                {formatUsd(card.reference_ev_cents)} ·{' '}
                {formatPercentBps(card.reference_rtp_bps, { signed: false })}
              </dd>
            </div>
            <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
              <dt className="text-[10px] tracking-wide text-text3 uppercase">Live EV / RTP</dt>
              <dd className="num mt-0.5 font-semibold text-game-cyan">
                {formatUsd(card.live_ev_cents)} ·{' '}
                {formatPercentBps(card.live_rtp_bps, { signed: false })}
              </dd>
            </div>
          </dl>
        </div>
      </section>

      <div className="grid items-start gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(320px,360px)]">
        <div className="min-w-0 space-y-4">
          <section className="min-w-0 space-y-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="font-display text-sm font-semibold text-white">
                Explicit drop table
              </h2>
              <span className="num text-[11px] text-text3">
                {dropTable.length} entries · probabilities sum to 100.00%
              </span>
            </div>
            <GameCaseOddsTable entries={dropTable} lookup={dropLookup} />
          </section>

          {result && (
            <section
              data-testid="game-open-result"
              aria-label="Case opening results"
              className="games-panel games-panel-glow min-w-0 space-y-3 rounded-panel border border-line bg-surface p-4 shadow-card"
            >
              <div className="flex flex-wrap items-start justify-between gap-2">
                <div>
                  <h2 className="flex items-center gap-2 font-display text-base font-semibold text-white">
                    <Sparkles className="size-4 text-game-cyan" aria-hidden />
                    Opened {result.qty} case{result.qty === 1 ? '' : 's'} · {card.name}
                  </h2>
                  <p className="mt-1 text-[11px] text-text3">{result.message}</p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  {revealedCount < totalOutcomes && (
                    <Button
                      variant="secondary"
                      size="xs"
                      className="games-secondary"
                      onClick={() => setSkippedRecordId(result.record_id)}
                    >
                      Skip reveal
                    </Button>
                  )}
                  <Button
                    variant="secondary"
                    size="xs"
                    className="games-secondary"
                    disabled={submitting}
                    onClick={() => void performOpen(qty)}
                    leftIcon={<RefreshCw className="size-3" />}
                  >
                    Open again
                  </Button>
                  <Button
                    variant="primary"
                    size="xs"
                    className="games-cta-cool"
                    disabled={submitting}
                    onClick={() => void performOpen(lastQty ?? qty)}
                    leftIcon={<RefreshCw className="size-3" />}
                  >
                    Repeat last ×{lastQty ?? qty}
                  </Button>
                </div>
              </div>

              <div className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-4">
                <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
                  <p className="text-[10px] tracking-wide text-text3 uppercase">Total cost</p>
                  <p className="num mt-0.5 font-semibold text-text">
                    {formatUsd(result.total_cost_cents)}
                  </p>
                </div>
                <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
                  <p className="text-[10px] tracking-wide text-text3 uppercase">
                    Estimated prizes
                  </p>
                  <p className="num mt-0.5 font-semibold text-game-win">
                    {formatUsd(result.total_estimated_value_cents)}
                  </p>
                </div>
                <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
                  <p className="text-[10px] tracking-wide text-text3 uppercase">Best outcome</p>
                  <p className="num mt-0.5 font-semibold text-game-gold">
                    {formatUsd(result.best_value_cents)}
                  </p>
                </div>
                <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
                  <p className="text-[10px] tracking-wide text-text3 uppercase">Big pulls</p>
                  <p className="num mt-0.5 font-semibold text-text">{result.big_pull_count}</p>
                </div>
              </div>

              <div role="status" className="sr-only">
                {revealedCount} of {totalOutcomes} outcomes revealed
              </div>
              <GameOpeningReel
                outcomes={outcomes}
                lookup={outcomeLookup}
                revealedCount={revealedCount}
                animated={animateReveal}
              />
              <GameOutcomeGrid
                outcomes={outcomes}
                lookup={outcomeLookup}
                revealedCount={revealedCount}
                compact
              />

              <div
                data-testid="game-result-actions-slot"
                className="space-y-2.5"
              >
                <GameAutoSellSummary
                  autoSell={result.auto_sell}
                  nameForSku={(sku) => outcomeLookup.get(sku)?.name}
                />
                <GameResultActions
                  key={result.record_id}
                  outcomes={result.outcomes.map((outcome) => ({
                    kind: outcome.kind,
                    item_id: outcome.item_id,
                    sku: outcome.sku,
                    display_name: outcome.display_name,
                    estimated_value_cents: outcome.estimated_value_cents,
                    roll_bps: outcome.roll_bps,
                    float_micro: outcome.float_micro,
                    pattern_tier: outcome.pattern_tier,
                    pattern_seed: outcome.pattern_seed,
                  }))}
                  thresholdDefault={preferencesQuery.data?.auto_sell_threshold_cents ?? null}
                  worldTimeMs={result.world_time_ms}
                  nameForSku={(sku) => outcomeLookup.get(sku)?.name}
                  autoSell={result.auto_sell}
                />
                <div className="flex flex-wrap items-center gap-2">
                  <Link
                    to="/inventory"
                    className="inline-flex h-8 items-center gap-1.5 rounded-full border border-game-line bg-game-panel-2 px-3 text-xs font-medium text-text2 transition-colors hover:border-game-line-strong hover:text-white"
                  >
                    <Package className="size-3.5" aria-hidden /> Open inventory
                  </Link>
                  {firstOutcome && (
                    <Link
                      to={`/market/${encodeURIComponent(firstOutcome.sku)}`}
                      className="inline-flex h-8 items-center gap-1.5 rounded-full border border-game-line bg-game-panel-2 px-3 text-xs font-medium text-text2 transition-colors hover:border-game-line-strong hover:text-white"
                    >
                      <ExternalLink className="size-3.5" aria-hidden /> Open on Market
                    </Link>
                  )}
                </div>
              </div>
            </section>
          )}
        </div>

        <aside className="min-w-0 space-y-4">
          <GameCaseOpenPanel
            card={card}
            qty={qty}
            onQtyChange={changeQty}
            vaultCents={vaultCents}
            submitting={submitting}
            onOpen={() => void performOpen(qty)}
            error={openError}
            onRetry={retryOpen}
          />
          <GameEvCalculator card={card} qty={qty} />
          <p className="text-center text-[10px] text-text3">
            Estimated total cost for {qty} open{qty === 1 ? '' : 's'}:{' '}
            <span className="num text-text2">{formatUsd(totalCost)}</span>
          </p>
        </aside>
      </div>

      <GamePreferencesPanel />
    </PageShell>
  )
}
