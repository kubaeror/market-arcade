import { useEffect, useMemo, useRef, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'

import { errorMessage } from '../../api/client'
import { wantedApi } from '../../api/endpoints'
import type { InventoryItem, WantedAdView, WantedFulfillResult } from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useWantedMatches } from '../../hooks/venueQueries'
import { formatUsd } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import {
  clearSelection,
  setSelectionStackQty,
  toggleSelectionInstance,
  type ItemSelection,
} from '../../lib/items'
import { isItemTradable } from '../../lib/tradability'
import { formatWantedCriteria, wantedAdNameContext } from '../../lib/wanted'
import { useToast } from '../ui/ToastContext'
import { buildMaxMatchingSelection, stackUnitCount } from './wantedFulfillModel'

export interface WantedFulfillModalProps {
  ad: WantedAdView | null
  open: boolean
  onClose: () => void
  nameForSku?: (sku: string) => string | undefined
}

export function useWantedFulfillModal({
  ad,
  open,
  onClose,
  nameForSku,
}: WantedFulfillModalProps) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const matchesQuery = useWantedMatches(open && ad ? ad.id : null)
  const inventoryQuery = useInventoryList({ group_by: 'none' }, open)
  const [selection, setSelection] = useState<ItemSelection>({ instances: [], stacks: [] })
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [submitError, setSubmitError] = useState<unknown>(null)
  const [result, setResult] = useState<WantedFulfillResult | null>(null)
  const initKeyRef = useRef('')

  const matches = useMemo(() => matchesQuery.data?.matches ?? [], [matchesQuery.data?.matches])
  const inventoryById = useMemo(() => {
    const map = new Map<string, InventoryItem>()
    for (const item of inventoryQuery.data?.items ?? []) {
      if (item.instance_id) {
        map.set(item.instance_id, item)
      }
    }
    return map
  }, [inventoryQuery.data?.items])
  const inventoryBySku = useMemo(() => {
    const map = new Map<string, InventoryItem>()
    for (const item of inventoryQuery.data?.items ?? []) {
      if (item.kind === 'stack' && !map.has(item.sku)) {
        map.set(item.sku, item)
      }
    }
    return map
  }, [inventoryQuery.data?.items])

  const inventoryReady =
    inventoryQuery.data != null && !inventoryQuery.isLoading && !inventoryQuery.isError
  const matchClassification = useMemo(() => {
    const tradableMatches: typeof matches = []
    let hiddenNonTradableMatches = 0
    let hiddenNonTradableUnits = 0
    if (!inventoryReady) {
      return { tradableMatches, hiddenNonTradableMatches, hiddenNonTradableUnits }
    }
    for (const match of matches) {
      const item =
        match.kind === 'instance' && match.instance_id
          ? inventoryById.get(match.instance_id)
          : inventoryBySku.get(match.sku)
      if (!item) {
        // Fail closed when inventory could not resolve a match row.
        continue
      }
      if (!isItemTradable(item)) {
        hiddenNonTradableMatches += 1
        hiddenNonTradableUnits += match.kind === 'stack' ? match.qty : 1
        continue
      }
      tradableMatches.push(match)
    }
    return { tradableMatches, hiddenNonTradableMatches, hiddenNonTradableUnits }
  }, [inventoryById, inventoryBySku, inventoryReady, matches])
  const { tradableMatches, hiddenNonTradableMatches, hiddenNonTradableUnits } =
    matchClassification
  const tradableMatchUnits = useMemo(
    () => tradableMatches.reduce((total, match) => total + (match.kind === 'stack' ? match.qty : 1), 0),
    [tradableMatches],
  )

  // Prefill the maximum matching selection whenever a new ad is opened.
  // Never reset the completed result view when the post-fulfill refetch
  // changes the remaining matches.
  useEffect(() => {
    if (!open || !ad || !matchesQuery.data || !inventoryReady || result) {
      return
    }
    const key = `${ad.id}:${tradableMatchUnits}:${tradableMatches.length}`
    if (initKeyRef.current === key) {
      return
    }
    initKeyRef.current = key
    setSelection(buildMaxMatchingSelection(tradableMatches, ad.remaining))
    setResult(null)
    setSubmitError(null)
  }, [ad, inventoryReady, matchesQuery.data, open, result, tradableMatches, tradableMatchUnits])

  const pruneKey = inventoryReady
    ? JSON.stringify(
        tradableMatches.map((match) => [
          match.kind,
          match.kind === 'instance' ? match.instance_id : match.sku,
          match.qty,
        ]),
      )
    : ''
  useResetOnChange(pruneKey, () => {
    if (!inventoryReady) {
      return
    }
    setSelection((current) => {
      const allowedInstances = new Set(
        tradableMatches
          .filter((match) => match.kind === 'instance' && match.instance_id)
          .map((match) => match.instance_id as string),
      )
      const stackMax = new Map<string, number>()
      for (const match of tradableMatches) {
        if (match.kind === 'stack') {
          stackMax.set(match.sku, (stackMax.get(match.sku) ?? 0) + match.qty)
        }
      }
      const instances = current.instances.filter((id) => allowedInstances.has(id))
      const stacks = current.stacks
        .map((line) => ({
          sku: line.sku,
          qty: Math.min(line.qty, stackMax.get(line.sku) ?? 0),
        }))
        .filter((line) => line.qty > 0)
      const unchanged =
        instances.length === current.instances.length &&
        stacks.length === current.stacks.length &&
        stacks.every(
          (line, index) =>
            line.sku === current.stacks[index]?.sku && line.qty === current.stacks[index]?.qty,
        )
      return unchanged ? current : { instances, stacks }
    })
  })

  useResetOnChange(open, () => {
    if (!open) {
      setConfirmOpen(false)
      setSubmitError(null)
      setResult(null)
    }
  })
  useEffect(() => {
    if (!open) {
      initKeyRef.current = ''
    }
  }, [open])

  const mutation = useMutation({
    mutationFn: async (payload: ItemSelection) => {
      if (!ad) {
        throw new Error('No wanted ad selected')
      }
      return wantedApi.fulfill(ad.id, {
        instance_ids: payload.instances,
        stacks: payload.stacks,
      })
    },
    onSuccess: (fulfillResult) => {
      invalidateVenues(queryClient)
      setResult(fulfillResult)
      setConfirmOpen(false)
      setSubmitError(null)
      toast.success(
        `Delivered ${fulfillResult.qty} unit${fulfillResult.qty === 1 ? '' : 's'} · payout ${formatUsd(fulfillResult.payout_cents)}.`,
        'Wanted ad fulfilled',
      )
    },
    onError: (error) => {
      setSubmitError(error)
      toast.error(errorMessage(error), 'Could not fulfill ad')
    },
  })

  if (!ad) {
    return null
  }

  const selectedUnits = selection.instances.length + stackUnitCount(selection.stacks)
  const requiredUnits = ad.remaining
  const partialOk = ad.partial_fill
  const countValid = selectedUnits > 0 && selectedUnits <= requiredUnits
  const fullFillValid = partialOk || selectedUnits === requiredUnits
  const canSubmit =
    inventoryReady &&
    !matchesQuery.isLoading &&
    countValid &&
    fullFillValid &&
    !mutation.isPending &&
    !result
  const estimatedPayoutCents = selectedUnits * ad.price_per_unit_cents
  const criteriaChips = formatWantedCriteria(ad.criteria, wantedAdNameContext(ad, nameForSku))
  const pickerReady =
    inventoryReady && !matchesQuery.isLoading && !matchesQuery.isError

  const resetAndClose = () => {
    if (mutation.isPending) {
      return
    }
    setConfirmOpen(false)
    onClose()
  }

  const requestConfirm = () => {
    if (selection.instances.length === 0 && selection.stacks.length === 0) {
      setSubmitError(new Error('Select at least one matching item.'))
      return
    }
    setSubmitError(null)
    setConfirmOpen(true)
  }

  const selectAllMatches = () => {
    setSelection(buildMaxMatchingSelection(tradableMatches, requiredUnits))
  }

  const clearAllSelection = () => {
    setSelection(clearSelection())
  }

  const toggleInstanceSelection = (instanceId: string) => {
    setSelection(toggleSelectionInstance(selection, instanceId))
  }

  const setStackSelectionQty = (sku: string, next: number, max: number) => {
    setSelection(setSelectionStackQty(selection, sku, next, max))
  }

  return {
    ad,
    open,
    nameForSku,
    result,
    submitError,
    selection,
    confirmOpen,
    setConfirmOpen,
    matchesQuery,
    inventoryQuery,
    inventoryReady,
    pickerReady,
    tradableMatches,
    hiddenNonTradableMatches,
    hiddenNonTradableUnits,
    tradableMatchUnits,
    inventoryById,
    inventoryBySku,
    selectedUnits,
    requiredUnits,
    fullFillValid,
    canSubmit,
    estimatedPayoutCents,
    criteriaChips,
    mutation,
    resetAndClose,
    requestConfirm,
    selectAllMatches,
    clearAllSelection,
    toggleInstanceSelection,
    setStackSelectionQty,
  }
}

export type WantedFulfillModalModel = ReturnType<typeof useWantedFulfillModal>
