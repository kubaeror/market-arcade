import { useEffect, useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Handshake, Lock, ShieldAlert } from 'lucide-react'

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
import { cn } from '../../lib/cn'
import { formatUsd, parseUsdToCents } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import { clearSelection, normalizeSelectableInventory, type ItemSelection } from '../../lib/items'
import { quietPctLabel } from '../../lib/quiet'
import { prettySkuName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { QuantityStepper } from '../ui/QuantityControls'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { ItemPicker } from '../venues/ItemPicker'
import { QuietQuoteSummary } from './QuietQuoteSummary'
import { QuietTermsPanel } from './QuietTermsPanel'
import { QuietReceivePicker } from './QuietReceivePicker'

export type QuietBuilderSpec =
  | { mode: 'general'; counterpartyId?: string }
  | { mode: 'indication'; indication: QuietIndication }
  | { mode: 'counter'; deal: QuietDeal }

export type QuietBuilderRequest = QuietBuilderSpec & { key: number }

interface QuietDealBuilderProps {
  request: QuietBuilderRequest
  counterparties: QuietCounterpartyInventory[]
  counterpartiesLoading: boolean
  coolingOff: boolean
  onDone: (deal: QuietDeal) => void
}

function parseTopup(raw: string): { cents: number | null; error: string | null } {
  const trimmed = raw.trim()
  if (!trimmed) {
    return { cents: 0, error: null }
  }
  if (/^\$?0+(\.0{1,2})?$/.test(trimmed.replace(/[,\s]/g, ''))) {
    return { cents: 0, error: null }
  }
  const cents = parseUsdToCents(trimmed)
  return cents == null
    ? { cents: null, error: 'Enter a USD amount like 12.50' }
    : { cents, error: null }
}

function parsePct(raw: string): { bps: number | null; error: string | null } {
  const trimmed = raw.trim()
  if (!trimmed) {
    return { bps: null, error: null }
  }
  if (!/^\d+(\.\d{0,2})?$/.test(trimmed)) {
    return { bps: null, error: 'Enter a percent like 98.50' }
  }
  const pct = Number(trimmed)
  const bps = Math.round(pct * 100)
  if (bps < 1 || bps > 30_000) {
    return { bps: null, error: 'Percent of FVM must be between 0.01 and 300.' }
  }
  return { bps, error: null }
}

function bpsToInput(bps: number): string {
  const pct = bps / 100
  return Number.isInteger(pct) ? String(pct) : pct.toFixed(2).replace(/0+$/, '').replace(/\.$/, '')
}

function unitCount(selection: ItemSelection): number {
  return selection.instances.length + selection.stacks.reduce((sum, line) => sum + line.qty, 0)
}

export function QuietDealBuilder({
  request,
  counterparties,
  counterpartiesLoading,
  coolingOff,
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
    counterDeal && counterDeal.profile_topup_cents > 0 ? (counterDeal.profile_topup_cents / 100).toFixed(2) : '',
  )
  const [counterpartyTopup, setCounterpartyTopup] = useState(
    counterDeal && counterDeal.counterparty_topup_cents > 0
      ? (counterDeal.counterparty_topup_cents / 100).toFixed(2)
      : '',
  )
  const [message, setMessage] = useState(counterDeal?.message ?? '')
  const [preview, setPreview] = useState<QuietQuotePreview | null>(null)
  const [previewError, setPreviewError] = useState<unknown>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [previewNonce, setPreviewNonce] = useState(0)
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [submitError, setSubmitError] = useState<unknown>(null)

  useEffect(() => {
    if (!counterpartyId && counterparties.length > 0) {
      setCounterpartyId(counterparties[0].id)
    }
  }, [counterpartyId, counterparties])

  const inventory = useMemo(
    () => normalizeSelectableInventory(inventoryQuery.data?.items ?? []),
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

  const giveTopupParsed = useMemo(() => parseTopup(profileTopup), [profileTopup])
  const cpTopupParsed = useMemo(() => parseTopup(counterpartyTopup), [counterpartyTopup])
  const givePctParsed = useMemo(() => parsePct(givePct), [givePct])
  const receivePctParsed = useMemo(() => parsePct(receivePct), [receivePct])
  const topupError = giveTopupParsed.error ?? cpTopupParsed.error
  const pctError = givePctParsed.error ?? receivePctParsed.error

  const bidQty = unitCount(give)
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

  useEffect(() => {
    if (!hasTerms || !termsSignature) {
      setPreview(null)
      setPreviewError(null)
      setPreviewLoading(false)
      return
    }
    let cancelled = false
    setPreviewLoading(true)
    setPreviewError(null)
    const timer = window.setTimeout(() => {
      const call =
        mode === 'indication' && indicationBody
          ? quietApi.indicationQuote(indicationBody)
          : dealBody
            ? quietApi.quote(dealBody)
            : null
      if (!call) {
        setPreviewLoading(false)
        return
      }
      call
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
    // termsSignature captures body; mode narrows the response shape; nonce refreshes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [termsSignature, hasTerms, mode, previewNonce])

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
        toast.info(`${deal.label} · ${deal.status.replace(/_/g, ' ')}.`, 'Quiet offer updated')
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
    setPreview(null)
    setPreviewError(null)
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
      <Panel
        title="You give"
        subtitle={
          indication?.side === 'bid'
            ? `Indication requires ${indicationQty} unit${indicationQty === 1 ? '' : 's'} of ${prettySkuName(indication.sku)}`
            : 'Items from your unlocked inventory'
        }
        icon={<Handshake className="size-4" />}
        action={
          !lockedForIndication ? (
            <Button variant="ghost" size="xs" onClick={resetTerms}>
              Clear
            </Button>
          ) : null
        }
      >
        <div className="space-y-3">
          {mode === 'indication' && indication ? (
            <div className="rounded-xl border border-gold/25 bg-gold/6 p-3">
              <div className="flex items-center justify-between gap-2">
                <div>
                  <p className="micro-label text-gold/80">
                    {indication.side === 'bid' ? 'Quiet bid' : 'Quiet ask'} · {indication.label}
                  </p>
                  <p className="mt-0.5 font-display text-sm font-semibold text-text">
                    {prettySkuName(indication.sku)}
                  </p>
                  <p className="mt-0.5 text-[11px] text-text3">
                    {indication.side === 'bid'
                      ? `Counterparty bids ${quietPctLabel(indication.pct_bps)} · ${indication.qty_remaining} unit(s) left`
                      : `Counterparty asks ${quietPctLabel(indication.pct_bps)} · ${indication.qty_remaining} unit(s) left`}
                  </p>
                </div>
                <Badge tone="gold">{indication.side.toUpperCase()}</Badge>
              </div>
              <div className="mt-3 flex items-center justify-between gap-2">
                <span className="text-[11px] text-text2">Units to trade</span>
                <QuantityStepper
                  value={indicationQty}
                  min={1}
                  max={Math.max(1, indication.qty_remaining)}
                  onChange={setIndicationQty}
                  label="Indication quantity"
                  className="[&_button]:size-7 [&_button]:text-xs [&_input]:h-7 [&_input]:w-12 [&_input]:text-xs"
                />
              </div>
            </div>
          ) : (
            <label className="block space-y-1">
              <span className="micro-label text-text3">+ Vault Balance top-up</span>
              <div className="relative">
                <span className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-xs text-text3">$</span>
                <input
                  value={profileTopup}
                  onChange={(event) => setProfileTopup(event.target.value)}
                  inputMode="decimal"
                  placeholder="0.00"
                  aria-label="Your Vault top-up"
                  className={cn(
                    'num h-9 w-full rounded-control border bg-bg/70 pr-3 pl-7 text-sm text-text outline-none',
                    giveTopupParsed.error ? 'border-loss/60' : 'border-line focus:border-gold/50',
                  )}
                />
              </div>
              {giveTopupParsed.error && <span className="text-[11px] text-loss">{giveTopupParsed.error}</span>}
            </label>
          )}

          {mode === 'indication' && indication?.side === 'ask' ? (
            <div className="rounded-xl border border-line bg-bg/50 p-4 text-xs leading-relaxed text-text2">
              This is a counterparty <span className="font-semibold text-text">ask</span>. You pay from your Vault
              Balance and receive the items; no items leave your inventory. Review the quote for required Vault
              Balance, Cipher’s cut, Exposure and leak risk.
            </div>
          ) : (
            <>
              {mode === 'indication' && bidQty !== indicationQty && (
                <p className="rounded-control border border-warn/30 bg-warn/8 px-3 py-2 text-[11px] text-warn">
                  Selected {bidQty} of {indicationQty} required unit{indicationQty === 1 ? '' : 's'} for this bid.
                </p>
              )}
              <ItemPicker
                items={mode === 'indication' ? indicationInventory : inventory}
                selection={give}
                onChange={setGive}
                emptyTitle={
                  mode === 'indication' ? 'No matching items in inventory' : 'No available inventory'
                }
                emptyDescription={
                  mode === 'indication'
                    ? `You need unlocked units of ${indication ? prettySkuName(indication.sku) : 'the indicated SKU'} to fulfill this bid.`
                    : 'Locked, listed or escrowed items cannot be traded quietly.'
                }
                heightClass="max-h-[360px]"
              />
            </>
          )}
        </div>
      </Panel>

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
                    cpTopupParsed.error ? 'border-loss/60' : 'border-line focus:border-gold/50',
                  )}
                />
              </div>
              {cpTopupParsed.error && <span className="text-[11px] text-loss">{cpTopupParsed.error}</span>}
            </label>
          )}
          {mode === 'indication' && indication ? (
            <div className="rounded-xl border border-line bg-bg/50 p-4 text-xs leading-relaxed text-text2">
              The counterparty delivers{' '}
              <span className="font-semibold text-text">
                {indicationQty} × {prettySkuName(indication.sku)}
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
          setPreview(null)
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
        onApplyCounterTopup={(cents) => setProfileTopup((cents / 100).toFixed(2))}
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

      <ConfirmDialog
        open={confirmOpen && preview != null}
        onClose={() => {
          if (!mutation.isPending) {
            setConfirmOpen(false)
          }
        }}
        title={
          mode === 'counter'
            ? 'Send Quiet counter offer?'
            : mode === 'indication'
              ? 'Confirm Quiet deal?'
              : 'Send Quiet offer?'
        }
        description="This is a private, financial transaction. Once accepted it settles atomically and cannot be reversed."
        confirmLabel={
          mode === 'counter'
            ? 'Send counter offer'
            : mode === 'indication'
              ? 'Confirm Quiet deal'
              : 'Send Quiet offer'
        }
        variant="primary"
        loading={mutation.isPending}
        disabled={!canSubmit}
        onConfirm={() => mutation.mutate()}
      >
        {preview && (
          <div className="space-y-3">
            <QuietQuoteSummary preview={preview} />
            <div className="flex items-start gap-2 rounded-xl border border-warn/35 bg-warn/8 px-3 py-2.5 text-[11px] leading-relaxed text-warn">
              <ShieldAlert className="mt-0.5 size-4 shrink-0" aria-hidden />
              <div>
                <p className="font-semibold">Explicit quiet-trade warning</p>
                <p className="text-text2">
                  No public print, tape entry, FVM move or SSE event is emitted. Cipher’s cut is charged from your
                  Vault Balance. Exposure rises by{' '}
                  <span className="num">{preview.exposure_after - preview.exposure_before}</span> to{' '}
                  <span className="num">{preview.exposure_after}</span>/100, with an estimated leak chance of{' '}
                  <span className="num">{(preview.leak_chance_bps / 100).toFixed(2)}%</span>. A leak can surface a
                  Rumor, Whale Watch or named Exposé and move markets later. Received items are locked for 30 game
                  minutes.
                </p>
              </div>
            </div>
            {submitError != null && <InlineError error={submitError} />}
          </div>
        )}
      </ConfirmDialog>
    </div>
  )
}
