import { useRef, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'

import { errorMessage, isApiError } from '../../../api/client'
import { marketApi } from '../../../api/endpoints'
import type { OrderPreviewResponse, OrderRequest, PlaceOrderResponse } from '../../../api/types'
import { useResetOnChange } from '../../../hooks/useResetOnChange'
import { formatQty } from '../../../lib/format'
import { useToast } from '../../ui/ToastContext'
import { requestKey } from './validation'

interface PreparedPreview {
  key: string
  data: OrderPreviewResponse
}

/**
 * Shared preview -> execute state machine for ticket modes. A preview is tied
 * to the exact request key; changing any field marks it stale so the submit
 * button stays disabled until re-previewed.
 */
export function useOrderSubmission(sku: string) {
  const [prepared, setPrepared] = useState<PreparedPreview | null>(null)
  const [error, setError] = useState<unknown>(null)
  const [lastOrder, setLastOrder] = useState<PlaceOrderResponse | null>(null)
  const queryClient = useQueryClient()
  const toast = useToast()
  const previewLock = useRef(false)
  const submitLock = useRef(false)

  useResetOnChange(sku, () => {
    setPrepared(null)
    setError(null)
    setLastOrder(null)
  })

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: ['market', 'items'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'detail'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'book'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'candles'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'trades'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'orders'] })
    void queryClient.invalidateQueries({ queryKey: ['tape'] })
    void queryClient.invalidateQueries({ queryKey: ['bootstrap'] })
    void queryClient.invalidateQueries({ queryKey: ['me'] })
    void queryClient.invalidateQueries({ queryKey: ['world', 'status'] })
  }

  const previewMutation = useMutation({
    mutationFn: (request: OrderRequest) => marketApi.previewOrder(request),
    onSuccess: (data, request) => {
      setPrepared({ key: requestKey(request), data })
      setError(null)
    },
    onError: (err) => {
      setPrepared(null)
      setError(err)
      toast.error(
        isApiError(err) ? `${err.code}: ${err.message}` : errorMessage(err),
        'Preview rejected',
      )
    },
  })

  const submitMutation = useMutation({
    mutationFn: (request: OrderRequest) => marketApi.placeOrder(request),
    onSuccess: (data) => {
      const filled = data.order.filled_qty
      const total = data.order.qty
      const summary =
        data.order.status === 'filled'
          ? `${data.order.side.toUpperCase()} ${data.order.kind} filled ${formatQty(filled)} / ${formatQty(total)}`
          : data.order.status === 'cancelled'
            ? `${data.order.side.toUpperCase()} ${data.order.kind} IOC finished — ${formatQty(filled)} / ${formatQty(total)} filled, remainder cancelled`
            : `${data.order.side.toUpperCase()} ${data.order.kind} ${data.order.status.replace('_', ' ')} — ${formatQty(filled)} / ${formatQty(total)} filled`
      toast.success(
        `${summary}${data.trades.length > 0 ? ` · ${data.trades.length} fill(s) printed to the Tape` : ''}.`,
        'Order accepted',
      )
      setPrepared(null)
      setError(null)
      setLastOrder(data)
      invalidate()
    },
    onError: (err) => {
      setError(err)
      toast.error(
        isApiError(err) ? `${err.code}: ${err.message}` : errorMessage(err),
        'Order rejected',
      )
      // Price/book may have moved; drop the stale preview so the user re-previews.
      setPrepared(null)
      invalidate()
    },
  })

  const freshPreview = (request: OrderRequest | null): OrderPreviewResponse | null => {
    if (!request || !prepared) {
      return null
    }
    return prepared.key === requestKey(request) ? prepared.data : null
  }

  return {
    preview: async (request: OrderRequest) => {
      if (previewLock.current) {
        return
      }
      previewLock.current = true
      setError(null)
      try {
        await previewMutation.mutateAsync(request)
      } catch {
        // onError surfaces the rejection.
      } finally {
        previewLock.current = false
      }
    },
    submit: async (request: OrderRequest) => {
      if (submitLock.current) {
        return
      }
      submitLock.current = true
      setError(null)
      try {
        await submitMutation.mutateAsync(request)
      } catch {
        // onError surfaces the rejection.
      } finally {
        submitLock.current = false
      }
    },
    previewing: previewMutation.isPending,
    submitting: submitMutation.isPending,
    error,
    freshPreview,
    lastOrder,
  }
}
