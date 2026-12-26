import { useCallback, useMemo, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'

import { errorMessage, isApiError, formatApiError } from '../../api/client'
import { vaultApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import type { BuybackPreviewResponse, BuybackResultResponse } from '../../api/types'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useVaultIntakeForSkus } from '../../hooks/vaultQueries'
import { useToggleWatchlist, useWatchlist } from '../../hooks/queries'
import { useWorldNow } from '../../hooks/useWorldNow'

import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { isAvailableForNonMarket } from '../../lib/locks'
import { isItemTradable } from '../../lib/tradability'
import { invalidateVaultCommerce } from '../../lib/invalidation'
import {
  buildBuybackItems,
  BUYBACK_BLOCKING_ERROR_CODES,
  sellToVaultCtaLabel,
  type SellCandidate,
} from '../../lib/sell'
import {
  buybackBlockedReason,
  isBuybackBlocked,
  isLimitedIntake,
} from '../../lib/vault'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { useToast } from '../ui/ToastContext'
import { SellCandidateList } from './SellCandidateList'
import { SellPreviewSection } from './SellPreviewSection'
import { SellSuccessView } from './SellSuccessView'

export interface SellToVaultModalProps {
  open: boolean
  onClose: () => void
  candidates: SellCandidate[]
  initialSelection?: Array<{ key: string; qty?: number }>
  tierMultiplierBps?: number | null
  reserveMultiplierBps?: number | null
  worldTimeMs?: number
}

/**
 * Shared Sell-to-VAULT730 flow: pick unique instances/stack quantities,
 * preview buyback quotes, intake states and remaining quota, handle FULL /
 * LIMITED states with Market / bundle lot / watchlist alternatives, then
 * execute atomically.
 */
export function SellToVaultModal({
  open,
  onClose,
  candidates,
  initialSelection,
  tierMultiplierBps,
  reserveMultiplierBps,
  worldTimeMs,
}: SellToVaultModalProps) {
  const liveNow = useWorldNow()
  const now = worldTimeMs ?? liveNow
  const queryClient = useQueryClient()
  const toast = useToast()
  const candidateSkus = useMemo(
    () => candidates.map((candidate) => candidate.sku),
    [candidates],
  )
  const intakeQuery = useVaultIntakeForSkus(candidateSkus, open)
  const watchlist = useWatchlist(open)
  const toggleWatch = useToggleWatchlist()

  const [selection, setSelection] = useState<Record<string, number>>({})
  const [search, setSearch] = useState('')
  const [reloadNonce, setReloadNonce] = useState(0)
  const [submitting, setSubmitting] = useState(false)
  const [executeError, setExecuteError] = useState<unknown>(null)
  const [success, setSuccess] = useState<BuybackResultResponse | null>(null)

  useResetOnChange(open, () => {
    if (open) {
      const next: Record<string, number> = {}
      for (const entry of initialSelection ?? []) {
        const candidate = candidates.find((item) => item.key === entry.key)
        if (
          !candidate ||
          !isAvailableForNonMarket(candidate, now) ||
          !isItemTradable(candidate)
        ) {
          continue
        }
        next[candidate.key] =
          candidate.kind === 'stack'
            ? Math.min(candidate.available, Math.max(1, entry.qty ?? candidate.available))
            : 1
      }
      setSelection(next)
      setSearch('')
      setSuccess(null)
      setExecuteError(null)
    } else {
      setSuccess(null)
      setSelection({})
      setExecuteError(null)
    }
  })

  const intakeBySku = useMemo(() => {
    const map = new Map<string, { intake_state: string; category_state: string }>()
    for (const item of intakeQuery.data?.items ?? []) {
      map.set(item.sku, { intake_state: item.intake_state, category_state: item.category_state })
    }
    return map
  }, [intakeQuery.data])

  const selectedLines = useMemo(
    () =>
      candidates
        .map((candidate) => ({
          candidate,
          qty:
            !isItemTradable(candidate) || !isAvailableForNonMarket(candidate, now)
            ? 0
            : candidate.kind === 'stack'
              ? Math.min(candidate.available, Math.max(0, selection[candidate.key] ?? 0))
              : selection[candidate.key]
                ? 1
                : 0,
        }))
        .filter((line) => line.qty > 0),
    [candidates, now, selection],
  )

  const requestItems = useMemo(
    () =>
      buildBuybackItems(
        selectedLines.map((line) => ({
          kind: line.candidate.kind,
          id: line.candidate.id,
          sku: line.candidate.sku,
          qty: line.qty,
        })),
      ),
    [selectedLines],
  )
  const requestSignature = useMemo(() => JSON.stringify(requestItems), [requestItems])
  const primarySku = selectedLines[0]?.candidate.sku ?? ''
  const quoteQuery = useQuery({
    queryKey: queryKeys.vault.detail(primarySku),
    queryFn: () => vaultApi.detail(primarySku),
    enabled: open && !success && tierMultiplierBps == null && Boolean(primarySku),
    staleTime: 3_000,
  })
  const shownTierMultiplierBps =
    tierMultiplierBps ?? (quoteQuery.data?.quote.tier_multiplier_bps ?? null)
  const shownReserveMultiplierBps =
    reserveMultiplierBps ?? (quoteQuery.data?.quote.reserve_multiplier_bps ?? null)

  const selectedBySku = useMemo(() => {
    const map = new Map<string, SellCandidate>()
    for (const line of selectedLines) {
      if (!map.has(line.candidate.sku)) {
        map.set(line.candidate.sku, line.candidate)
      }
    }
    return map
  }, [selectedLines])

  const intakeBlockReason = useMemo(() => {
    for (const [sku] of selectedBySku) {
      const status = intakeBySku.get(sku)
      if (!status) {
        continue
      }
      if (isBuybackBlocked(status.intake_state, status.category_state)) {
        return buybackBlockedReason(status.intake_state, status.category_state)
      }
    }
    return null
  }, [intakeBySku, selectedBySku])

  const limitedIntake = useMemo(() => {
    for (const [sku] of selectedBySku) {
      const status = intakeBySku.get(sku)
      if (status && isLimitedIntake(status.intake_state, status.category_state)) {
        return true
      }
    }
    return false
  }, [intakeBySku, selectedBySku])

  const previewKey =
    open && !success && selectedLines.length > 0 && intakeBlockReason == null
      ? `${requestSignature}:${reloadNonce}`
      : null
  const {
    data: preview,
    error: previewError,
    loading: previewLoading,
  } = useKeyedAsync<BuybackPreviewResponse>(previewKey, () =>
    vaultApi.buybackPreview({ items: requestItems }),
  )

  const previewBlockingError = useMemo(() => {
    if (previewError && isApiError(previewError) && BUYBACK_BLOCKING_ERROR_CODES.includes(previewError.code)) {
      return previewError
    }
    return null
  }, [previewError])

  const blocked =
    selectedLines.length > 0 &&
    (intakeBlockReason != null || previewBlockingError != null)

  const blockedMessage =
    intakeBlockReason ??
    (previewBlockingError
      ? formatApiError(previewBlockingError)
      : null)

  const toggleCandidate = (candidate: SellCandidate) => {
    if (
      !isAvailableForNonMarket(candidate, now) ||
      !isItemTradable(candidate) ||
      success
    ) {
      return
    }
    setSelection((current) => {
      const next = { ...current }
      if (next[candidate.key]) {
        delete next[candidate.key]
      } else {
        next[candidate.key] = candidate.kind === 'stack' ? 1 : 1
      }
      return next
    })
  }

  const setStackQty = (candidate: SellCandidate, qty: number) => {
    if (!isItemTradable(candidate) || !isAvailableForNonMarket(candidate, now)) {
      return
    }
    setSelection((current) => ({
      ...current,
      [candidate.key]: Math.min(candidate.available, Math.max(1, qty)),
    }))
  }

  const visibleCandidates = useMemo(() => {
    const term = search.trim().toLowerCase()
    if (!term) {
      return candidates
    }
    return candidates.filter(
      (candidate) =>
        candidate.name.toLowerCase().includes(term) ||
        candidate.sku.toLowerCase().includes(term) ||
        candidate.variantLine.toLowerCase().includes(term),
    )
  }, [candidates, search])
  const selectTarget = search.trim() ? visibleCandidates : candidates
  const selectableTargetCount = selectTarget.filter(
    (candidate) => isAvailableForNonMarket(candidate, now) && isItemTradable(candidate),
  ).length

  const selectAllAvailable = () => {
    const next: Record<string, number> = {}
    for (const candidate of selectTarget) {
      if (isAvailableForNonMarket(candidate, now) && isItemTradable(candidate)) {
        next[candidate.key] = candidate.kind === 'stack' ? candidate.available : 1
      }
    }
    setSelection(next)
  }

  const candidateNames = useMemo(() => {
    const map = new Map<string, string>()
    for (const candidate of candidates) {
      if (candidate.name) {
        map.set(candidate.sku, candidate.name)
        map.set(candidate.id, candidate.name)
      }
    }
    return map
  }, [candidates])

  const primaryCandidate = selectedLines[0]?.candidate ?? null
  const primaryName = primaryCandidate
    ? itemDisplayName({ name: primaryCandidate.name, sku: primaryCandidate.sku })
    : null
  const watchedSkus = useMemo(() => new Set(watchlist.data?.items ?? []), [watchlist.data?.items])
  const primaryWatched = primaryCandidate ? watchedSkus.has(primaryCandidate.sku) : false

  const toggleNotify = () => {
    if (!primaryCandidate || toggleWatch.isPending) {
      return
    }
    const next = !primaryWatched
    toggleWatch.mutate(
      { sku: primaryCandidate.sku, watched: next },
      {
        onSuccess: () =>
          toast.success(
            next
              ? `You'll be alerted when VAULT730 buys ${primaryName} again.`
              : `Removed ${primaryName} from your watchlist.`,
            'Watchlist',
          ),
        onError: (error) => toast.error(errorMessage(error), 'Watchlist update failed'),
      },
    )
  }

  const execute = useCallback(async () => {
    if (
      submitting ||
      !preview ||
      blocked ||
      selectedLines.length === 0 ||
      selectedLines.some((line) => !isItemTradable(line.candidate))
    ) {
      return
    }
    setSubmitting(true)
    setExecuteError(null)
    try {
      const result = await vaultApi.buyback({ items: requestItems })
      setSuccess(result)
      toast.success(
        result.message || `${formatUsd(result.total_cents)} credited to Vault Balance.`,
        'Sold to VAULT730',
      )
      invalidateVaultCommerce(queryClient)
    } catch (error) {
      setExecuteError(error)
      toast.error(
        formatApiError(error),
        'Buyback rejected',
      )
      setReloadNonce((value) => value + 1)
    } finally {
      setSubmitting(false)
    }
  }, [blocked, preview, queryClient, requestItems, selectedLines, submitting, toast])

  const canConfirm = Boolean(
    preview && !blocked && !previewLoading && selectedLines.length > 0 && !submitting,
  )

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        success ? (
          'Sale complete'
        ) : (
          <span className="flex items-center gap-2">
            Sell to VAULT730
            <span className="text-[11px] font-normal text-text3">instant Vault Balance credit</span>
          </span>
        )
      }
      description={
        success
          ? undefined
          : 'Pick instances or stack quantities available on Vault/Trade. Quotes, intake and quota are revalidated when you confirm.'
      }
      size="lg"
      footer={
        success ? (
          <Button variant="primary" onClick={onClose}>
            Done
          </Button>
        ) : (
          <>
            <Button variant="ghost" onClick={onClose} disabled={submitting}>
              Cancel
            </Button>
            <Button
              variant="primary"
              loading={submitting || (previewLoading && selectedLines.length > 0 && !blocked)}
              disabled={!canConfirm}
              onClick={() => void execute()}
            >
              {sellToVaultCtaLabel({
                selectedCount: selectedLines.length,
                blocked,
                previewLoading: previewLoading && selectedLines.length > 0,
                previewItemCount: preview?.item_count ?? null,
                previewTotalCents: preview?.total_cents ?? null,
              })}
            </Button>
          </>
        )
      }
    >
      {success ? (
        <SellSuccessView result={success} onClose={onClose} />
      ) : (
        <div className="space-y-4">
          <SellCandidateList
            worldTimeMs={now}
            candidates={candidates}
            visibleCandidates={visibleCandidates}
            selection={selection}
            submitting={submitting}
            search={search}
            setSearch={setSearch}
            onToggle={toggleCandidate}
            onStackQty={setStackQty}
            onClear={() => setSelection({})}
            onSelectAll={selectAllAvailable}
            selectLabel={search.trim() ? 'Select all visible' : 'Select all'}
            selectAllDisabled={selectableTargetCount === 0}
            clearDisabled={selectedLines.length === 0 || submitting}
            intakeBySku={intakeBySku}
          />
          <SellPreviewSection
            intakeError={intakeQuery.isError}
            selectedCount={selectedLines.length}
            preview={preview}
            previewLoading={previewLoading}
            previewError={previewError}
            previewBlockingError={previewBlockingError}
            blocked={blocked}
            blockedMessage={blockedMessage}
            limitedIntake={limitedIntake}
            executeError={executeError}
            primaryCandidate={primaryCandidate}
            primaryWatched={primaryWatched}
            toggleWatchPending={toggleWatch.isPending}
            onToggleNotify={toggleNotify}
            onClose={onClose}
            shownTierMultiplierBps={shownTierMultiplierBps}
            shownReserveMultiplierBps={shownReserveMultiplierBps}
            now={now}
            onRetryPreview={() => setReloadNonce((value) => value + 1)}
            nameForSku={(sku, instanceId) =>
              (instanceId ? candidateNames.get(instanceId) : undefined) ??
              candidateNames.get(sku)
            }
          />
        </div>
      )}
    </Modal>
  )
}