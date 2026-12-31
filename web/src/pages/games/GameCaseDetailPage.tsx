import { Link } from 'react-router-dom'
import { ArrowLeft } from 'lucide-react'

import { isApiError } from '../../api/client'
import { formatUsd } from '../../lib/format'
import { PageShell } from '../../components/layout/PageShell'
import { GameCaseOpenPanel } from '../../components/games/GameCaseOpenPanel'
import { GameEvCalculator } from '../../components/games/GameEvCalculator'
import { GamePreferencesPanel } from '../../components/games/GamePreferencesPanel'
import { Skeleton } from '../../components/ui/Skeleton'
import { ErrorState } from '../../components/ui/States'
import { GameCaseDetailHero } from './GameCaseDetailHero'
import { GameCaseDetailOdds } from './GameCaseDetailOdds'
import { GameCaseDetailResult } from './GameCaseDetailResult'
import { useGameCaseDetailPage } from './useGameCaseDetailPage'

/** Game case detail: explicit drop table, read-only EV/RTP calculator,
 * bounded bulk quantity picker and chunked/reduced-motion-safe reveal with
 * idempotent opens and quick repeat actions. */
export function GameCaseDetailPage() {
  const {
    detailQuery,
    detail,
    card,
    dropTable,
    dropLookup,
    outcomes,
    outcomeLookup,
    qty,
    changeQty,
    submitting,
    openError,
    result,
    lastQty,
    setSkippedRecordId,
    revealedCount,
    totalOutcomes,
    animateReveal,
    performOpen,
    retryOpen,
    vaultCents,
    lockLabel,
    totalCost,
    accent,
    firstOutcome,
    isFavorite,
    favoritePending,
    showFavorite,
    toggleCaseFavorite,
    autoSellThresholdCents,
  } = useGameCaseDetailPage()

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

  return (
    <PageShell width="wide" className="games-theme">
      <GameCaseDetailHero
        card={card}
        accent={accent}
        lockLabel={lockLabel}
        isFavorite={isFavorite}
        showFavorite={showFavorite}
        favoritePending={favoritePending}
        onToggleFavorite={toggleCaseFavorite}
      />

      <div className="grid items-start gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(320px,360px)]">
        <div className="min-w-0 space-y-4">
          <GameCaseDetailOdds dropTable={dropTable} dropLookup={dropLookup} />

          {result && (
            <GameCaseDetailResult
              card={card}
              result={result}
              outcomes={outcomes}
              outcomeLookup={outcomeLookup}
              revealedCount={revealedCount}
              totalOutcomes={totalOutcomes}
              animateReveal={animateReveal}
              setSkippedRecordId={setSkippedRecordId}
              submitting={submitting}
              qty={qty}
              lastQty={lastQty}
              performOpen={performOpen}
              firstOutcome={firstOutcome}
              autoSellThresholdCents={autoSellThresholdCents}
            />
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
