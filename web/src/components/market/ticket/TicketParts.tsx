import type { ReactNode } from 'react'
import {
  ArrowDownToLine,
  ArrowUpFromLine,
  Clock,
  Info,
  Layers,
  ShieldAlert,
  Snowflake,
  Wallet,
} from 'lucide-react'

import type {
  LadderPreview,
  OrderPreview,
  OrderSide,
} from '../../../api/types'
import { cn } from '../../../lib/cn'
import {
  formatDuration,
  formatFloatMicro,
  formatPercentBps,
  formatQty,
  formatUsd,
  humanizeKey,
} from '../../../lib/format'
import { Badge } from '../../ui/Badge'
import { SkeletonRows } from '../../ui/Skeleton'
import type { OwnedInstance } from './useOwnedInventory'

export function FieldError({ message }: { message?: string }) {
  if (!message) {
    return null
  }
  return (
    <p role="alert" className="mt-1 text-[11px] text-loss">
      {message}
    </p>
  )
}

export function PriceInput({
  label,
  value,
  onChange,
  error,
  hint,
  disabled,
}: {
  label: string
  value: string
  onChange: (value: string) => void
  error?: string
  hint?: string
  disabled?: boolean
}) {
  return (
    <label className="block">
      <span className="mb-1 flex items-center justify-between text-[11px] font-medium text-text2">
        {label}
        {hint && <span className="text-[10px] font-normal text-text3">{hint}</span>}
      </span>
      <div className="relative">
        <span className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-xs text-text3">
          $
        </span>
        <input
          type="text"
          inputMode="decimal"
          value={value}
          disabled={disabled}
          onChange={(event) => onChange(event.target.value)}
          aria-label={label}
          aria-invalid={Boolean(error)}
          placeholder="0.00"
          className={cn(
            'num h-10 w-full rounded-control border bg-bg/70 pr-3 pl-7 text-sm text-text outline-none transition-colors placeholder:text-text3 disabled:opacity-50',
            error ? 'border-loss/60' : 'border-line focus:border-purple/60',
          )}
        />
      </div>
      <FieldError message={error} />
    </label>
  )
}

export function TextField({
  label,
  value,
  onChange,
  error,
  hint,
  placeholder,
  inputMode = 'text',
  disabled,
}: {
  label: string
  value: string
  onChange: (value: string) => void
  error?: string
  hint?: string
  placeholder?: string
  inputMode?: 'numeric' | 'text' | 'decimal'
  disabled?: boolean
}) {
  return (
    <label className="block">
      <span className="mb-1 flex items-center justify-between text-[11px] font-medium text-text2">
        {label}
        {hint && <span className="text-[10px] font-normal text-text3">{hint}</span>}
      </span>
      <input
        type="text"
        inputMode={inputMode}
        value={value}
        disabled={disabled}
        placeholder={placeholder}
        aria-label={label}
        aria-invalid={Boolean(error)}
        onChange={(event) => onChange(event.target.value)}
        className={cn(
          'num h-10 w-full rounded-control border bg-bg/70 px-3 text-sm text-text outline-none transition-colors placeholder:text-text3 disabled:opacity-50',
          error ? 'border-loss/60' : 'border-line focus:border-purple/60',
        )}
      />
      <FieldError message={error} />
    </label>
  )
}

export function SideToggle({
  side,
  onChange,
  disabled,
}: {
  side: OrderSide
  onChange: (side: OrderSide) => void
  disabled?: boolean
}) {
  return (
    <div
      role="group"
      aria-label="Order side"
      className="grid grid-cols-2 gap-1 rounded-control border border-line bg-bg/60 p-1"
    >
      {(['buy', 'sell'] as OrderSide[]).map((option) => {
        const active = side === option
        return (
          <button
            key={option}
            type="button"
            aria-pressed={active}
            disabled={disabled}
            onClick={() => onChange(option)}
            className={cn(
              'inline-flex h-8 items-center justify-center gap-1.5 rounded-lg font-display text-xs font-semibold transition-all',
              active
                ? option === 'buy'
                  ? 'bg-profit/16 text-profit shadow-[inset_0_0_0_1px_rgba(38,255,133,0.35)]'
                  : 'bg-loss/16 text-loss shadow-[inset_0_0_0_1px_rgba(240,95,117,0.35)]'
                : 'text-text3 hover:text-text2',
            )}
          >
            {option === 'buy' ? (
              <ArrowDownToLine className="size-3.5" aria-hidden />
            ) : (
              <ArrowUpFromLine className="size-3.5" aria-hidden />
            )}
            {option === 'buy' ? 'Buy' : 'Sell'}
          </button>
        )
      })}
    </div>
  )
}

