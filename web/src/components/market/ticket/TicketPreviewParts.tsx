import type { ReactNode } from 'react'
import { Info, ShieldAlert, Wallet } from 'lucide-react'

import type { LadderPreview, OrderPreview } from '../../../api/types'
import { cn } from '../../../lib/cn'
import { SkeletonRows } from '../../ui/Skeleton'
import {
  formatDuration,
  formatPercentBps,
  formatQty,
  formatUsd,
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
      {loading ? <SkeletonRows rows={4} /> : empty ? (
        <p className="text-[11px] leading-relaxed text-text3">
          Click Preview to simulate against the live book. Nothing is submitted until you confirm.
        </p>
      ) : (
        children
      )}
    </div>
  )
}

export function MetricGrid({ children, className }: { children: ReactNode; className?: string }) {
  return <div className={cn('grid grid-cols-2 gap-x-3 gap-y-2 text-[11px]', className)}>{children}</div>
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
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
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
          label="Avg fill price"
          value={preview.average_fill_price_cents != null ? formatUsd(preview.average_fill_price_cents) : '—'}
        />
        <Metric
          label="Best opposite price"
          value={preview.best_price_cents != null ? formatUsd(preview.best_price_cents) : '—'}
        />
        <Metric
          label="Immediate fills"
          value={`${formatQty(preview.immediate_fill_qty)} units · ${formatUsd(preview.immediate_gross_cents)}`}
        />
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
          label="Purchase lock"
          value={formatDuration(preview.lock_ms)}
          tone="lavender-dim"
        />
        <Metric label="Available cash" value={formatUsd(preview.available_cash_cents)} />
        {preview.tip_qty != null && (
          <Metric label="Visible tip" value={`${formatQty(preview.tip_qty)} units`} tone="lavender-dim" />
        )}
      </MetricGrid>

      {preview.self_match_skipped && (
        <p className="flex items-start gap-1.5 rounded-lg border border-warn/25 bg-warn/8 px-2.5 py-2 text-[11px] text-warn">
          <ShieldAlert className="mt-0.5 size-3.5 shrink-0" aria-hidden />
          Some resting orders belonged to you and were skipped — self-matching is disabled.
        </p>
      )}

      {preview.levels.length > 0 && (
        <div>
          <p className="mb-1 text-[10px] tracking-wide text-text3 uppercase">Immediate fill walk</p>
          <div className="overflow-hidden rounded-lg border border-line">
            <table className="w-full text-[11px]">
              <thead className="bg-raised/60 text-[9px] tracking-wide text-text3 uppercase">
                <tr>
                  <th className="px-2 py-1 text-left font-medium">Price</th>
                  <th className="px-2 py-1 text-right font-medium">Qty</th>
                  <th className="px-2 py-1 text-right font-medium">Gross</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-line/70">
                {preview.levels.map((level, index) => (
                  <tr key={`${level.price_cents}_${index}`}>
                    <td className="num px-2 py-1 text-text">{formatUsd(level.price_cents)}</td>
                    <td className="num px-2 py-1 text-right text-text2">{formatQty(level.qty)}</td>
                    <td className="num px-2 py-1 text-right text-text2">{formatUsd(level.gross_cents)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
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
      <div className="overflow-hidden rounded-lg border border-line">
        <table className="w-full text-[11px]">
          <thead className="bg-raised/60 text-[9px] tracking-wide text-text3 uppercase">
            <tr>
              <th className="px-2 py-1 text-left font-medium">Step</th>
              <th className="px-2 py-1 text-right font-medium">Price</th>
              <th className="px-2 py-1 text-right font-medium">Qty</th>
              <th className="px-2 py-1 text-right font-medium">Fill</th>
              <th className="px-2 py-1 text-right font-medium">Fee</th>
              <th className="px-2 py-1 text-right font-medium">Escrow</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-line/70">
            {preview.children.map((child) => (
              <tr key={child.index}>
                <td className="num px-2 py-1 text-text3">{child.index + 1}</td>
                <td className="num px-2 py-1 text-right text-text">{formatUsd(child.price_cents)}</td>
                <td className="num px-2 py-1 text-right text-text2">{formatQty(child.qty)}</td>
                <td className="num px-2 py-1 text-right text-text2">{formatQty(child.immediate_fill_qty)}</td>
                <td className="num px-2 py-1 text-right text-text2">{formatUsd(child.fee_cents)}</td>
                <td className="num px-2 py-1 text-right text-text2">{formatUsd(child.escrow_required_cents)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  )
}

export function SellAvailabilityHint({ available }: { available: number }) {
  return (
    <p className="flex items-center gap-1.5 text-[11px] text-text3">
      <Wallet className="size-3.5" aria-hidden /> Available to sell:{' '}
      <span className="num font-semibold text-text2">{formatQty(available)}</span>
    </p>
  )
}
