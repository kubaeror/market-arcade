import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react'
import { Link } from 'react-router-dom'
import { ArrowLeft, ShieldCheck, Swords } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type {
  BattleMode,
  BattleRequest,
  BattleResultResponse,
  GameOutcomeRef,
} from '../../api/games'
import { useBattleQuote, useExecuteBattle, useGamePreferences } from '../../hooks/gamesQueries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import {
  isAmbiguousGameMutationError,
  pendingRequestAfterError,
  resolveGameRequest,
  type PendingGameRequest,
} from '../../lib/gameRequests'
import { formatSignedUsd, formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { PageShell } from '../../components/layout/PageShell'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { Skeleton } from '../../components/ui/Skeleton'
import { InlineError } from '../../components/ui/States'
import { BattleCasePicker } from '../../components/games/BattleCasePicker'
import { BattleModeSelector } from '../../components/games/BattleModeSelector'
import { BattleSeatReveal } from '../../components/games/BattleSeatReveal'
import { GameAutoSellSummary } from '../../components/games/GameAutoSellSummary'
import { GameResultActions } from '../../components/games/GameResultActions'

const MAX_CASES = 5

function modeLabel(mode: BattleMode): string {
  return mode === 'highest' ? 'Highest' : 'Underdog'
}

function resultOutcomeRefs(result: BattleResultResponse): GameOutcomeRef[] {
  return result.seats.flatMap((seat) =>
    seat.outcomes.map((entry) => ({
      kind: entry.outcome.kind,
      item_id: entry.outcome.item_id,
      sku: entry.outcome.sku,
      display_name: entry.outcome.display_name,
      estimated_value_cents: entry.outcome.estimated_value_cents,
      roll_bps: entry.outcome.roll_bps,
      float_micro: entry.outcome.float_micro,
      pattern_tier: entry.outcome.pattern_tier,
      pattern_seed: entry.outcome.pattern_seed,
    })),
  )
}

/** VAULT730 Case Battles: shared case browser + ordered 1..=5 sequence,
 * Highest/Underdog mode and 1v1/3-way/4-way table size, read-only server
 * quote, idempotent execute with same-key retry, staged reveal, result actions
 * and rematch/replay from stored results. */
export function GamesBattlesPage() {
  const preferencesQuery = useGamePreferences()
  const executeBattle = useExecuteBattle()

  const [sequence, setSequence] = useState<string[]>([])
  const [mode, setMode] = useState<BattleMode>('highest')
  const [modeTouched, setModeTouched] = useState(false)
  const [opponents, setOpponents] = useState(1)
  const [pending, setPending] = useState<PendingGameRequest<BattleRequest> | null>(null)
  const [submitting, setSubmitting] = useState(false)
  const [executeError, setExecuteError] = useState<unknown>(null)
  const [result, setResult] = useState<BattleResultResponse | null>(null)
  const [revealRun, setRevealRun] = useState(0)
  const appliedDefaultMode = useRef(false)

  useEffect(() => {
    if (
      !appliedDefaultMode.current &&
      !modeTouched &&
      preferencesQuery.data?.default_battle_mode
    ) {
      appliedDefaultMode.current = true
      setMode(preferencesQuery.data.default_battle_mode)
    }
  }, [modeTouched, preferencesQuery.data?.default_battle_mode])

  const request = useMemo<BattleRequest | null>(() => {
    if (sequence.length < 1 || sequence.length > MAX_CASES) {
      return null
    }
    return { case_ids: sequence, opponents, mode }
  }, [mode, opponents, sequence])

  const quoteQuery = useBattleQuote(request, request != null)
  const quote = quoteQuery.data ?? null

  const instantResolve = preferencesQuery.data?.instant_resolve ?? false

  const resultSkus = useMemo(() => {
    if (!result) {
      return []
    }
    const skus = result.seats.flatMap((seat) =>
      seat.outcomes.map((entry) => entry.outcome.sku),
    )
    return [...new Set(skus)]
  }, [result])
  const lookup = useSkuLookup(resultSkus)

  const resetLiveState = () => {
    setPending(null)
    setExecuteError(null)
    setResult(null)
    setRevealRun(0)
  }

  const handleSequenceChange = (next: string[]) => {
    setSequence(next)
    resetLiveState()
  }

  const handleModeChange = (next: BattleMode) => {
    setModeTouched(true)
    setMode(next)
    resetLiveState()
  }

  const handleOpponentsChange = (next: number) => {
    setOpponents(next)
    resetLiveState()
  }

  const handleExecute = async () => {
    if (
      !request ||
      submitting ||
      !quote?.valid ||
      !quote.can_execute
    ) {
      return
    }
    const nextPending = resolveGameRequest(pending, request)
    setPending(nextPending)
    setExecuteError(null)
    setSubmitting(true)
    try {
      const response = await executeBattle.mutateAsync({
        body: nextPending.body,
        idempotencyKey: nextPending.key,
      })
      setResult(response)
      setPending(null)
      setRevealRun(0)
    } catch (error) {
      setExecuteError(error)
      setPending(pendingRequestAfterError(nextPending, error))
    } finally {
      setSubmitting(false)
    }
  }

  const retryExecute =
    executeError != null && isAmbiguousGameMutationError(executeError)
      ? () => {
          void handleExecute()
        }
      : null

  const handleRematch = () => {
    setPending(null)
    setExecuteError(null)
    setResult(null)
    setRevealRun(0)
    void quoteQuery.refetch()
  }

  const handleReplayReveal = () => {
    setRevealRun((current) => current + 1)
  }

  const executeApiError = isApiError(executeError) ? executeError : null
  const requestedBots = executeApiError?.extra<number>('requested')
  const availableBots = executeApiError?.extra<number>('available')
  const requiredCents = executeApiError?.extra<number>('required_cents')
  const availableCents = executeApiError?.extra<number>('available_cents')

  const playerWon = result != null && result.winner_seat === 0
  const resultOutcomes = useMemo(
    () => (result ? resultOutcomeRefs(result) : []),
    [result],
  )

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
        <div className="min-w-0 space-y-4">
          <BattleCasePicker
            sequence={sequence}
            onSequenceChange={handleSequenceChange}
            disabled={submitting}
            maxCases={MAX_CASES}
          />
          <BattleModeSelector
            mode={mode}
            onModeChange={handleModeChange}
            opponents={opponents}
            onOpponentsChange={handleOpponentsChange}
            disabled={submitting}
          />
        </div>

        <aside className="min-w-0 space-y-4">
          <section
            aria-label="Case Battle quote"
            data-testid="battle-quote-panel"
            aria-busy={quoteQuery.isFetching || submitting || undefined}
            className="games-panel games-panel-glow games-ticket min-w-0 space-y-3 p-4"
          >
            <header className="flex flex-wrap items-start justify-between gap-2">
              <div>
                <h2 className="flex items-center gap-1.5 font-display text-sm font-semibold text-text">
                  <ShieldCheck className="size-4 text-lavender" aria-hidden /> Battle quote
                </h2>
                <p className="mt-0.5 text-[11px] text-text3">
                  Read-only server quote is non-binding — eligible bots and roster may change
                  at execute; capital status is only a snapshot.
                </p>
              </div>
              <Badge tone="lavender" data-tone="lavender" className="games-chip">
                {modeLabel(mode)}
              </Badge>
            </header>

            {!request ? (
              <p
                role="status"
                data-testid="battle-quote-empty"
                className="games-stat-tile text-center text-xs text-text3"
              >
                Select 1 to {MAX_CASES} cases to request a battle quote.
              </p>
            ) : quoteQuery.isLoading && !quote ? (
              <div className="space-y-2" aria-hidden>
                <Skeleton className="h-16 w-full rounded-card" />
                <Skeleton className="h-24 w-full rounded-card" />
              </div>
            ) : quoteQuery.isError && !quote ? (
              <InlineError
                error={quoteQuery.error}
                onRetry={() => void quoteQuery.refetch()}
              />
            ) : quote ? (
              <div className="min-w-0 space-y-3">
                <dl className="grid grid-cols-2 gap-2 text-xs">
                  <div className="games-ticket-stat games-ticket-total">
                    <dt className="text-[10px] tracking-wide text-text3 uppercase">
                      Entry fee per seat
                    </dt>
                    <dd
                      data-testid="battle-quote-entry-fee"
                      className="num mt-0.5 text-base font-bold text-text"
                    >
                      {formatUsd(quote.entry_fee_cents ?? 0)}
                    </dd>
                  </div>
                  <div className="games-ticket-stat">
                    <dt className="text-[10px] tracking-wide text-text3 uppercase">
                      Table · mode
                    </dt>
                    <dd className="mt-0.5 text-[11px] font-semibold text-text">
                      {quote.opponents + 1} seats · {modeLabel(quote.mode)}
                    </dd>
                    <dd className="text-[10px] text-text3">
                      {quote.eligible_bots.length} eligible bot
                      {quote.eligible_bots.length === 1 ? '' : 's'}
                    </dd>
                  </div>
                </dl>

                <div className="min-w-0 space-y-1">
                  <h3 className="text-[11px] font-semibold text-text2">Cases in order</h3>
                  <ol className="flex flex-wrap gap-1.5">
                    {quote.case_cards.map((card, index) => (
                      <li
                        key={`${card.id}:${index}`}
                        data-testid="battle-quote-case"
                        className="games-quote-case min-w-0"
                        style={
                          {
                            '--games-accent': card.theme.accent || 'var(--color-game-cyan)',
                          } as CSSProperties
                        }
                        title={card.id}
                      >
                        <span className="num font-semibold text-lavender">#{index + 1}</span>
                        <span className="max-w-[160px] truncate">{card.name}</span>
                        <span className="num text-text3">{formatUsd(card.price_cents)}</span>
                      </li>
                    ))}
                  </ol>
                </div>

                <div className="min-w-0 space-y-1.5">
                  <h3 className="text-[11px] font-semibold text-text2">Selected roster</h3>
                  {quote.selected_bots.length === 0 ? (
                    <p className="text-[11px] text-text3">No bots selected for this quote.</p>
                  ) : (
                    <ul data-testid="battle-quote-roster" className="space-y-1.5">
                      {quote.selected_bots.map((bot, index) => (
                        <li
                          key={bot.firm_id}
                          data-testid="battle-quote-bot"
                          data-actor-id={bot.actor_id}
                          className="games-roster-row flex min-w-0 items-center gap-2.5 p-2"
                        >
                          <span
                            className="flex size-8 shrink-0 items-center justify-center rounded-lg border border-white/10 text-[11px] font-bold text-white"
                            style={{ backgroundColor: bot.avatar_color }}
                            aria-hidden
                          >
                            {bot.initials}
                          </span>
                          <div className="min-w-0 flex-1">
                            <p className="flex flex-wrap items-center gap-1.5 text-xs font-semibold text-text">
                              <span className="truncate">Seat {index + 1} · {bot.name}</span>
                              <Badge tone="outline" className="px-1.5 py-0 text-micro normal-case">
                                {humanizeKey(bot.archetype)}
                              </Badge>
                            </p>
                            <p className="num mt-0.5 text-[10px] text-text3">
                              Vault {formatUsd(bot.vault_balance_cents)} · weekly budget left{' '}
                              {formatUsd(bot.weekly_budget_remaining_cents)}
                            </p>
                          </div>
                        </li>
                      ))}
                    </ul>
                  )}
                </div>

                {!quote.valid && quote.errors.length > 0 && (
                  <div className="space-y-1.5">
                    <p role="alert" className="text-[11px] font-semibold text-loss">
                      Quote rejected by server validation:
                    </p>
                    <ul
                      data-testid="battle-quote-errors"
                      className="space-y-1.5"
                    >
                      {quote.errors.map((issue, index) => (
                        <li
                          key={`${issue.code}:${index}`}
                          data-testid="battle-quote-error"
                          className="games-preview-alert text-xs"
                        >
                          <p className="num text-[10px] font-semibold tracking-tight">
                            {issue.code}
                          </p>
                          <p className="mt-0.5 leading-snug">{issue.message}</p>
                          {issue.field && (
                            <p className="num mt-0.5 text-[10px] text-text3">
                              field: {issue.field}
                            </p>
                          )}
                        </li>
                      ))}
                    </ul>
                  </div>
                )}

                {quoteQuery.isError && quote && (
                  <InlineError
                    error={quoteQuery.error}
                    onRetry={() => void quoteQuery.refetch()}
                  />
                )}
              </div>
            ) : null}

            {executeError != null && (
              <div
                role="alert"
                data-testid="battle-execute-error"
                className="games-preview-alert flex flex-wrap items-start justify-between gap-2 text-xs"
              >
                <div className="min-w-0 space-y-0.5">
                  <p>{errorMessage(executeError)}</p>
                  {executeApiError && (
                    <p className="num text-[10px] font-semibold">{executeApiError.code}</p>
                  )}
                  {requestedBots != null && (
                    <p className="num text-[10px]">
                      requested {requestedBots} · available {availableBots ?? '—'}
                    </p>
                  )}
                  {requiredCents != null && (
                    <p className="num text-[10px]">
                      required {formatUsd(requiredCents)} · available{' '}
                      {formatUsd(availableCents ?? 0)}
                    </p>
                  )}
                </div>
                {retryExecute && (
                  <Button variant="secondary" size="xs" onClick={retryExecute}>
                    Retry
                  </Button>
                )}
              </div>
            )}

            <Button
              variant="primary"
              fullWidth
              className="games-cta"
              loading={submitting}
              disabled={
                !request ||
                !quote?.valid ||
                !quote.can_execute ||
                quoteQuery.isFetching
              }
              onClick={() => void handleExecute()}
            >
              Execute battle
            </Button>

            {request && quote && !quote.can_execute && (
              <p className="text-center text-[10px] text-warn">
                Resolve the quote errors before executing. Entry fees come from your Vault
                wallet only; game winnings are items.
              </p>
            )}
          </section>

          {result && (
            <section
              data-testid="battle-result"
              data-mode={result.mode}
              data-record-id={result.record_id}
              data-won={playerWon ? 'true' : 'false'}
              aria-label="Battle result"
              className="games-result-panel min-w-0 space-y-3 p-4"
            >
              <header className="flex flex-wrap items-start justify-between gap-2">
                <div>
                  <h2 className="games-result-heading text-base">
                    Battle result
                  </h2>
                  <p className="mt-0.5 text-xs text-text2">{result.message}</p>
                  <p className="num mt-1 text-[10px] text-text3">
                    {result.record_id} · serial {result.serial} · world{' '}
                    {formatWorldTime(result.world_time_ms)} · player net{' '}
                    {formatSignedUsd(result.player_net_cents)}
                  </p>
                </div>
                <Badge
                  tone={playerWon ? 'profit' : 'loss'}
                  data-tone={playerWon ? 'profit' : 'loss'}
                  className="games-chip"
                >
                  {playerWon ? 'Player won' : 'Bot won'}
                </Badge>
              </header>

              <BattleSeatReveal
                key={`${result.record_id}:${revealRun}`}
                result={result}
                lookup={lookup}
                instant={instantResolve}
              />

              {playerWon && (
                <div className="space-y-1.5">
                  <h3 className="text-xs font-semibold text-text">Result actions</h3>
                  <GameAutoSellSummary
                    autoSell={result.auto_sell}
                    nameForSku={(sku) => lookup.get(sku)?.name}
                  />
                  <GameResultActions
                    key={result.record_id}
                    outcomes={resultOutcomes}
                    thresholdDefault={
                      preferencesQuery.data?.auto_sell_threshold_cents ?? null
                    }
                    worldTimeMs={result.world_time_ms}
                    nameForSku={(sku) => lookup.get(sku)?.name}
                    autoSell={result.auto_sell}
                  />
                </div>
              )}

              <div className="flex flex-wrap items-center gap-2">
                <Button
                  variant="secondary"
                  size="sm"
                  className="games-secondary"
                  disabled={submitting}
                  onClick={handleRematch}
                >
                  Rematch
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  className="games-secondary"
                  onClick={handleReplayReveal}
                >
                  Replay reveal
                </Button>
                <Link to="/games/history" className="games-pill-link">
                  View in game history
                </Link>
              </div>
            </section>
          )}
        </aside>
      </div>
    </PageShell>
  )
}
