import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Lock } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { quietApi } from '../../api/endpoints'
import type {
  QuietCounterpartyInventory,
  QuietDeal,
  QuietDealRequest,
  QuietIndication,
  QuietIndicationRequest,
  QuietQuotePreview,
} from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { cn } from '../../lib/cn'
import { centsToInput, formatUsd } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import { clearSelection, normalizeSelectableInventory, type ItemSelection } from '../../lib/items'
import { countNonTradableItems } from '../../lib/tradability'
import { bpsToInput, parsePct, parseTopup, selectionUnitCount } from '../../lib/quietDealForm'
import { quietPctLabel, quietDealStatusLabel } from '../../lib/quiet'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Panel } from '../ui/Card'
import { useToast } from '../ui/ToastContext'
import { QuietDealConfirmDialog } from './QuietDealConfirmDialog'
import { QuietGivePanel } from './QuietGivePanel'
import { QuietTermsPanel } from './QuietTermsPanel'
import { QuietReceivePicker } from './QuietReceivePicker'

export type QuietBuilderSpec =
  | { mode: 'general'; counterpartyId?: string }
  | { mode: 'indication'; indication: QuietIndication }
  | { mode: 'counter'; deal: QuietDeal }

export type QuietBuilderRequest = QuietBuilderSpec & { key: number }

export interface QuietDealBuilderProps {
  request: QuietBuilderRequest
  counterparties: QuietCounterpartyInventory[]
  counterpartiesLoading: boolean
  coolingOff: boolean
  worldTimeMs?: number
  onDone: (deal: QuietDeal) => void
}

