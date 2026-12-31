import { Link } from 'react-router-dom'
import { ArrowLeft, Swords } from 'lucide-react'

import { PageShell } from '../../components/layout/PageShell'
import { GamesBattlesQuotePanel } from './GamesBattlesQuotePanel'
import { GamesBattlesResult } from './GamesBattlesResult'
import { GamesBattlesSetup } from './GamesBattlesSetup'
import { useGamesBattlesPage } from './useGamesBattlesPage'

/** VAULT730 Case Battles: shared case browser + ordered 1..=5 sequence,
 * Highest/Underdog mode and 1v1/3-way/4-way table size, read-only server
 * quote, idempotent execute with same-key retry, staged reveal, result actions
 * and rematch/replay from stored results. */
export function GamesBattlesPage() {
  const {
    sequence,
    mode,
    opponents,
    submitting,
    executeError,
    executeApiError,
    result,
    revealRun,
    request,
    quoteQuery,
    quote,
    instantResolve,
    lookup,
    playerWon,
    resultOutcomes,
    requestedBots,
    availableBots,
    requiredCents,
    availableCents,
    autoSellThresholdCents,
    handleSequenceChange,
    handleModeChange,
    handleOpponentsChange,
    handleExecute,
    retryExecute,
    handleRematch,
    handleReplayReveal,
  } = useGamesBattlesPage()

  return (
    <PageShell width="wide" className="games-theme">
      <nav aria-label="Breadcrumb" className="text-[11px] text-text3">
        <Link
          to="/games"
          className="inline-flex items-center gap-1 text-text2 hover:text-lavender"
        >
          <ArrowLeft className="size-3.5" aria-hidden /> Games
        </Link>
      </nav>

      <header className="games-hero min-w-0 p-4 sm:p-5 lg:p-6">
        <div className="relative flex flex-wrap items-end justify-between gap-4">
          <div className="flex min-w-0 items-start gap-3">
            <span className="games-hero-icon mt-0.5" aria-hidden>
              <Swords className="size-5" />
            </span>
            <div className="max-w-3xl min-w-0">
              <p className="micro-label games-kicker flex items-center gap-1.5">
                VAULT730 Arcade
              </p>
              <h1 className="games-title mt-1.5 text-2xl sm:text-3xl">Case Battles</h1>
              <p className="mt-2 text-xs leading-relaxed text-text2">
                Free-for-all Case Battles against 1–3 economy bots. Highest or Underdog winner
                rules share the same entry fee and explicit case odds; every opening is an
                independent random draw and the battle resolves atomically in one request.
              </p>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Link to="/games/history" className="games-pill-link">
              History &amp; replay
            </Link>
          </div>
        </div>
      </header>

      <div className="games-console-grid grid items-start gap-4 xl:grid-cols-[minmax(0,1.15fr)_minmax(320px,0.85fr)]">
        <GamesBattlesSetup
          sequence={sequence}
          onSequenceChange={handleSequenceChange}
          mode={mode}
          onModeChange={handleModeChange}
          opponents={opponents}
          onOpponentsChange={handleOpponentsChange}
          disabled={submitting}
        />

        <aside className="min-w-0 space-y-4">
          <GamesBattlesQuotePanel
            request={request}
            quoteQuery={quoteQuery}
            quote={quote}
            mode={mode}
            executeError={executeError}
            executeApiError={executeApiError}
            requestedBots={requestedBots}
            availableBots={availableBots}
            requiredCents={requiredCents}
            availableCents={availableCents}
            retryExecute={retryExecute}
            submitting={submitting}
            handleExecute={handleExecute}
          />

          {result && (
            <GamesBattlesResult
              result={result}
              playerWon={playerWon}
              revealRun={revealRun}
              lookup={lookup}
              instantResolve={instantResolve}
              resultOutcomes={resultOutcomes}
              thresholdDefault={autoSellThresholdCents}
              submitting={submitting}
              handleRematch={handleRematch}
              handleReplayReveal={handleReplayReveal}
            />
          )}
        </aside>
      </div>
    </PageShell>
  )
}
