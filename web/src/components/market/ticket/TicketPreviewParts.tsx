import type { ReactNode } from 'react'
import { Info, ShieldAlert, Wallet } from 'lucide-react'

import type { LadderPreview, OrderPreview } from '../../../api/types'
import { cn } from '../../../lib/cn'
import { SkeletonRows } from '../../ui/Skeleton'
import { Table, TBody, TD, TH, THead, TR } from '../../ui/Table'
import {
  formatDuration,
  formatPercentBps,
  formatQty,
  formatUsd,
  pluralize,
} from '../../../lib/format'

export function PreviewSection({
  title,
  loading,
  children,
  empty,
}: {
  title: string
  loading: boolean
  children: ReactNode
  empty?: boolean
}) {
  return (
    <div className="rounded-card border border-purple/30 bg-purple/[0.07] p-3">
      <p className="micro-label mb-2 flex items-center gap-1.5 text-lavender-dim">
        <Info className="size-3.5" aria-hidden /> {title}
      </p>
      {loading ? <SkeletonRows rows={4} label="Loading preview…" /> : empty ? (
        <p className="text-micro leading-relaxed text-text3">
          Click Preview to simulate against the live book. Nothing is submitted until you confirm.
        </p>
      ) : (
        children
      )}
    </div>
  )
}

export function MetricGrid({ children, className }: { children: ReactNode; className?: string }) {
  return <div className={cn('grid grid-cols-2 gap-x-3 gap-y-2 text-micro', className)}>{children}</div>
}

export function Metric({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: ReactNode
  tone?: 'default' | 'profit' | 'loss' | 'lavender' | 'lavender-dim' | 'warn'
}) {
  return (
    <div>
      <p className="text-micro tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'num mt-0.5 font-medium',
          tone === 'profit'
            ? 'text-profit'
            : tone === 'loss'
              ? 'text-loss'
              : tone === 'lavender'
                ? 'text-lavender'
                : tone === 'lavender-dim'
                  ? 'text-lavender-dim'
                  : tone === 'warn'
                    ? 'text-warn'
                    : 'text-text',
        )}
      >
        {value}
      </p>
    </div>
  )
}

export function OrderPreviewSummary({ preview }: { preview: OrderPreview }) {
  const isBuy = preview.side === 'buy'
  return (
    <div className="space-y-2.5">
      <MetricGrid>
        <Metric
          label={isBuy ? 'Escrow required' : 'Net proceeds'}
          value={formatUsd(isBuy ? preview.escrow_required_cents : preview.net_proceeds_cents)}
          tone={isBuy ? 'lavender' : 'profit'}
        />
        <Metric
          label="Fee"
          value={formatUsd(preview.fee_cents)}
          tone={preview.fee_cents > 0 ? 'warn' : 'default'}
        />
        <Metric
          label="Slippage"
          value={formatPercentBps(preview.slippage_bps, { signed: false, decimals: 2 })}
          tone={preview.slippage_bps > 0 ? 'warn' : 'default'}
        />
        <Metric
          label="Worst fill price"
          value={preview.worst_fill_price_cents != null ? formatUsd(preview.worst_fill_price_cents) : '—'}
        />
        <Metric
          label="Weighted avg fill"
          value={
            (preview.weighted_average_price_cents ?? preview.average_fill_price_cents) != null
              ? formatUsd(
                  preview.weighted_average_price_cents ??
                    preview.average_fill_price_cents ??
                    0,
                )
              : '—'
          }
        />
        <Metric
          label="Best opposite price"
          value={preview.best_price_cents != null ? formatUsd(preview.best_price_cents) : '—'}
        />
        <Metric
          label="Immediate fills"
          value={`${formatQty(preview.immediate_fill_qty)} units · ${formatUsd(preview.immediate_gross_cents)}`}
        />
        {preview.partial_fill && preview.kind === 'market' && (
          <Metric
            label="Partial fill"
            value={`${formatQty(preview.unfilled_qty ?? Math.max(0, preview.qty - preview.immediate_fill_qty))} unfilled`}
            tone="warn"
          />
        )}
        <Metric label="Resting qty" value={formatQty(preview.resting_qty)} />
        {preview.resting_qty > 0 && (
          <Metric label="Resting notional" value={formatUsd(preview.resting_notional_cents)} />
        )}
        <Metric label="Estimated gross" value={formatUsd(preview.estimated_gross_cents)} />
        <Metric
          label="Confirm price (IOC cap)"
          value={preview.confirm_price_cents != null ? formatUsd(preview.confirm_price_cents) : '—'}
          tone="lavender"
        />
        <Metric
          label="Items escrowed"
          value={`${formatQty(preview.escrow_required_units)} units`}
        />
        <Metric
          label="Market purchase lock"
          value={formatDuration(preview.lock_ms)}
          tone="lavender-dim"
        />
        <Metric label="Available cash" value={formatUsd(preview.available_cash_cents)} />
        {preview.tip_qty != null && (
          <Metric label="Visible tip" value={`${formatQty(preview.tip_qty)} units`} tone="lavender-dim" />
        )}
        {preview.trigger_price_cents != null && (
          <Metric
            label="Trigger price"
            value={formatUsd(preview.trigger_price_cents)}
            tone="lavender"
          />
        )}
        {preview.trigger_reference != null && (
          <Metric label="Trigger source" value={preview.trigger_reference} />
        )}
        {preview.pegged_price_cents != null && (
          <Metric
            label="Pegged price"
            value={formatUsd(preview.pegged_price_cents)}
            tone="lavender"
          />
        )}
        {preview.trail_offset_bps != null && (
          <Metric
            label="Trailing distance"
            value={`${formatQty(preview.trail_offset_bps)} bps`}
          />
        )}
        {preview.peg_offset_bps != null && (
          <Metric label="Peg offset" value={`${preview.peg_offset_bps} bps`} />
        )}
        {(preview.latency_ticks ?? 0) > 0 && (
          <Metric
            label="Submission latency"
            value={pluralize(preview.latency_ticks ?? 0, 'tick')}
          />
        )}
        {(preview.buyer_fee_cents ?? 0) > 0 && (
          <Metric
            label="Buyer fee"
            value={formatUsd(preview.buyer_fee_cents ?? 0)}
            tone="warn"
          />
        )}
        {preview.trade_hold_profile != null && (
          <Metric
            label="Hold profile"
            value={`${preview.trade_hold_profile} · ${formatDuration(preview.trade_hold_ms ?? preview.lock_ms)}`}
            tone="lavender-dim"
          />
        )}
      </MetricGrid>

      {preview.self_match_skipped && (
        <p className="flex items-start gap-1.5 rounded-card border border-warn/25 bg-warn/8 px-2.5 py-2 text-micro text-warn">
          <ShieldAlert className="mt-0.5 size-3.5 shrink-0" aria-hidden />
          Some resting orders belonged to you and were skipped — self-matching is disabled.
        </p>
      )}

      {preview.levels.length > 0 && (
        <div>
          <p className="mb-1 text-micro tracking-wide text-text3 uppercase">Immediate fill walk</p>
          <Table wrapperClassName="overflow-hidden rounded-card border border-line" compact>
            <THead className="bg-raised/60">
              <TR>
                <TH className="px-2 py-1 font-medium">Price</TH>
                <TH className="px-2 py-1 text-right font-medium">Qty</TH>
                <TH className="px-2 py-1 text-right font-medium">Gross</TH>
              </TR>
            </THead>
            <TBody>
              {preview.levels.map((level, index) => (
                <TR key={`${level.price_cents}_${index}`}>
                  <TD className="num px-2 py-1 text-text">{formatUsd(level.price_cents)}</TD>
                  <TD className="num px-2 py-1 text-right text-text2">{formatQty(level.qty)}</TD>
                  <TD className="num px-2 py-1 text-right text-text2">{formatUsd(level.gross_cents)}</TD>
                </TR>
              ))}
            </TBody>
          </Table>
        </div>
      )}
    </div>
  )
}

