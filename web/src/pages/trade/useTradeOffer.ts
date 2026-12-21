import { useEffect, useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'

import { errorMessage } from '../../api/client'
import { exchangeApi } from '../../api/endpoints'
import type {
  ExchangeOffer,
  ExchangeOfferRequest,
  ExchangePreview,
  TradeInventoryItem,
} from '../../api/types'
import { useToast } from '../../components/ui/ToastContext'
import { invalidateVenues } from '../../lib/invalidation'
import {
  clearSelection,
  selectionUnitCount,
  setSelectionStackQty,
  toggleSelectionInstance,
  type ItemSelection,
} from '../../lib/items'
import { buildTradeOfferRequest, parseTopupInput, tradeStatusToast } from '../../lib/trade'

/** Offer selection, top-ups, server preview, auto-cover and submit state. */
export function useTradeOffer(partnerId: string) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const [give, setGive] = useState<ItemSelection>(clearSelection())
  const [receive, setReceive] = useState<ItemSelection>(clearSelection())
  const [profileTopup, setProfileTopup] = useState('')
  const [partnerTopup, setPartnerTopup] = useState('')
  const [autoCover, setAutoCover] = useState(false)
  const [preview, setPreview] = useState<ExchangePreview | null>(null)
  const [previewError, setPreviewError] = useState<unknown>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [previewNonce, setPreviewNonce] = useState(0)
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [submitError, setSubmitError] = useState<unknown>(null)
  const [lastOffer, setLastOffer] = useState<ExchangeOffer | null>(null)

  // Reset selection/offer state whenever the partner changes.
  useEffect(() => {
    setGive(clearSelection())
    setReceive(clearSelection())
    setProfileTopup('')
    setPartnerTopup('')
    setAutoCover(false)
    setPreview(null)
    setPreviewError(null)
    setPreviewLoading(false)
    setSubmitError(null)
    setConfirmOpen(false)
    setLastOffer(null)
  }, [partnerId])

  const profileTopupParsed = useMemo(() => parseTopupInput(profileTopup), [profileTopup])
  const partnerTopupParsed = useMemo(() => parseTopupInput(partnerTopup), [partnerTopup])
  const topupError = profileTopupParsed.error ?? partnerTopupParsed.error
  const giveCount = selectionUnitCount(give)
  const receiveCount = selectionUnitCount(receive)
  const hasTerms =
    give.instances.length > 0 ||
    give.stacks.length > 0 ||
    receive.instances.length > 0 ||
    receive.stacks.length > 0 ||
    (profileTopupParsed.cents ?? 0) > 0 ||
    (partnerTopupParsed.cents ?? 0) > 0

  const requestBody = useMemo<ExchangeOfferRequest | null>(() => {
    if (profileTopupParsed.cents == null || partnerTopupParsed.cents == null) {
      return null
    }
    return buildTradeOfferRequest({
      partnerId,
      giveInstances: give.instances,
      giveStacks: give.stacks,
      receiveInstances: receive.instances,
      receiveStacks: receive.stacks,
      profileTopupCents: profileTopupParsed.cents,
      partnerTopupCents: partnerTopupParsed.cents,
    })
  }, [partnerId, give, receive, profileTopupParsed.cents, partnerTopupParsed.cents])

  const termsSignature = useMemo(() => JSON.stringify(requestBody ?? null), [requestBody])

  useEffect(() => {
    if (!requestBody || !hasTerms) {
      setPreview(null)
      setPreviewError(null)
      setPreviewLoading(false)
      return
    }
    let cancelled = false
    setPreviewLoading(true)
    setPreviewError(null)
    const timer = window.setTimeout(() => {
      exchangeApi
        .preview(requestBody)
        .then((response) => {
          if (!cancelled) {
            setPreview(response)
            setPreviewLoading(false)
          }
        })
        .catch((error: unknown) => {
          if (!cancelled) {
            setPreview(null)
            setPreviewError(error)
            setPreviewLoading(false)
          }
        })
    }, 220)
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
    // termsSignature captures the full request body.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [termsSignature, hasTerms, previewNonce])

  // One-click auto-cover: when enabled, use the server's countered top-up
  // amount (never browser math) and re-preview until accepted.
  useEffect(() => {
    if (!autoCover || !preview || preview.decision !== 'counter') {
      return
    }
    const counter = preview.counter_profile_topup_cents
    if (counter == null) {
      return
    }
    if (parseTopupInput(profileTopup).cents === counter) {
      return
    }
    setProfileTopup((counter / 100).toFixed(2))
  }, [autoCover, preview, profileTopup])

  const mutation = useMutation({
    mutationFn: (body: ExchangeOfferRequest) => exchangeApi.createOffer(body),
    onSuccess: (offer) => {
      invalidateVenues(queryClient)
      const notice = tradeStatusToast(offer.status)
      toast[notice.tone](notice.message, notice.title)
      setConfirmOpen(false)
      setSubmitError(null)
      setGive(clearSelection())
      setReceive(clearSelection())
      setProfileTopup('')
      setPartnerTopup('')
      setAutoCover(false)
      setPreview(null)
      setLastOffer(offer)
    },
    onError: (error) => {
      setSubmitError(error)
      toast.error(errorMessage(error), 'Trade not accepted')
    },
  })

  const canSubmit =
    Boolean(preview) &&
    Boolean(requestBody) &&
    !previewLoading &&
    !topupError &&
    preview?.items_valid === true &&
    preview?.profile_can_afford === true &&
    preview?.partner_can_afford === true &&
    (preview?.decision === 'accept' || preview?.decision === 'manual') &&
    !mutation.isPending

  const clearOffer = () => {
    setGive(clearSelection())
    setReceive(clearSelection())
    setProfileTopup('')
    setPartnerTopup('')
    setAutoCover(false)
    setPreview(null)
    setPreviewError(null)
    setSubmitError(null)
    setLastOffer(null)
    setConfirmOpen(false)
  }

  const toggleSiteItem = (item: TradeInventoryItem) => {
    if (item.locked) {
      return
    }
    if (item.kind === 'instance') {
      setReceive(toggleSelectionInstance(receive, item.instance_id ?? ''))
    } else {
      const selectedQty = receive.stacks.find((line) => line.sku === item.sku)?.qty ?? 0
      setReceive(setSelectionStackQty(receive, item.sku, selectedQty > 0 ? 0 : 1, item.qty))
    }
  }

  const setReceiveStackQty = (sku: string, qty: number, maxQty: number) => {
    setReceive(setSelectionStackQty(receive, sku, qty, maxQty))
  }

  return {
    give,
    setGive,
    receive,
    setReceive,
    toggleSiteItem,
    setReceiveStackQty,
    profileTopup,
    setProfileTopup,
    partnerTopup,
    setPartnerTopup,
    autoCover,
    setAutoCover,
    preview,
    previewLoading,
    previewError,
    retryPreview: () => setPreviewNonce((value) => value + 1),
    confirmOpen,
    setConfirmOpen,
    submitError,
    setSubmitError,
    lastOffer,
    mutation,
    profileTopupParsed,
    partnerTopupParsed,
    topupError,
    giveCount,
    receiveCount,
    hasTerms,
    requestBody,
    canSubmit,
    clearOffer,
    coverCounter: (cents: number) => setProfileTopup((cents / 100).toFixed(2)),
  }
}
