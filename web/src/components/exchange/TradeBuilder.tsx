import { useEffect, useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { CircleDollarSign, Sparkles } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { exchangeApi } from '../../api/endpoints'
import type {
  ExchangeOffer,
  ExchangeOfferRequest,
  ExchangeOfferStatus,
  ExchangePreview,
} from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useContacts } from '../../hooks/queries'
import { useExchangePartners, usePartnerDetail } from '../../hooks/venueQueries'
import { cn } from '../../lib/cn'
import { exchangePreviewDecisionMeta } from '../../lib/exchange'
import { formatUsd, parseUsdToCents } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import {
  clearSelection,
  normalizeSelectableInventory,
  type ItemSelection,
} from '../../lib/items'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { ItemPicker } from '../venues/ItemPicker'
import { ExchangeSummaryPanel, SummaryRow } from './ExchangeSummary'
import { PartnerReceivePicker } from './PartnerReceivePicker'
import { PartnerSelectorPanel } from './PartnerSelector'

export interface ExchangeDraft {
  offer: ExchangeOffer
  counterId: string
}

interface TradeBuilderProps {
  profileId: string
  vaultBalanceCents: number
  draft: ExchangeDraft | null
  initialPartnerId?: string
  onDraftConsumed: () => void
  onCreated: (offer: ExchangeOffer) => void
}

function parseTopupInput(raw: string): { cents: number | null; error: string | null } {
  const trimmed = raw.trim()
  if (!trimmed) {
    return { cents: 0, error: null }
  }
  if (/^\$?0+(\.0{1,2})?$/.test(trimmed.replace(/[,\s]/g, ''))) {
    return { cents: 0, error: null }
  }
  const cents = parseUsdToCents(trimmed)
  if (cents == null) {
    return { cents: null, error: 'Enter a USD amount like 12.50' }
  }
  return { cents, error: null }
}

function statusToast(status: ExchangeOfferStatus): { tone: 'success' | 'info' | 'warning'; title: string; message: string } {
  switch (status) {
    case 'accepted':
      return {
        tone: 'success',
        title: 'Trade accepted',
        message: 'The offer settled immediately — items and Vault top-ups moved atomically.',
      }
    case 'countered':
      return {
        tone: 'warning',
        title: 'Partner countered',
        message: 'Open the offer in your inbox to review the requested top-up.',
      }
    case 'declined':
      return {
        tone: 'warning',
        title: 'Offer declined',
        message: 'The partner declined these terms. Adjust the offer and try again.',
      }
    default:
      return {
        tone: 'info',
        title: 'Offer sent',
        message: 'Waiting in the other profile’s inbox for manual acceptance.',
      }
  }
}

