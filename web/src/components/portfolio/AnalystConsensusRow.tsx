import { Link } from 'react-router-dom'

import type { ConsensusSnapshot, MarketItemSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import {
  formatPercentBps,
  formatUsd,
  humanizeKey,
} from '../../lib/format'
import { Badge } from '../ui/Badge'
import { ProgressBar } from '../ui/ProgressBar'
import { TD, TR } from '../ui/Table'
import { ChangeBadge } from '../ui/Usd'
import { itemDisplayName } from '../../lib/skuDisplay'

export function ConsensusRow({
  row,
  detail,
  isFocus,
}: {
  row: ConsensusSnapshot
  detail: MarketItemSummary | undefined
  isFocus: boolean
}) {
  const demand = detail?.demand
  const displayName = itemDisplayName({ name: detail?.name, base_name: detail?.base_name, sku: row.sku })
  return (
    <TR className={cn(isFocus && 'bg-lavender-dim/[0.04]')}>
      <TD>
        <Link
          to={`/market/${encodeURIComponent(row.sku)}`}
          className="block max-w-[210px] truncate text-xs font-medium text-text hover:text-lavender-dim"
          title={`${displayName} · ${row.sku}`}
        >
          {displayName}
        </Link>
        <div className="mt-0.5 flex flex-wrap items-center gap-1 text-micro text-text3">
          <span className="num">{row.sku}</span>
          {isFocus && (
            <Badge tone="lavender-dim" className="px-1 py-0 text-micro">
              focus
            </Badge>
          )}
          {row.analyst_count > 0 && <span>· {row.analyst_count} analysts</span>}
        </div>
      </TD>
      <TD className="num text-right">{formatUsd(row.current_price_cents)}</TD>
      <TD className="num text-right font-semibold text-text">
        {formatUsd(row.median_target_cents)}
      </TD>
      <TD className="num text-right text-[11px] text-text2">
        {formatUsd(row.low_target_cents)} – {formatUsd(row.high_target_cents)}
      </TD>
      <TD className="text-right">
        <ChangeBadge bps={row.expected_change_bps} />
      </TD>
      <TD className="text-right">
        <span className="num text-[11px] text-profit">
          {formatPercentBps(row.bullish_bps, { signed: false, decimals: 0 })}
        </span>
        <span className="num ml-1 text-[10px] text-text3">
          / {formatPercentBps(row.bearish_bps, { signed: false, decimals: 0 })}
        </span>
      </TD>
      <TD className="text-right">
        <div className="ml-auto flex w-20 flex-col items-end gap-0.5">
          <span className="num text-[11px] text-text2">
            {formatPercentBps(row.confidence_bps, { signed: false, decimals: 0 })}
          </span>
          <ProgressBar
            value={row.confidence_bps}
            max={10_000}
            tone="lavender-dim"
            size="xs"
            className="w-full"
          />
        </div>
      </TD>
      <TD>
        {demand ? (
          <Badge
            tone={
              demand.label === 'heating'
                ? 'warn'
                : demand.label === 'cooling'
                  ? 'info'
                  : 'neutral'
            }
          >
            {humanizeKey(demand.label)}
          </Badge>
        ) : (
          <span className="text-[10px] text-text3">—</span>
        )}
      </TD>
    </TR>
  )
}

export function SentimentRow({
  label,
  bps,
  tone,
}: {
  label: string
  bps: number
  tone: 'profit' | 'loss' | 'lavender-dim'
}) {
  return (
    <div className="space-y-1">
      <div className="flex items-center justify-between text-[11px]">
        <span className="text-text2">{label}</span>
        <span className="num text-text3">{formatPercentBps(bps, { signed: false, decimals: 1 })}</span>
      </div>
      <ProgressBar value={bps} max={10_000} tone={tone} size="sm" />
    </div>
  )
}
