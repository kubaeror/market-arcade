import { useCallback, useMemo, useRef, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'

import { errorMessage, isApiError } from '../api/client'
import { exchangeApi } from '../api/endpoints'
import type {
  ShopCatalogItem,
  ShopTradePreview,
  ShopTradeRequest,
  ShopTradeResult,
  VaultInstanceSummary,
} from '../api/types'
import { queryKeys } from '../api/queryKeys'
import { useToast } from '../components/ui/ToastContext'
import { formatUsd } from '../lib/format'
import { invalidateShopTrade } from '../lib/invalidation'
import { clearSelection, selectionUnitCount, type ItemSelection } from '../lib/items'
import {
  buildShopTradeRequest,
  newShopIdempotencyKey,
  shopErrorDetails,
  shopTermsKey,
  snapshotFromPreview,
  type ShopExpectationSnapshot,
  type ShopInstancePick,
  type ShopStackPick,
} from '../lib/shop'
import { useKeyedAsync } from './useKeyedAsync'
import { useResetOnChange } from './useResetOnChange'

export interface ShopExecutionAttempt {
  body: ShopTradeRequest
  idempotencyKey: string
}

export interface ShopTradeController {
  give: ItemSelection
  setGive: (next: ItemSelection) => void
  receiveStacks: ShopStackPick[]
  receiveInstances: ShopInstancePick[]
  setStackQty: (
    sku: string,
    qty: number,
    maxQty: number,
    expectedUnitPriceCents?: number | null,
  ) => void
  selectInstance: (item: ShopCatalogItem, instance: VaultInstanceSummary) => void
  removeInstance: (sku: string) => void
  selectedInstance: (sku: string) => ShopInstancePick | undefined
  stackQty: (sku: string) => number
  hashBothSides: boolean
  giveCount: number
  receiveCount: number
  preview: ShopTradePreview | null
  previewLoading: boolean
  previewError: unknown
  retryPreview: () => void
  revalidatePreview: () => void
  confirmOpen: boolean
  setConfirmOpen: (open: boolean) => void
  submitError: unknown
  setSubmitError: (error: unknown) => void
  lastResult: ShopTradeResult | null
  clearResult: () => void
  requestBody: ShopTradeRequest | null
  canSubmit: boolean
  mutation: ReturnType<typeof useMutation<ShopTradeResult, unknown, ShopExecutionAttempt>>
  execute: () => void
  clearTrade: () => void
}

/**
 * Vault Shop selection, immediate server preview (debounced/cancelled stale
 * requests), last-seen expectation snapshots, conflict revalidation and
 * idempotent execute state. All values rendered come from server responses.
 */
export function useShopTrade(): ShopTradeController {
  const queryClient = useQueryClient()
  const toast = useToast()
  const [give, setGive] = useState<ItemSelection>(clearSelection())
  const [receiveStacks, setReceiveStacks] = useState<ShopStackPick[]>([])
  const [receiveInstances, setReceiveInstances] = useState<ShopInstancePick[]>([])
  const [snapshot, setSnapshot] = useState<ShopExpectationSnapshot | null>(null)
  const [previewNonce, setPreviewNonce] = useState(0)
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [submitError, setSubmitError] = useState<unknown>(null)
  const [lastResult, setLastResult] = useState<ShopTradeResult | null>(null)
  const idempotencyRef = useRef<{ signature: string; key: string } | null>(null)

  const hasGive =
    give.instances.length > 0 || give.stacks.some((line) => line.qty > 0)
  const hasReceive =
    receiveStacks.some((line) => line.qty > 0) || receiveInstances.length > 0
  const hashBothSides = hasGive && hasReceive
  const termsKey = useMemo(
    () => shopTermsKey(give, receiveStacks, receiveInstances),
    [give, receiveStacks, receiveInstances],
  )

  useResetOnChange(termsKey, () => {
    setSubmitError(null)
    setConfirmOpen(false)
  })

  const giveCount = selectionUnitCount(give)
  const receiveCount =
    receiveStacks.reduce((total, line) => total + Math.max(0, line.qty), 0) +
    receiveInstances.length

  const previewKey = hashBothSides ? `${termsKey}:${previewNonce}` : null
  const {
    data: preview,
    error: previewError,
    loading: previewLoading,
  } = useKeyedAsync<ShopTradePreview>(
    previewKey,
    () =>
      exchangeApi.shopPreview(
        buildShopTradeRequest({
          give,
          stacks: receiveStacks,
          instances: receiveInstances,
          snapshot,
        }),
      ),
    220,
    (data) => {
      // Only adopt a clean preview as the new last-seen expectation snapshot.
      // Conflicts/changed lines keep the old snapshot so the warning persists
      // until the player explicitly revalidates the updated quote.
      if (data.changed_lines.length > 0) {
        return
      }
      setSnapshot((previous) => {
        const next = snapshotFromPreview(data, termsKey, previous)
        if (
          previous &&
          previous.termsKey === next.termsKey &&
          previous.giveValueCents === next.giveValueCents &&
          previous.receiveValueCents === next.receiveValueCents &&
          previous.topupCents === next.topupCents &&
          Object.keys(next.linePrices).every(
            (key) => previous.linePrices[key] === next.linePrices[key],
          ) &&
          Object.keys(previous.linePrices).length === Object.keys(next.linePrices).length
        ) {
          return previous
        }
        return next
      })
    },
  )

  const executeBody = useMemo<ShopTradeRequest | null>(() => {
    if (!hashBothSides || !snapshot || snapshot.termsKey !== termsKey) {
      return null
    }
    return buildShopTradeRequest({
      give,
      stacks: receiveStacks,
      instances: receiveInstances,
      snapshot,
    })
  }, [hashBothSides, snapshot, termsKey, give, receiveStacks, receiveInstances])

  const mutation = useMutation<ShopTradeResult, unknown, ShopExecutionAttempt>({
    mutationFn: ({ body, idempotencyKey }) => exchangeApi.shopExecute(body, idempotencyKey),
    onSuccess: (result) => {
      invalidateShopTrade(queryClient)
      toast.success(
        result.message ||
          `Received ${result.receive_item_count} shop item${result.receive_item_count === 1 ? '' : 's'} · Vault Balance after ${formatUsd(result.balance_after_cents)}.`,
        'Shop trade complete',
      )
      setConfirmOpen(false)
      setSubmitError(null)
      setGive(clearSelection())
      setReceiveStacks([])
      setReceiveInstances([])
      setSnapshot(null)
      setPreviewNonce(0)
      idempotencyRef.current = null
      setLastResult(result)
    },
    onError: (error) => {
      setSubmitError(error)
      const details = shopErrorDetails(error)
      if (isApiError(error)) {
        if (error.code === 'shop_trade_conflict') {
          void queryClient.invalidateQueries({ queryKey: queryKeys.exchangeShopRoot })
          setPreviewNonce((value) => value + 1)
        } else if (
          error.code === 'insufficient_shop_value' ||
          error.code === 'insufficient_funds'
        ) {
          setPreviewNonce((value) => value + 1)
        } else if (error.code === 'idempotency_key_reused') {
          idempotencyRef.current = null
        }
      }
      toast.error(details.message || errorMessage(error), details.title)
    },
  })

  const canSubmit =
    Boolean(preview) &&
    Boolean(executeBody) &&
    !previewLoading &&
    previewError == null &&
    preview?.can_execute === true &&
    preview.valid === true &&
    preview.all_available === true &&
    preview.sufficient_balance === true &&
    preview.give_exceeds_receive === false &&
    preview.changed_lines.length === 0 &&
    preview.receive_value_cents > 0 &&
    !mutation.isPending

  const setStackQty = useCallback(
    (
      sku: string,
      qty: number,
      maxQty: number,
      expectedUnitPriceCents?: number | null,
    ) => {
      setReceiveStacks((previous) => {
        const existing = previous.find((line) => line.sku === sku)
        const safeQty = Math.max(0, Math.min(Math.max(0, maxQty), Math.floor(qty)))
        if (safeQty <= 0) {
          return previous.filter((line) => line.sku !== sku)
        }
        if (existing) {
          return previous.map((line) =>
            line.sku === sku ? { ...line, qty: safeQty } : line,
          )
        }
        return [
          ...previous,
          {
            sku,
            qty: safeQty,
            expectedUnitPriceCents:
              expectedUnitPriceCents != null ? expectedUnitPriceCents : null,
          },
        ]
      })
    },
    [],
  )

  const selectInstance = (item: ShopCatalogItem, instance: VaultInstanceSummary) => {
    setReceiveInstances((previous) => [
      ...previous.filter((line) => line.sku !== item.sku),
      {
        sku: item.sku,
        instance_id: instance.id,
        expectedUnitPriceCents: instance.sale_cents,
        sale_cents: instance.sale_cents,
        float_micro: instance.float_micro,
        floatless: instance.floatless,
        wear: instance.wear,
        pattern_label: instance.pattern_label,
        pattern_tier: instance.pattern_tier,
        name: item.name,
      },
    ])
  }

  const removeInstance = (sku: string) => {
    setReceiveInstances((previous) => previous.filter((line) => line.sku !== sku))
  }

  const selectedInstance = (sku: string) =>
    receiveInstances.find((line) => line.sku === sku)

  const stackQty = (sku: string) =>
    receiveStacks.find((line) => line.sku === sku)?.qty ?? 0

  const revalidatePreview = () => {
    if (!preview || previewKey == null) {
      return
    }
    setSnapshot(snapshotFromPreview(preview, termsKey, snapshot))
    setSubmitError(null)
    setPreviewNonce((value) => value + 1)
  }

  const execute = () => {
    if (!canSubmit || !executeBody || mutation.isPending) {
      return
    }
    const signature = JSON.stringify(executeBody)
    if (!idempotencyRef.current || idempotencyRef.current.signature !== signature) {
      idempotencyRef.current = { signature, key: newShopIdempotencyKey() }
    }
    setSubmitError(null)
    mutation.mutate({ body: executeBody, idempotencyKey: idempotencyRef.current.key })
  }

  const clearTrade = () => {
    setGive(clearSelection())
    setReceiveStacks([])
    setReceiveInstances([])
    setSnapshot(null)
    setPreviewNonce(0)
    setSubmitError(null)
    setConfirmOpen(false)
    setLastResult(null)
    idempotencyRef.current = null
  }

  return {
    give,
    setGive,
    receiveStacks,
    receiveInstances,
    setStackQty,
    selectInstance,
    removeInstance,
    selectedInstance,
    stackQty,
    hashBothSides,
    giveCount,
    receiveCount,
    preview,
    previewLoading,
    previewError,
    retryPreview: () => setPreviewNonce((value) => value + 1),
    revalidatePreview,
    confirmOpen,
    setConfirmOpen,
    submitError,
    setSubmitError,
    lastResult,
    clearResult: () => setLastResult(null),
    requestBody: executeBody,
    canSubmit,
    mutation,
    execute,
    clearTrade,
  }
}
