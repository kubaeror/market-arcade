import { useMemo, useState } from 'react'

import { formatUsd, pluralize } from '../../../lib/format'
import { Button } from '../../ui/Button'
import { InlineError } from '../../ui/States'
import { QuantityStepper } from '../../ui/QuantityControls'
import { OwnedInstancesPicker, OrderPreviewSummary, PreviewSection, SellAvailabilityHint, TextField } from './TicketParts'
import { parsePositiveInt, validateMarketTicket, withMarketConfirm } from './validation'
import { useOrderSubmission } from './useOrderSubmission'
import type { TicketModeProps } from './types'

export function MarketTicket({
  sku,
  side,
  stackable,
  bestBidCents,
  bestAskCents,
  owned,
  selectedIds,
  onSelectedIdsChange,
  prefill,
}: TicketModeProps) {
  const unique = !stackable
  const [qty, setQty] = useState(String(prefill?.qty && prefill.qty > 0 ? prefill.qty : 1))
  const quoteId = prefill?.quoteId ?? null
  const submission = useOrderSubmission(sku)

  const validation = useMemo(
    () =>
      validateMarketTicket({
        sku,
        side,
        qty,
        unique,
        selectedIds,
        availableStack: owned.availableStack,
        availableStackReason: owned.stackBlockedReason,
        quoteId,
      }),
    [sku, side, qty, unique, selectedIds, owned.availableStack, owned.stackBlockedReason, quoteId],
  )
  const request = validation.request
  const freshPreview = submission.freshPreview(request)
  const confirmRequest =
    request && freshPreview ? withMarketConfirm(request, freshPreview.confirm_price_cents) : null
  const canConfirm = confirmRequest != null && freshPreview?.confirm_price_cents != null
  const isSellUnique = side === 'sell' && unique
  const isSellStack = side === 'sell' && !unique
  const qtyValue = parsePositiveInt(qty) ?? 1
  const maxQty = side === 'buy' ? 1000 : Math.max(1, owned.availableStack ?? 0)

  return (
    <div className="space-y-3">
      <div className="rounded-lg border border-warn/25 bg-warn/[0.06] px-2.5 py-2 text-[11px] leading-relaxed text-warn">
        Market orders are immediate-or-cancel (IOC). Your confirmation cap is the preview’s worst
        fill price — walking the book never goes past it, and any unfilled remainder is cancelled.
      </div>
      {prefill?.ownerLabel && (
        <p className="text-[10px] text-text3" data-testid="ticket-selected-offer">
          Selected {prefill.side} offer from <span className="text-text2">{prefill.ownerLabel}</span>
          {prefill.level != null ? ` · level ${prefill.level}` : ''}
        </p>
      )}

      {isSellUnique ? (
        <OwnedInstancesPicker
          instances={owned.instances}
          selectedIds={selectedIds}
          onChange={onSelectedIdsChange}
          loading={owned.isLoading}
          isError={owned.isError}
          error={owned.error}
          onRetry={owned.refetch}
        />
      ) : (
        <div>
          <span className="mb-1 block text-[11px] font-medium text-text2">
            Quantity {isSellStack && <span className="font-normal text-text3">(stack)</span>}
          </span>
          <QuantityStepper
            value={qtyValue}
            min={1}
            max={maxQty}
            onChange={(value) => setQty(String(value))}
            label="Market quantity"
            presets={[1, 5, 10].filter((preset) => preset < maxQty)}
          />
          <TextField
            label="Quantity (exact)"
            value={qty}
            onChange={setQty}
            inputMode="numeric"
            error={validation.errors.qty}
          />
          {isSellStack && (
            <div className="mt-1">
              <SellAvailabilityHint
                available={owned.availableStack ?? 0}
                reason={owned.stackBlockedReason}
              />
            </div>
          )}
        </div>
      )}

      {side === 'sell' && validation.errors.instances && (
        <p role="alert" className="text-[11px] text-loss">{validation.errors.instances}</p>
      )}

      <div className="grid grid-cols-2 gap-2 rounded-lg border border-line bg-bg/40 px-3 py-2 text-[11px]">
        <div>
          <p className="text-[10px] tracking-wide text-text3 uppercase">Best opposite</p>
          <p className="num mt-0.5 font-semibold text-text">
            {side === 'buy'
              ? bestAskCents != null
                ? formatUsd(bestAskCents)
                : 'No asks'
              : bestBidCents != null
                ? formatUsd(bestBidCents)
                : 'No bids'}
          </p>
        </div>
        <div>
          <p className="text-[10px] tracking-wide text-text3 uppercase">Suggested IOC cap</p>
          <p className="num mt-0.5 font-semibold text-lavender">
            {freshPreview?.confirm_price_cents != null ? formatUsd(freshPreview.confirm_price_cents) : '—'}
          </p>
        </div>
      </div>

      {submission.error != null && <InlineError error={submission.error} />}

      <div className="grid grid-cols-2 gap-2">
        <Button
          variant="secondary"
          onClick={() => request && submission.preview(request)}
          loading={submission.previewing}
          disabled={!validation.valid || submission.submitting}
        >
          Preview
        </Button>
        <Button
          variant={side === 'buy' ? 'market' : 'primary'}
          onClick={() => confirmRequest && submission.submit(confirmRequest)}
          loading={submission.submitting}
          disabled={!canConfirm || submission.previewing}
        >
          {side === 'buy' ? 'Buy now' : 'Sell now'}
        </Button>
      </div>
      {freshPreview && freshPreview.confirm_price_cents != null && (
        <p className="text-center text-[10px] text-text3">
          Confirming up to {pluralize(freshPreview.immediate_fill_qty, 'immediate unit')} with a
          per-unit cap of {formatUsd(freshPreview.confirm_price_cents)}.
        </p>
      )}
      {request && !freshPreview && (
        <p className="text-center text-[10px] text-text3">
          Preview to calculate slippage, IOC cap and escrow before confirming.
        </p>
      )}

      <PreviewSection title="Market preview" loading={submission.previewing} empty={!freshPreview}>
        {freshPreview && <OrderPreviewSummary preview={freshPreview} />}
      </PreviewSection>
    </div>
  )
}