export function LadderPreviewSummary({ preview }: { preview: LadderPreview }) {
  const isBuy = preview.side === 'buy'
  return (
    <div className="space-y-2.5">
      <MetricGrid>
        <Metric
          label={isBuy ? 'Escrow required' : 'Estimated proceeds'}
          value={
            isBuy
              ? formatUsd(preview.total_escrow_required_cents)
              : formatUsd(preview.total_gross_cents - preview.total_fee_cents)
          }
          tone={isBuy ? 'lavender' : 'profit'}
        />
        <Metric label="Total fees" value={formatUsd(preview.total_fee_cents)} tone={preview.total_fee_cents > 0 ? 'warn' : 'default'} />
        <Metric label="Total gross (limits)" value={formatUsd(preview.total_gross_cents)} />
        <Metric label="Items escrowed" value={`${formatQty(preview.total_escrow_required_units)} units`} />
      </MetricGrid>
      <Table wrapperClassName="overflow-hidden rounded-card border border-line" compact>
        <THead className="bg-raised/60">
          <TR>
            <TH className="px-2 py-1 font-medium">Step</TH>
            <TH className="px-2 py-1 text-right font-medium">Price</TH>
            <TH className="px-2 py-1 text-right font-medium">Qty</TH>
            <TH className="px-2 py-1 text-right font-medium">Fill</TH>
            <TH className="px-2 py-1 text-right font-medium">Fee</TH>
            <TH className="px-2 py-1 text-right font-medium">Escrow</TH>
          </TR>
        </THead>
        <TBody>
          {preview.children.map((child) => (
            <TR key={child.index}>
              <TD className="num px-2 py-1 text-text3">{child.index + 1}</TD>
              <TD className="num px-2 py-1 text-right text-text">{formatUsd(child.price_cents)}</TD>
              <TD className="num px-2 py-1 text-right text-text2">{formatQty(child.qty)}</TD>
              <TD className="num px-2 py-1 text-right text-text2">{formatQty(child.immediate_fill_qty)}</TD>
              <TD className="num px-2 py-1 text-right text-text2">{formatUsd(child.fee_cents)}</TD>
              <TD className="num px-2 py-1 text-right text-text2">{formatUsd(child.escrow_required_cents)}</TD>
            </TR>
          ))}
        </TBody>
      </Table>
    </div>
  )
}

export function SellAvailabilityHint({
  available,
  reason,
}: {
  available: number
  reason?: string | null
}) {
  return (
    <div>
      <p className="flex items-center gap-1.5 text-micro text-text3">
        <Wallet className="size-3.5" aria-hidden /> Available to sell:{' '}
        <span className="num font-semibold text-text2">{formatQty(available)}</span>
      </p>
      {reason && (
        <p className="mt-0.5 flex items-start gap-1 text-micro font-medium text-warn">
          <span>{reason}</span>
        </p>
      )}
    </div>
  )
}