export function QuietDealBuilder({
  request,
  counterparties,
  counterpartiesLoading,
  coolingOff,
  worldTimeMs = 0,
  onDone,
}: QuietDealBuilderProps) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const inventoryQuery = useInventoryList({ group_by: 'none' })
  const mode = request.mode
  const indication = mode === 'indication' ? request.indication : null
  const counterDeal = mode === 'counter' ? request.deal : null
  const initialCounterpartyId =
    mode === 'general'
      ? request.counterpartyId ?? ''
      : mode === 'counter'
        ? request.deal.counterparty_id
        : request.indication.counterparty_id

  const [counterpartyId, setCounterpartyId] = useState(initialCounterpartyId)
  const [give, setGive] = useState<ItemSelection>(() =>
    counterDeal
      ? { instances: counterDeal.give_instances, stacks: counterDeal.give_stacks }
      : clearSelection(),
  )
  const [receive, setReceive] = useState<ItemSelection>(() =>
    counterDeal
      ? { instances: counterDeal.receive_instances, stacks: counterDeal.receive_stacks }
      : clearSelection(),
  )
  const [indicationQty, setIndicationQty] = useState(1)
  const [givePct, setGivePct] = useState(counterDeal ? bpsToInput(counterDeal.give_pct_bps) : '')
  const [receivePct, setReceivePct] = useState(counterDeal ? bpsToInput(counterDeal.receive_pct_bps) : '')
  const [profileTopup, setProfileTopup] = useState(
    counterDeal && counterDeal.profile_topup_cents > 0 ? centsToInput(counterDeal.profile_topup_cents) : '',
  )
  const [counterpartyTopup, setCounterpartyTopup] = useState(
    counterDeal && counterDeal.counterparty_topup_cents > 0
      ? centsToInput(counterDeal.counterparty_topup_cents)
      : '',
  )
  const [message, setMessage] = useState(counterDeal?.message ?? '')
  const [previewNonce, setPreviewNonce] = useState(0)
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [submitError, setSubmitError] = useState<unknown>(null)

  if (!counterpartyId && counterparties.length > 0) {
    setCounterpartyId(counterparties[0].id)
  }

  const inventory = useMemo(
    () => normalizeSelectableInventory(inventoryQuery.data?.items ?? [], worldTimeMs),
    [inventoryQuery.data?.items, worldTimeMs],
  )
  const hiddenNonTradableCount = useMemo(
    () => countNonTradableItems(inventoryQuery.data?.items ?? []),
    [inventoryQuery.data?.items],
  )
  const indicationInventory = useMemo(
    () => (indication ? inventory.filter((item) => item.sku === indication.sku) : []),
    [inventory, indication],
  )
  const selectedCounterparty = useMemo(
    () => counterparties.find((item) => item.id === counterpartyId) ?? null,
    [counterparties, counterpartyId],
  )
  const indicationName = indication
    ? itemDisplayName({
        name:
          indication.display_name ??
          indicationInventory.find((item) => item.sku === indication.sku)?.name,
        sku: indication.sku,
      })
    : null

  const giveTopupParsed = useMemo(() => parseTopup(profileTopup), [profileTopup])
  const cpTopupParsed = useMemo(() => parseTopup(counterpartyTopup), [counterpartyTopup])
  const givePctParsed = useMemo(() => parsePct(givePct), [givePct])
  const receivePctParsed = useMemo(() => parsePct(receivePct), [receivePct])
  const topupError = giveTopupParsed.error ?? cpTopupParsed.error
  const pctError = givePctParsed.error ?? receivePctParsed.error

  const bidQty = selectionUnitCount(give)
  const bidQtyValid = !indication || indication.side !== 'bid' || bidQty === indicationQty

  const dealBody = useMemo<QuietDealRequest | null>(() => {
    if (mode === 'indication' || !counterpartyId) {
      return null
    }
    if (giveTopupParsed.cents == null || cpTopupParsed.cents == null) {
      return null
    }
    if (givePctParsed.error || receivePctParsed.error) {
      return null
    }
    return {
      counterparty_id: counterpartyId,
      give_instances: give.instances,
      give_stacks: give.stacks,
      receive_instances: receive.instances,
      receive_stacks: receive.stacks,
      give_pct_bps: givePctParsed.bps,
      receive_pct_bps: receivePctParsed.bps,
      profile_topup_cents: giveTopupParsed.cents,
      counterparty_topup_cents: cpTopupParsed.cents,
      message: message.trim() || null,
    }
  }, [
    mode,
    counterpartyId,
    give,
    receive,
    givePctParsed,
    receivePctParsed,
    giveTopupParsed.cents,
    cpTopupParsed.cents,
    message,
  ])

  const indicationBody = useMemo<QuietIndicationRequest | null>(() => {
    if (!indication) {
      return null
    }
    if (indication.side === 'bid' && bidQty !== indicationQty) {
      return null
    }
    return {
      indication_id: indication.id,
      qty: indicationQty,
      give_instances: indication.side === 'bid' ? give.instances : [],
      give_stacks: indication.side === 'bid' ? give.stacks : [],
    }
  }, [indication, indicationQty, bidQty, give])

  const hasTerms =
    mode === 'indication'
      ? indicationBody != null && indicationQty > 0
      : give.instances.length > 0 ||
        give.stacks.length > 0 ||
        receive.instances.length > 0 ||
        receive.stacks.length > 0 ||
        (giveTopupParsed.cents ?? 0) > 0 ||
        (cpTopupParsed.cents ?? 0) > 0

  const termsSignature = useMemo(
    () => JSON.stringify(mode === 'indication' ? indicationBody : dealBody),
    [mode, indicationBody, dealBody],
  )

  const previewBodyReady =
    hasTerms &&
    Boolean(termsSignature) &&
    ((mode === 'indication' && indicationBody != null) || dealBody != null)
  const previewKey = previewBodyReady ? `${mode}:${termsSignature}:${previewNonce}` : null
  const {
    data: preview,
    error: previewError,
    loading: previewLoading,
  } = useKeyedAsync<QuietQuotePreview>(
    previewKey,
    () =>
      mode === 'indication' && indicationBody
        ? quietApi.indicationQuote(indicationBody)
        : quietApi.quote(dealBody as QuietDealRequest),
    260,
  )

  const mutation = useMutation({
    mutationFn: async () => {
      if (mode === 'indication' && indicationBody) {
        return quietApi.indicationExecute(indicationBody)
      }
      if (!dealBody) {
        throw new Error('Quiet deal is incomplete')
      }
      if (mode === 'counter' && counterDeal) {
        return quietApi.counterDeal(counterDeal.id, dealBody)
      }
      if (mode === 'general') {
        return quietApi.offer(dealBody)
      }
      return quietApi.execute(dealBody)
    },
    onSuccess: (deal) => {
      invalidateVenues(queryClient)
      setConfirmOpen(false)
      setSubmitError(null)
      if (deal.status === 'settled') {
        toast.success(
          `Quiet deal settled privately · cut ${formatUsd(deal.cut_cents)} · no public print.`,
          'Quiet deal settled',
        )
      } else if (deal.status === 'countered') {
        toast.warning(
          `Counterparty countered${deal.counter_profile_topup_cents != null ? ` — asks for +${formatUsd(deal.counter_profile_topup_cents)} Vault top-up` : ''}.`,
          'Quiet counteroffer',
        )
      } else if (deal.status === 'declined') {
        toast.warning(deal.decline_reason ?? 'The counterparty declined these terms.', 'Quiet deal declined')
      } else {
        toast.info(`${deal.label} · ${quietDealStatusLabel(deal.status)}.`, 'Quiet offer updated')
      }
      onDone(deal)
    },
    onError: (error) => {
      setSubmitError(error)
      toast.error(errorMessage(error), 'Quiet deal failed')
    },
  })

  const resetTerms = () => {
    setGive(clearSelection())
    setReceive(clearSelection())
    setGivePct('')
    setReceivePct('')
    setProfileTopup('')
    setCounterpartyTopup('')
    setMessage('')
    setSubmitError(null)
  }

  const canSubmit =
    Boolean(preview) &&
    !previewLoading &&
    !previewError &&
    !topupError &&
    !pctError &&
    bidQtyValid &&
    !coolingOff &&
    !preview?.cooling_off &&
    preview?.decision !== 'decline' &&
    (preview?.profile_vault_balance_cents ?? 0) >= (preview?.profile_required_vault_cents ?? 0) &&
    !mutation.isPending

  const counterpartyLabel =
    indication?.label ??
    counterDeal?.label ??
    selectedCounterparty?.label ??
    (counterpartiesLoading ? 'Loading counterparties…' : 'Select a counterparty')
  const archetypeKey =
    counterDeal?.archetype ?? selectedCounterparty?.archetype ?? null
  const receiveItems = selectedCounterparty?.items ?? []
  const lockedForIndication = mode === 'indication'

  return (
    <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_350px]">
      <QuietGivePanel
        mode={mode}
        indication={indication}
        indicationQty={indicationQty}
        onIndicationQtyChange={setIndicationQty}
        lockedForIndication={lockedForIndication}
        onClear={resetTerms}
        profileTopup={profileTopup}
        onProfileTopupChange={setProfileTopup}
        profileTopupError={giveTopupParsed.error}
        bidQty={bidQty}
        inventory={inventory}
        indicationInventory={indicationInventory}
        excludedNonTradableCount={hiddenNonTradableCount}
        worldTimeMs={worldTimeMs}
        give={give}
        onGiveChange={setGive}
      />

      <Panel
        title="You receive"
        subtitle={
          mode === 'indication'
            ? 'Supplied by the private counterparty per the indication'
            : 'Items from the counterparty’s private book'
        }
        icon={<Lock className="size-4" />}
      >
        <div className="space-y-3">
          {!lockedForIndication && (
            <label className="block space-y-1">
              <span className="micro-label text-text3">+ Counterparty Vault top-up to you</span>
              <div className="relative">
                <span className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-xs text-text3">$</span>
                <input
                  value={counterpartyTopup}
                  onChange={(event) => setCounterpartyTopup(event.target.value)}
                  inputMode="decimal"
                  placeholder="0.00"
                  aria-label="Counterparty Vault top-up"
                  className={cn(
                    'num h-9 w-full rounded-control border bg-bg/70 pr-3 pl-7 text-sm text-text outline-none',
                    cpTopupParsed.error ? 'border-loss/60' : 'border-line focus:border-lavender/50',
                  )}
                />
              </div>
              {cpTopupParsed.error && <span className="text-body-lg text-loss">{cpTopupParsed.error}</span>}
            </label>
          )}
          {mode === 'indication' && indication ? (
            <div className="rounded-card border border-line bg-bg/50 p-4 text-xs leading-relaxed text-text2">
              The counterparty delivers{' '}
              <span className="font-semibold text-text">
                {indicationQty} × {indicationName}
              </span>{' '}
              at {quietPctLabel(indication.pct_bps)}. Exact instance selection happens atomically at settlement.
            </div>
          ) : !counterpartyId ? (
            <p className="py-8 text-center text-xs text-text3">
              Select a counterparty to browse their private book.
            </p>
          ) : counterpartiesLoading ? (
            <p className="py-8 text-center text-xs text-text3">Loading counterparty book…</p>
          ) : (
            <QuietReceivePicker
              items={receiveItems}
              selection={receive}
              onChange={setReceive}
            />
          )}
        </div>
      </Panel>

      <QuietTermsPanel
        mode={mode}
        counterpartyLabel={counterpartyLabel}
        archetypeKey={archetypeKey}
        counterparties={counterparties}
        counterpartiesLoading={counterpartiesLoading}
        counterpartyId={counterpartyId}
        onSelectCounterparty={(id) => {
          setCounterpartyId(id)
          setReceive(clearSelection())
        }}
        counterDeal={counterDeal}
        lockedForIndication={lockedForIndication}
        givePct={givePct}
        onGivePctChange={setGivePct}
        givePctError={Boolean(givePctParsed.error)}
        receivePct={receivePct}
        onReceivePctChange={setReceivePct}
        receivePctError={Boolean(receivePctParsed.error)}
        pctError={pctError}
        coolingOff={coolingOff}
        topupError={topupError}
        hasTerms={hasTerms}
        indication={indication}
        preview={preview}
        previewError={previewError}
        previewLoading={previewLoading}
        onRetryPreview={() => setPreviewNonce((value) => value + 1)}
        onApplyCounterTopup={(cents) => setProfileTopup(centsToInput(cents))}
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

      <QuietDealConfirmDialog
        open={confirmOpen}
        mode={mode}
        preview={preview}
        canSubmit={canSubmit}
        isPending={mutation.isPending}
        submitError={submitError}
        onClose={() => {
          if (!mutation.isPending) {
            setConfirmOpen(false)
          }
        }}
        onConfirm={() => mutation.mutate()}
      />
    </div>
  )
}
