import { useEffect, useMemo, useRef, useState } from 'react'

import { isApiError } from '../../api/client'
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

export const MAX_CASES = 5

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

export function useGamesBattlesPage() {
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

  return {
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
    autoSellThresholdCents: preferencesQuery.data?.auto_sell_threshold_cents ?? null,
    handleSequenceChange,
    handleModeChange,
    handleOpponentsChange,
    handleExecute,
    retryExecute,
    handleRematch,
    handleReplayReveal,
  }
}
