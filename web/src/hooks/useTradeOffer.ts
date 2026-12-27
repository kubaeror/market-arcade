import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'

import { errorMessage } from '../api/client'
import { exchangeApi } from '../api/endpoints'
import type {
  ExchangeOffer,
  ExchangeOfferRequest,
  ExchangeOfferStatus,
  ExchangePreview,
  TradeInventoryItem,
} from '../api/types'
import { useToast } from '../components/ui/ToastContext'
import { useKeyedAsync } from './useKeyedAsync'
import { useResetOnChange } from './useResetOnChange'
import { centsToInput } from '../lib/format'
import { invalidateVenues } from '../lib/invalidation'
import {
  clearSelection,
  selectionUnitCount,
  setSelectionStackQty,
  toggleSelectionInstance,
  type ItemSelection,
} from '../lib/items'
import { buildTradeOfferRequest, parseTopupInput, tradeStatusToast } from '../lib/trade'
import { isLockedForNonMarket } from '../lib/locks'

export interface TradeOfferNotice {
  tone: 'success' | 'info' | 'warning'
  title: string
  message: string
}

export interface UseTradeOfferOptions {
  /** Allow submitting offers the partner will decline (legacy Exchange builder semantics). */
  allowDeclineSubmit?: boolean
  /** Called after a successful create/counter so pages can redirect or refresh. */
  onCreated?: (offer: ExchangeOffer) => void
  /** Toast title for failed mutations. */
  errorTitle?: string
  /** Status toast helper override (Exchange builder keeps its own copy). */
  noticeForStatus?: (status: ExchangeOfferStatus) => TradeOfferNotice
}

export interface TradeOfferController {
  give: ItemSelection
  setGive: (next: ItemSelection) => void
  receive: ItemSelection
  setReceive: (next: ItemSelection) => void
  toggleSiteItem: (item: TradeInventoryItem) => void
  setReceiveStackQty: (sku: string, qty: number, maxQty: number) => void
  profileTopup: string
  setProfileTopup: (value: string) => void
  partnerTopup: string
  setPartnerTopup: (value: string) => void
  autoCover: boolean
  setAutoCover: (value: boolean) => void
  preview: ExchangePreview | null
  previewLoading: boolean
  previewError: unknown
  retryPreview: () => void
  confirmOpen: boolean
  setConfirmOpen: (open: boolean) => void
  submitError: unknown
  setSubmitError: (error: unknown) => void
  lastOffer: ExchangeOffer | null
  setLastOffer: (offer: ExchangeOffer | null) => void
  mutation: ReturnType<typeof useMutation<ExchangeOffer, unknown, ExchangeOfferRequest>>
  profileTopupParsed: ReturnType<typeof parseTopupInput>
  partnerTopupParsed: ReturnType<typeof parseTopupInput>
  topupError: string | null
  giveCount: number
  receiveCount: number
  hasTerms: boolean
  requestBody: ExchangeOfferRequest | null
  canSubmit: boolean
  clearOffer: () => void
  coverCounter: (cents: number) => void
  message: string
  setMessage: (value: string) => void
  counterId: string | null
  setCounterId: (id: string | null) => void
}

/** Offer selection, top-ups, server preview, auto-cover, counter draft and submit state. */
export function useTradeOffer(
  partnerId: string,
  options: UseTradeOfferOptions = {},
): TradeOfferController {
  const queryClient = useQueryClient()
  const toast = useToast()
  const [give, setGive] = useState<ItemSelection>(clearSelection())
  const [receive, setReceive] = useState<ItemSelection>(clearSelection())
  const [profileTopup, setProfileTopup] = useState('')
  const [partnerTopup, setPartnerTopup] = useState('')
  const [autoCover, setAutoCover] = useState(false)
  const [previewNonce, setPreviewNonce] = useState(0)
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [submitError, setSubmitError] = useState<unknown>(null)
  const [lastOffer, setLastOffer] = useState<ExchangeOffer | null>(null)
  const [message, setMessage] = useState('')
  const [counterId, setCounterId] = useState<string | null>(null)

  // Reset selection/offer state whenever the partner changes.
  useResetOnChange(partnerId, () => {
    setGive(clearSelection())
    setReceive(clearSelection())
    setProfileTopup('')
    setPartnerTopup('')
    setAutoCover(false)
    setSubmitError(null)
    setConfirmOpen(false)
    setLastOffer(null)
    setMessage('')
    setCounterId(null)
  })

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
      message,
    })
  }, [partnerId, give, receive, profileTopupParsed.cents, partnerTopupParsed.cents, message])

  const termsSignature = useMemo(() => JSON.stringify(requestBody ?? null), [requestBody])

  const previewKey = requestBody && hasTerms ? `${termsSignature}:${previewNonce}` : null
  const {
    data: preview,
    error: previewError,
    loading: previewLoading,
  } = useKeyedAsync<ExchangePreview>(
    previewKey,
    () => exchangeApi.preview(requestBody as ExchangeOfferRequest),
    220,
  )

  // One-click auto-cover: when enabled, use the server's countered top-up
  // amount (never browser math) and re-preview until accepted.
  if (autoCover && preview && preview.decision === 'counter') {
    const counter = preview.counter_profile_topup_cents
    if (counter != null && parseTopupInput(profileTopup).cents !== counter) {
      setProfileTopup(centsToInput(counter))
    }
  }

  const mutation = useMutation<ExchangeOffer, unknown, ExchangeOfferRequest>({
    mutationFn: (body: ExchangeOfferRequest) => {
      if (counterId) {
        return exchangeApi.counterOffer(counterId, body)
      }
      return exchangeApi.createOffer(body)
    },
    onSuccess: (offer) => {
      invalidateVenues(queryClient)
      const notice = (options.noticeForStatus ?? tradeStatusToast)(offer.status)
      toast[notice.tone](notice.message, notice.title)
      setConfirmOpen(false)
      setSubmitError(null)
      setGive(clearSelection())
      setReceive(clearSelection())
      setProfileTopup('')
      setPartnerTopup('')
      setCounterId(null)
      setMessage('')
      setLastOffer(offer)
      options.onCreated?.(offer)
    },
    onError: (error) => {
      setSubmitError(error)
      toast.error(errorMessage(error), options.errorTitle ?? 'Trade not accepted')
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
    (options.allowDeclineSubmit === true ||
      preview?.decision === 'accept' ||
      preview?.decision === 'manual') &&
    !mutation.isPending

  const clearOffer = () => {
    setGive(clearSelection())
    setReceive(clearSelection())
    setProfileTopup('')
    setPartnerTopup('')
    setAutoCover(false)
    setSubmitError(null)
    setLastOffer(null)
    setConfirmOpen(false)
    setCounterId(null)
    setMessage('')
  }

  const toggleSiteItem = (item: TradeInventoryItem) => {
    if (isLockedForNonMarket(item)) {
      return
    }
    if (item.kind === 'instance') {
      setReceive(toggleSelectionInstance(receive, item.instance_id ?? ''))
    } else {
      const selectedQty = receive.stacks.find((line) => line.sku === item.sku)?.qty ?? 0
      setReceive(setSelectionStackQty(receive, item.sku, selectedQty > 0 ? 0 : item.qty, item.qty))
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
    setLastOffer,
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
    coverCounter: (cents: number) => setProfileTopup(centsToInput(cents)),
    message,
    setMessage,
    counterId,
    setCounterId,
  }
}