export function ModeIcon({ mode }: { mode: 'limit' | 'market' | 'ladder' | 'iceberg' }) {
  if (mode === 'ladder') return <Layers className="size-3.5" aria-hidden />
  if (mode === 'iceberg') return <Snowflake className="size-3.5" aria-hidden />
  if (mode === 'market') return <Clock className="size-3.5" aria-hidden />
  return <Info className="size-3.5" aria-hidden />
}

export function OwnedInstancesPicker({
  instances,
  selectedIds,
  onChange,
  loading,
  error,
  isError,
  onRetry,
}: {
  instances: OwnedInstance[]
  selectedIds: string[]
  onChange: (ids: string[]) => void
  loading: boolean
  error?: unknown
  isError?: boolean
  onRetry?: () => void
}) {
  const selected = new Set(selectedIds)
  if (loading) {
    return <SkeletonRows rows={2} />
  }
  if (isError) {
    return (
      <div className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-[11px] text-loss">
        Could not load your inventory.{' '}
        {onRetry && (
          <button type="button" onClick={onRetry} className="font-semibold underline">
            Retry
          </button>
        )}
      </div>
    )
  }
  if (instances.length === 0) {
    return (
      <p className="rounded-control border border-dashed border-line px-3 py-2.5 text-[11px] text-text3">
        You don&apos;t own any instances of this item yet.
      </p>
    )
  }
  const toggle = (id: string) => {
    const next = new Set(selected)
    if (next.has(id)) {
      next.delete(id)
    } else {
      next.add(id)
    }
    onChange([...next])
  }
  return (
    <div>
      <div className="mb-1 flex items-center justify-between">
        <span className="text-[11px] font-medium text-text2">Pick owned instances</span>
        <button
          type="button"
          onClick={() =>
            onChange(
              selectedIds.length === instances.filter((i) => !i.locked).length
                ? []
                : instances.filter((i) => !i.locked).map((i) => i.id),
            )
          }
          className="text-[10px] font-semibold text-lavender-dim hover:underline"
        >
          {selectedIds.length > 0 ? 'Clear' : 'Select all available'}
        </button>
      </div>
      <div className="max-h-36 space-y-1 overflow-y-auto rounded-control border border-line bg-bg/50 p-1.5">
        {instances.map((instance) => (
          <label
            key={instance.id}
            className={cn(
              'flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5 text-[11px] transition-colors',
              instance.locked ? 'cursor-not-allowed opacity-50' : 'hover:bg-white/5',
              selected.has(instance.id) && 'bg-purple/15',
            )}
          >
            <input
              type="checkbox"
              checked={selected.has(instance.id)}
              disabled={instance.locked}
              onChange={() => toggle(instance.id)}
              className="size-3.5 accent-purple"
            />
            <span className="num min-w-0 flex-1 truncate text-text2" title={instance.id}>
              {instance.wearName ?? 'Variant'} · float {formatFloatMicro(instance.floatMicro)}
            </span>
            <span className="num shrink-0 text-text">{formatUsd(instance.valueCents)}</span>
            {instance.locked && <Badge tone="warn">{humanizeKey(instance.status)}</Badge>}
          </label>
        ))}
      </div>
      {error != null && (
        <p className="mt-1 text-[10px] text-text3">Inventory selection may be stale.</p>
      )}
    </div>
  )
}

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
  tone?: 'default' | 'profit' | 'loss' | 'gold' | 'cyan' | 'warn'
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
              : tone === 'gold'
                ? 'text-lavender'
                : tone === 'cyan'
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
          tone={isBuy ? 'gold' : 'profit'}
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
          tone="gold"
        />
        <Metric
          label="Items escrowed"
          value={`${formatQty(preview.escrow_required_units)} units`}
        />
        <Metric
          label="Purchase lock"
          value={formatDuration(preview.lock_ms)}
          tone="cyan"
        />
        <Metric label="Available cash" value={formatUsd(preview.available_cash_cents)} />
        {preview.tip_qty != null && (
          <Metric label="Visible tip" value={`${formatQty(preview.tip_qty)} units`} tone="cyan" />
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
          tone={isBuy ? 'gold' : 'profit'}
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
