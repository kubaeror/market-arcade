import { useMemo, useState } from 'react'

import type { MarketOrderProfile, TriggerReference } from '../../../api/types'
import { pluralize } from '../../../lib/format'
import { advancedTicketKinds } from '../../../lib/marketProfile'
import { Button } from '../../ui/Button'
import { InlineError } from '../../ui/States'
import {
  OrderPreviewSummary,
  OwnedInstancesPicker,
  PreviewSection,
  PriceInput,
  SellAvailabilityHint,
  TextField,
} from './TicketParts'
import { validateAdvancedTicket, type AdvancedOrderKind } from './validation'
import { useOrderSubmission } from './useOrderSubmission'
import type { TicketModeProps } from './types'

const KIND_LABELS: Record<AdvancedOrderKind, string> = {
  stop: 'Stop market',
  stop_limit: 'Stop limit',
  trailing_stop: 'Trailing stop',
  pegged: 'Pegged quote',
}

export function AdvancedTicket({
  sku,
  side,
  stackable,
  referenceCents,
  lastCents,
  owned,
  selectedIds,
  onSelectedIdsChange,
  profile,
}: TicketModeProps & { profile: MarketOrderProfile }) {
  const availableKinds = advancedTicketKinds(profile)
  const kinds: AdvancedOrderKind[] = availableKinds.length > 0 ? availableKinds : ['stop_limit']
  const [kind, setKind] = useState<AdvancedOrderKind>(kinds[0] ?? 'stop_limit')
  const [price, setPrice] = useState('')
  const [triggerPrice, setTriggerPrice] = useState('')
  const [triggerOn, setTriggerOn] = useState<TriggerReference>('reference')
  const [trailOffsetBps, setTrailOffsetBps] = useState('500')
  const [pegOffsetBps, setPegOffsetBps] = useState('-100')
  const [qty, setQty] = useState('1')
  const unique = !stackable
  const submission = useOrderSubmission(sku)

  const validation = useMemo(
    () =>
      validateAdvancedTicket({
        sku,
        side,
        kind,
        price,
        triggerPrice,
        triggerOn,
        trailOffsetBps,
        pegOffsetBps,
        maxPeggedOffsetBps: profile.max_pegged_offset_bps,
        qty,
        unique,
        selectedIds,
        availableStack: owned.availableStack,
        availableStackReason: owned.stackBlockedReason,
      }),
    [
      sku,
      side,
      kind,
      price,
      triggerPrice,
      triggerOn,
      trailOffsetBps,
      pegOffsetBps,
      profile.max_pegged_offset_bps,
      qty,
      unique,
      selectedIds,
      owned.availableStack,
      owned.stackBlockedReason,
    ],
  )
  const request = validation.request
  const freshPreview = submission.freshPreview(request)
  const isSellUnique = side === 'sell' && unique

  return (
    <div className="space-y-3">
      <div className="rounded-lg border border-lavender/25 bg-lavender/[0.06] px-2.5 py-2 text-[11px] leading-relaxed text-lavender-dim">
        {profile.trade_hold_profile === 'realism_7d' ? '7-day' : '30-minute'} purchase hold ·{' '}
        {profile.taker_fee_bps / 100}% taker fee · {profile.maker_fee_bps / 100}% maker fee
        {profile.maker_rebate_bps > 0 ? ` · ${profile.maker_rebate_bps / 100}% maker rebate` : ''}
      </div>

      <label className="block">
        <span className="mb-1 block text-[11px] font-medium text-text2">Order type</span>
        <select
          aria-label="Advanced order type"
          value={kind}
          onChange={(event) => setKind(event.target.value as AdvancedOrderKind)}
          className="h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-purple/60"
        >
          {kinds.map((option) => (
            <option key={option} value={option}>
              {KIND_LABELS[option]}
            </option>
          ))}
        </select>
      </label>

      {kind === 'stop_limit' && (
        <PriceInput
          label="Limit price"
          value={price}
          onChange={setPrice}
          error={validation.errors.price}
          hint={side === 'buy' ? `Best ask ${referenceCents ? `$${(referenceCents / 100).toFixed(2)}` : '—'}` : `Last ${lastCents != null ? `$${(lastCents / 100).toFixed(2)}` : '—'}`}
        />
      )}

      {(kind === 'stop' || kind === 'stop_limit') && (
        <PriceInput
          label="Trigger price"
          value={triggerPrice}
          onChange={setTriggerPrice}
          error={validation.errors.triggerPrice}
          hint="Triggers when the selected price crosses this level"
        />
      )}

      {kind === 'trailing_stop' && (
        <TextField
          label="Trailing distance (bps)"
          value={trailOffsetBps}
          onChange={setTrailOffsetBps}
          inputMode="numeric"
          error={validation.errors.trailOffsetBps}
          hint={`1–10000 bps · max slippage ${profile.max_stop_slippage_bps} bps`}
        />
      )}

      {kind === 'pegged' && (
        <TextField
          label="Peg offset (bps)"
          value={pegOffsetBps}
          onChange={setPegOffsetBps}
          inputMode="text"
          error={validation.errors.pegOffsetBps}
          hint={`Signed, ±${profile.max_pegged_offset_bps} bps vs reference`}
        />
      )}

      {(kind === 'stop' || kind === 'stop_limit' || kind === 'trailing_stop') && (
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-text2">Trigger source</span>
          <select
            aria-label="Trigger source"
            value={triggerOn}
            onChange={(event) => setTriggerOn(event.target.value as TriggerReference)}
            className="h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-purple/60"
          >
            <option value="reference">Reference price</option>
            <option value="last">Last trade price</option>
            <option value="trade">Trade print</option>
          </select>
        </label>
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
            Quantity {side === 'sell' && !unique && <span className="font-normal text-text3">(stack)</span>}
          </span>
          <TextField
            label="Quantity (exact)"
            value={qty}
            onChange={setQty}
            inputMode="numeric"
            error={validation.errors.qty}
          />
          {side === 'sell' && !unique && (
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
        <p role="alert" className="text-[11px] text-loss">
          {validation.errors.instances}
        </p>
      )}

      <p className="text-[11px] leading-relaxed text-text3">
        {kind === 'pegged'
          ? 'Pegged quotes reposition with the reference price inside the configured offset band and never cross the book.'
          : kind === 'trailing_stop'
            ? 'Trailing stops track the best observed price and trigger after the configured retracement.'
            : 'Stop orders rest off-book with escrow locked until their trigger condition fires.'}
        {profile.latency_ticks > 0
          ? ` Orders queue for ${pluralize(profile.latency_ticks, 'tick')} before activation.`
          : ''}
      </p>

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
          onClick={() => request && submission.submit(request)}
          loading={submission.submitting}
          disabled={!request || !freshPreview || submission.previewing}
        >
          Place advanced order
        </Button>
      </div>
      {!freshPreview && request && (
        <p className="text-center text-[10px] text-text3">
          Preview the current draft to unlock the order button.
        </p>
      )}

      <PreviewSection title="Advanced order preview" loading={submission.previewing} empty={!freshPreview}>
        {freshPreview && <OrderPreviewSummary preview={freshPreview} />}
      </PreviewSection>
    </div>
  )
}