export function TradeBuilder({
  profileId,
  vaultBalanceCents,
  draft,
  initialPartnerId,
  onDraftConsumed,
  onCreated,
}: TradeBuilderProps) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const partnersQuery = useExchangePartners()
  const contactsQuery = useContacts()
  const inventoryQuery = useInventoryList({ group_by: 'none' })

  const [partnerId, setPartnerId] = useState(initialPartnerId ?? 'trade_desk')
  const [counterId, setCounterId] = useState<string | null>(null)
  const [give, setGive] = useState<ItemSelection>(clearSelection())
  const [receive, setReceive] = useState<ItemSelection>(clearSelection())
  const [profileTopup, setProfileTopup] = useState('')
  const [partnerTopup, setPartnerTopup] = useState('')
  const [message, setMessage] = useState('')
  const [preview, setPreview] = useState<ExchangePreview | null>(null)
  const [previewError, setPreviewError] = useState<unknown>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [previewNonce, setPreviewNonce] = useState(0)
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [submitError, setSubmitError] = useState<unknown>(null)

  const partners = useMemo(() => partnersQuery.data?.items ?? [], [partnersQuery.data?.items])
  const inventory = useMemo(
    () => normalizeSelectableInventory(inventoryQuery.data?.items ?? []),
    [inventoryQuery.data?.items],
  )
  const contactsById = useMemo(
    () => new Map((contactsQuery.data?.items ?? []).map((contact) => [contact.id, contact])),
    [contactsQuery.data?.items],
  )

  useEffect(() => {
    if (initialPartnerId) {
      setPartnerId(initialPartnerId)
    }
  }, [initialPartnerId])

  // Prefill the builder when the user clicks Counter on an inbox offer.
  useEffect(() => {
    if (!draft) {
      return
    }
    const offer = draft.offer
    const mine = offer.profile_id === profileId
    setPartnerId(mine ? offer.partner_id : `profile_${offer.profile_id}`)
    setCounterId(draft.counterId)
    setGive({
      instances: mine ? offer.profile_gives_instances : offer.profile_receives_instances,
      stacks: mine ? offer.profile_gives_stacks : offer.profile_receives_stacks,
    })
    setReceive({
      instances: mine ? offer.profile_receives_instances : offer.profile_gives_instances,
      stacks: mine ? offer.profile_receives_stacks : offer.profile_gives_stacks,
    })
    setProfileTopup(offer.profile_topup_cents > 0 ? (offer.profile_topup_cents / 100).toFixed(2) : '')
    setPartnerTopup(offer.partner_topup_cents > 0 ? (offer.partner_topup_cents / 100).toFixed(2) : '')
    setMessage(offer.message ?? '')
    setSubmitError(null)
    onDraftConsumed()
  }, [draft, profileId, onDraftConsumed])

  const selectedPartner = useMemo(
    () => partners.find((partner) => partner.id === partnerId) ?? null,
    [partners, partnerId],
  )
  const partnerDetail = usePartnerDetail(selectedPartner ? partnerId : null)
  const partnerInventory = partnerDetail.data?.inventory ?? []

  useEffect(() => {
    if (!partnersQuery.data || selectedPartner || partners.length === 0) {
      return
    }
    const fallback = partners.find((partner) => partner.unlocked && partner.id === 'trade_desk')
      ?? partners.find((partner) => partner.unlocked)
    if (fallback) {
      setPartnerId(fallback.id)
    }
  }, [partners, partnersQuery.data, selectedPartner])

  const profileTopupParsed = useMemo(() => parseTopupInput(profileTopup), [profileTopup])
  const partnerTopupParsed = useMemo(() => parseTopupInput(partnerTopup), [partnerTopup])
  const topupError = profileTopupParsed.error ?? partnerTopupParsed.error
  const hasTerms =
    give.instances.length > 0 ||
    give.stacks.length > 0 ||
    receive.instances.length > 0 ||
    receive.stacks.length > 0 ||
    (profileTopupParsed.cents ?? 0) > 0 ||
    (partnerTopupParsed.cents ?? 0) > 0

  const requestBody = useMemo<ExchangeOfferRequest | null>(() => {
    if (!selectedPartner || profileTopupParsed.cents == null || partnerTopupParsed.cents == null) {
      return null
    }
    return {
      partner_id: selectedPartner.id,
      give_instances: give.instances,
      give_stacks: give.stacks,
      receive_instances: receive.instances,
      receive_stacks: receive.stacks,
      profile_topup_cents: profileTopupParsed.cents,
      partner_topup_cents: partnerTopupParsed.cents,
      message: message.trim(),
    }
  }, [selectedPartner, give, receive, profileTopupParsed.cents, partnerTopupParsed.cents, message])

  const termsSignature = useMemo(
    () => JSON.stringify(requestBody ?? null),
    [requestBody],
  )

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
    }, 260)
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
    // termsSignature captures the full request body; previewNonce forces refresh.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [termsSignature, hasTerms, previewNonce])

  const mutation = useMutation({
    mutationFn: async (body: ExchangeOfferRequest) => {
      if (counterId) {
        return exchangeApi.counterOffer(counterId, body)
      }
      return exchangeApi.createOffer(body)
    },
    onSuccess: (offer) => {
      invalidateVenues(queryClient)
      const notice = statusToast(offer.status)
      toast[notice.tone](notice.message, notice.title)
      setConfirmOpen(false)
      setSubmitError(null)
      setCounterId(null)
      setGive(clearSelection())
      setReceive(clearSelection())
      setProfileTopup('')
      setPartnerTopup('')
      setMessage('')
      setPreview(null)
      onCreated(offer)
    },
    onError: (error) => {
      setSubmitError(error)
      toast.error(errorMessage(error), 'Offer not sent')
    },
  })

  const resetTerms = () => {
    setCounterId(null)
    setGive(clearSelection())
    setReceive(clearSelection())
    setProfileTopup('')
    setPartnerTopup('')
    setMessage('')
    setPreview(null)
    setPreviewError(null)
    setSubmitError(null)
  }

  const canSubmit =
    Boolean(preview) &&
    !previewLoading &&
    !topupError &&
    preview?.items_valid === true &&
    preview?.profile_can_afford === true &&
    preview?.partner_can_afford === true &&
    !mutation.isPending

  const decisionMeta = preview ? exchangePreviewDecisionMeta(preview.decision) : null
  const proposerDecision =
    preview && counterId === null && preview.partner.kind === 'profile'
      ? exchangePreviewDecisionMeta('manual')
      : decisionMeta

  const selectedUnits =
    give.instances.length +
    give.stacks.reduce((sum, line) => sum + line.qty, 0) +
    receive.instances.length +
    receive.stacks.reduce((sum, line) => sum + line.qty, 0)

  return (
    <div className="space-y-4">
      <PartnerSelectorPanel
        partners={partners}
        selectedId={partnerId}
        contactsById={contactsById}
        loading={partnersQuery.isLoading}
        error={partnersQuery.isError ? partnersQuery.error : null}
        onRetry={() => void partnersQuery.refetch()}
        onSelect={(partner) => {
          setPartnerId(partner.id)
          setCounterId(null)
          setPreview(null)
          setSubmitError(null)
        }}
      />

      <div
        data-testid="trade-builder-columns"
        className="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1fr)_350px_minmax(0,1fr)]"
      >
        <Panel
          className="min-w-0"
          title="You give"
        subtitle={`${give.instances.length} instance${give.instances.length === 1 ? '' : 's'} · ${give.stacks.reduce((sum, line) => sum + line.qty, 0)} stack units`}
        icon={<CircleDollarSign className="size-4" />}
        action={
          selectedUnits > 0 ? (
            <Button variant="ghost" size="xs" onClick={resetTerms}>
              Clear all
            </Button>
          ) : null
        }
      >
        <div className="space-y-3">
          <label className="block space-y-1">
            <span className="micro-label text-text3">+ Vault Balance top-up</span>
            <div className="relative">
              <span className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-xs text-text3">$</span>
              <input
                value={profileTopup}
                onChange={(event) => setProfileTopup(event.target.value)}
                inputMode="decimal"
                placeholder="0.00"
                aria-label="Your Vault top-up amount"
                className={cn(
                  'num h-9 w-full rounded-control border bg-bg/70 pr-3 pl-7 text-sm text-text outline-none',
                  profileTopupParsed.error ? 'border-loss/60' : 'border-line focus:border-cyan/50',
                )}
              />
            </div>
            <span className="flex items-center justify-between text-[10px] text-text3">
              <span>From your Vault Balance · settled with commission</span>
              <span className="num">Available {formatUsd(vaultBalanceCents)}</span>
            </span>
            {profileTopupParsed.error && <span className="block text-[11px] text-loss">{profileTopupParsed.error}</span>}
          </label>
          <p className="text-[11px] text-text3">
            Partner values your items using its own model — see the middle column for the server quote.
          </p>
          <ItemPicker
            items={inventory}
            selection={give}
            onChange={setGive}
            emptyTitle="No tradable inventory"
            emptyDescription="Locked, listed or escrowed items cannot be offered."
          />
        </div>
      </Panel>

      <ExchangeSummaryPanel
        selectedPartner={selectedPartner}
        selectedContact={selectedPartner?.contact ? contactsById.get(selectedPartner.contact) : undefined}
        counterId={counterId}
        hasTerms={hasTerms}
        topupError={topupError}
        preview={preview}
        previewError={previewError}
        previewLoading={previewLoading}
        onRetryPreview={() => setPreviewNonce((value) => value + 1)}
        onSetProfileTopup={setProfileTopup}
        message={message}
        onMessageChange={setMessage}
        submitError={submitError}
        canSubmit={canSubmit}
        isPending={mutation.isPending}
        onSubmit={() => {
          setSubmitError(null)
          setConfirmOpen(true)
        }}
      />

        <Panel
          className="min-w-0"
          title="You receive"
        subtitle={`${receive.instances.length} instance${receive.instances.length === 1 ? '' : 's'} · ${receive.stacks.reduce((sum, line) => sum + line.qty, 0)} stack units`}
        icon={<Sparkles className="size-4" />}
      >
        <div className="space-y-3">
          <label className="block space-y-1">
            <span className="micro-label text-text3">+ Partner Vault top-up to you</span>
            <div className="relative">
              <span className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-xs text-text3">$</span>
              <input
                value={partnerTopup}
                onChange={(event) => setPartnerTopup(event.target.value)}
                inputMode="decimal"
                placeholder="0.00"
                aria-label="Partner Vault top-up amount"
                className={cn(
                  'num h-9 w-full rounded-control border bg-bg/70 pr-3 pl-7 text-sm text-text outline-none',
                  partnerTopupParsed.error ? 'border-loss/60' : 'border-line focus:border-cyan/50',
                )}
              />
            </div>
            <span className="flex items-center justify-between text-[10px] text-text3">
              <span>Paid from the partner’s Vault Balance</span>
              {selectedPartner && <span className="num">Partner has {formatUsd(selectedPartner.vault_balance_cents)}</span>}
            </span>
            {partnerTopupParsed.error && <span className="block text-[11px] text-loss">{partnerTopupParsed.error}</span>}
          </label>
          {!selectedPartner ? (
            <p className="py-8 text-center text-xs text-text3">Select an unlocked partner to browse their inventory.</p>
          ) : partnerDetail.isLoading ? (
            <p className="py-8 text-center text-xs text-text3">Loading partner inventory…</p>
          ) : partnerDetail.isError ? (
            <InlineError error={partnerDetail.error} onRetry={() => void partnerDetail.refetch()} />
          ) : (
            <PartnerReceivePicker
              items={partnerInventory}
              selection={receive}
              onChange={setReceive}
            />
          )}
        </div>
        </Panel>
      </div>

      <ConfirmDialog
        open={confirmOpen && preview != null && requestBody != null && selectedPartner != null}
        onClose={() => {
          if (!mutation.isPending) {
            setConfirmOpen(false)
          }
        }}
        title={counterId ? 'Send counter offer?' : `Request trade with ${selectedPartner?.name ?? 'partner'}?`}
        description="This action is final once accepted by the partner."
        confirmLabel={counterId ? 'Send counter offer' : 'Request trade'}
        variant="primary"
        loading={mutation.isPending}
        onConfirm={() => {
          if (requestBody) {
            setSubmitError(null)
            mutation.mutate(requestBody)
          }
        }}
      >
        {preview && (
          <div className="space-y-2 text-xs">
            <SummaryRow label="You give (partner value)" value={formatUsd(preview.profile_gives_value_cents)} />
            <SummaryRow label="You receive (partner value)" value={formatUsd(preview.partner_gives_value_cents)} />
            <SummaryRow label="Exchange commission" value={formatUsd(preview.commission_cents)} />
            <SummaryRow label="Vault required" value={formatUsd(preview.profile_required_vault_cents)} />
            <SummaryRow
              label="Vault Balance after"
              value={formatUsd(preview.profile_vault_balance_cents - preview.profile_required_vault_cents)}
            />
            {proposerDecision && (
              <p className="pt-1 text-[11px] text-text2">
                <span className="font-semibold text-text">{proposerDecision.label}.</span> {proposerDecision.note}
              </p>
            )}
            {preview.decision === 'decline' && !counterId && selectedPartner?.kind !== 'profile' && (
              <p className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-[11px] text-loss">
                The partner is expected to decline these terms — you can still send the offer, or cancel and improve it.
              </p>
            )}
            {submitError != null && <InlineError error={submitError} />}
          </div>
        )}
      </ConfirmDialog>
    </div>
  )
}
