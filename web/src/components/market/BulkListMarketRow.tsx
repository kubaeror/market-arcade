import type { OrderPreview } from '../../api/types'
import { formatQty, formatUsd, pluralize } from '../../lib/format'
import { orderStatusLabel } from '../../lib/enumLabels'
import { Badge } from '../ui/Badge'
import type { BulkListPricingEntry, BulkRowResult } from './useBulkListMarketModal'

export interface BulkListMarketRowProps {
  entry: BulkListPricingEntry
  previewOrder: OrderPreview | null
  proceedsCents: number | null
  previewIssue: string | null
  result: BulkRowResult | undefined
  disabled: boolean
  onChangePrice: (value: string) => void
}

export function BulkListMarketRow({
  entry,
  previewOrder,
  proceedsCents,
  previewIssue,
  result,
  disabled,
  onChangePrice,
}: BulkListMarketRowProps) {
  const { row } = entry
  const statusTone =
    result?.status === 'executed'
      ? 'profit'
      : result?.status === 'failed'
        ? 'loss'
        : result?.status === 'skipped'
          ? 'neutral'
          : 'info'
  const statusLabel =
    result?.status === 'executed'
      ? 'Listed'
      : result?.status === 'failed'
        ? 'Failed'
        : result?.status === 'skipped'
          ? 'Skipped'
          : result
            ? 'Pending'
            : null

  return (
    <div
      data-testid="bulk-list-row"
      data-sku={row.sku}
      className="rounded-card border border-line bg-bg/40 p-2.5"
    >
      <div className="flex items-start gap-2.5">
        <span
          className="size-11 shrink-0 overflow-hidden rounded-lg border border-line bg-bg"
          style={{
            background: `radial-gradient(100% 100% at 50% 0%, ${row.rarityColor}2c, var(--color-hero-to) 72%)`,
          }}
        >
          <img
            src={`/images/${encodeURIComponent(row.image)}`}
            alt=""
            className="size-full object-contain p-1"
          />
        </span>
        <div className="min-w-0 flex-1 space-y-1.5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <p
              className="min-w-0 truncate text-xs font-semibold text-text"
              title={row.displayName}
            >
              {row.displayName}{' '}
              <span className="num text-lavender">×{formatQty(row.qty)}</span>
            </p>
            <div className="flex items-center gap-1.5">
              {statusLabel && (
                <Badge tone={statusTone}>{statusLabel}</Badge>
              )}
              {!result && previewIssue && (
                <Badge tone="loss">Preview issue</Badge>
              )}
            </div>
          </div>
          <p className="text-micro text-text3">
            {row.kind === 'stack'
              ? `${formatQty(row.qty)} units in stack`
              : pluralize(row.qty, 'unique instance')}
            {' · '}
            {pluralize(row.count, 'entry')}
            {entry.effectiveQty !== row.qty
              ? ` · listing ${formatQty(entry.effectiveQty)} now`
              : ''}
          </p>
          <div className="flex flex-wrap items-end gap-2">
            <label className="block min-w-[140px] flex-1">
              <span className="mb-1 block text-[11px] font-medium text-text2">
                Limit price
              </span>
              <div className="relative">
                <span className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-xs text-text3">
                  $
                </span>
                <input
                  type="text"
                  inputMode="decimal"
                  aria-label="Limit price"
                  aria-invalid={Boolean(entry.priceError)}
                  value={entry.input}
                  disabled={disabled}
                  onChange={(event) => {
                    onChangePrice(event.target.value)
                  }}
                  className="num h-8 w-full rounded-control border border-line bg-bg/70 pr-2.5 pl-6 text-xs text-text outline-none focus:border-purple/60 disabled:opacity-50"
                />
              </div>
            </label>
            <div className="min-w-[150px] text-right text-micro">
              {proceedsCents != null && previewOrder ? (
                <>
                  <p
                    data-testid="bulk-list-proceeds"
                    className="num font-semibold text-profit"
                  >
                    Est. net proceeds {formatUsd(proceedsCents)}
                  </p>
                  <p className="num text-text3">
                    {previewOrder.immediate_fill_qty > 0
                      ? `immediate after ${formatUsd(previewOrder.fee_cents)} fee`
                      : `no immediate fill · ${formatUsd(previewOrder.fee_cents)} fee`}
                  </p>
                </>
              ) : (
                <p className="text-text3">
                  {entry.detailLoading ? 'Loading price…' : '—'}
                </p>
              )}
            </div>
          </div>
          {previewOrder && previewOrder.resting_qty > 0 && (
            <p
              data-testid="bulk-list-resting"
              className="num rounded-control border border-line/70 bg-bg/40 px-2 py-1 text-micro text-text2"
            >
              Resting {formatQty(previewOrder.resting_qty)} @ limit ·{' '}
              {formatUsd(previewOrder.resting_notional_cents)} gross notional
              (future seller fees apply)
            </p>
          )}
          <p className="text-micro text-text3">
            {entry.bestBidCents != null
              ? `Best bid ${formatUsd(entry.bestBidCents)}`
              : entry.referenceCents != null
                ? `Reference ${formatUsd(entry.referenceCents)}`
                : entry.detailError
                  ? 'Market reference unavailable'
                  : 'Loading market reference…'}
          </p>
          {entry.priceError && (
            <p role="alert" className="text-micro text-loss">
              {entry.priceError}
            </p>
          )}
          {previewIssue && !result && (
            <p role="alert" className="text-micro text-loss">
              {previewIssue}
            </p>
          )}
          {result && (
            <div className="space-y-1 rounded-control border border-line/80 bg-bg/50 px-2 py-1.5 text-micro">
              <p className="flex flex-wrap items-center gap-1.5 text-text2">
                {result.order && (
                  <span>{orderStatusLabel(result.order.status)}</span>
                )}
                {result.trades.length > 0 && (
                  <span className="num">
                    {pluralize(result.trades.length, 'fill')} ·{' '}
                    {formatUsd(
                      result.trades.reduce((sum, trade) => sum + trade.gross_cents, 0),
                    )}{' '}
                    gross
                  </span>
                )}
                {result.order &&
                  result.trades.length === 0 &&
                  result.status === 'executed' && (
                    <span>
                      {formatQty(result.order.remaining_qty)} resting @{' '}
                      {formatUsd(result.order.price_cents ?? entry.priceCents ?? 0)}
                    </span>
                  )}
              </p>
              {result.error && (
                <p className="text-loss">{result.error.message}</p>
              )}
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
