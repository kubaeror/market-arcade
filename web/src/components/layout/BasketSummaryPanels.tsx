import { AlertTriangle, CheckCircle2, ListChecks } from 'lucide-react'

import { formatApiError } from '../../api/client'
import type { BasketExecuteResponse, BasketPreviewResponse } from '../../api/types'
import { basketLegKindLabel, basketLegStatusLabel } from '../../lib/enumLabels'
import { cn } from '../../lib/cn'
import { formatSignedUsd, formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'

export function BasketPreviewPanel({ preview }: { preview: BasketPreviewResponse }) {
  return (
    <div className="rounded-card border border-purple/25 bg-purple/[0.04] p-3 text-xs">
      <p className="micro-label mb-2 flex items-center gap-1.5 text-lavender-dim">
        <ListChecks className="size-3.5" aria-hidden /> Sequential preview
      </p>
      <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
        <Metric label="Est. cost" value={formatUsd(preview.total_estimated_cost_cents)} />
        <Metric label="Est. proceeds" value={formatUsd(preview.total_estimated_proceeds_cents)} />
        <Metric label="Fees" value={formatUsd(preview.total_fees_cents)} />
        <Metric
          label="Failures"
          value={String(preview.failure_count)}
          tone={preview.failure_count > 0 ? 'loss' : 'profit'}
        />
      </div>
      {!preview.all_ok && (
        <p className="mt-2 flex items-start gap-1.5 text-[11px] text-warn">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
          Preview is sequential: later legs see the cash, inventory and book left by earlier
          simulated legs. Fix failed legs before executing.
        </p>
      )}
    </div>
  )
}

export function BasketResultPanel({
  result,
  resultMeta,
}: {
  result: BasketExecuteResponse
  resultMeta: Array<{ name: string; description: string }>
}) {
  return (
    <div className="rounded-card border border-profit/25 bg-profit/[0.04] p-3 text-xs">
      <p className="micro-label mb-2 flex items-center gap-1.5 text-profit">
        <CheckCircle2 className="size-3.5" aria-hidden /> Execution result
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <Badge tone="profit">{result.executed} executed</Badge>
        <Badge tone={result.failed > 0 ? 'loss' : 'neutral'}>
          {result.failed} failed
        </Badge>
        <Badge tone={result.skipped > 0 ? 'warn' : 'neutral'}>
          {result.skipped} skipped
        </Badge>
        <span className="num text-[10px] text-text3">rev {result.revision}</span>
      </div>
      {result.legs.some((leg) => leg.trades.length > 0) && (
        <p className="num mt-2 text-[11px] text-text2">
          Total filled gross:{' '}
          {formatSignedUsd(
            result.legs.reduce(
              (sum, leg) => sum + leg.trades.reduce((acc, trade) => acc + trade.gross_cents, 0),
              0,
            ),
          )}
        </p>
      )}
      <ul className="mt-2.5 space-y-1 border-t border-profit/15 pt-2">
        {result.legs.map((leg) => {
          const meta = resultMeta[leg.index]
          return (
            <li key={leg.index} className="flex flex-wrap items-center gap-2 text-[11px]">
              <span className="num text-text3">{leg.index + 1}.</span>
              <span className="min-w-0 flex-1 truncate text-text">
                {meta?.name ??
                  (leg.sku
                    ? itemDisplayName({ name: meta?.name, sku: leg.sku })
                    : basketLegKindLabel(leg.kind))}
              </span>
              <span className="num hidden text-[10px] text-lavender-dim sm:inline">
                {meta?.description ?? basketLegKindLabel(leg.kind)}
              </span>
              <Badge
                tone={
                  leg.status === 'executed'
                    ? 'profit'
                    : leg.status === 'skipped'
                      ? 'neutral'
                      : 'loss'
                }
              >
                {basketLegStatusLabel(leg.status)}
              </Badge>
              {leg.error && (
                <span className="w-full text-[10px] text-loss" title={leg.error.code}>
                  {formatApiError(leg.error)}
                </span>
              )}
            </li>
          )
        })}
      </ul>
    </div>
  )
}

function Metric({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'profit' | 'loss'
}) {
  return (
    <div>
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'num mt-0.5 text-sm font-semibold',
          tone === 'profit' ? 'text-profit' : tone === 'loss' ? 'text-loss' : 'text-text',
        )}
      >
        {value}
      </p>
    </div>
  )
}
