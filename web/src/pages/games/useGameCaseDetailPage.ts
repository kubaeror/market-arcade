import { useEffect, useMemo, useState } from 'react'
import { useParams } from 'react-router-dom'

import { errorMessage } from '../../api/client'
import type { OpenCaseResponse } from '../../api/games'
import {
  useGameCase,
  useGamePreferences,
  useOpenGameCase,
  useToggleFavoriteGameCase,
} from '../../hooks/gamesQueries'
import { useMe } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import {
  isAmbiguousGameMutationError,
  pendingRequestAfterError,
  resolveGameRequest,
  type PendingGameRequest,
} from '../../lib/gameRequests'
import { prefersReducedMotion } from '../../lib/gameReplay'
import { gameUnavailableReasonLabel } from '../../lib/gameFilters'
import { useToast } from '../../components/ui/ToastContext'

export function useGameCaseDetailPage() {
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

  const vaultCents = meQuery.data?.balances.vault_cents ?? null
  const lockLabel = gameUnavailableReasonLabel(card?.unavailable_reason)
  const totalCost = qty * (card?.price_cents ?? 0)
  const accent = card?.theme.accent || '#806cf5'
  const firstOutcome = outcomes[0]
  const favoriteIds = preferencesQuery.data?.favorite_case_ids ?? []
  const isFavorite = card ? favoriteIds.includes(card.id) : false
  const toggleCaseFavorite = () => {
    if (!card || !preferencesQuery.data || toggleFavorite.isPending) {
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

  return {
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
    favoritePending: toggleFavorite.isPending,
    showFavorite: Boolean(preferencesQuery.data),
    toggleCaseFavorite,
    autoSellThresholdCents: preferencesQuery.data?.auto_sell_threshold_cents ?? null,
  }
}
