import { Link } from 'react-router-dom'
import { History, Radio } from 'lucide-react'

import type { TapeEntry } from '../../api/types'
import { venueLabel } from '../../lib/enumLabels'
import { formatClock, formatQty, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { PrintTags } from './PrintTags'
import { Panel } from '../ui/Card'
import { EmptyState } from '../ui/States'
import { TBody, TD, TH, THead, TR, Table } from '../ui/Table'

export function RecentTradesPanel({
  sku,
  trades,
}: {
  sku: string
  trades: TapeEntry[]
}) {
  return (
    <Panel
      title="Recent trades"
      subtitle="Public Global Tape prints for this SKU (newest first)"
      icon={<Radio className="size-4" />}
      bodyClassName="p-0"
      action={
        <div className="flex items-center gap-3 text-[11px]">
          <Link
            to={`/news?tab=tape&sku=${encodeURIComponent(sku)}`}
            className="inline-flex items-center gap-1 text-lavender-dim hover:underline"
          >
            <History className="size-3.5" aria-hidden /> View tape / replay
          </Link>
        </div>
      }
    >
      {trades.length === 0 ? (
        <EmptyState
          className="m-3 border-0 py-8"
          icon={<Radio className="size-5" />}
          title="No public prints yet"
          description="The first fill on this SKU will print here, on the global tape and on the candle chart."
        />
      ) : (
        <Table>
          <THead>
            <tr>
              <TH>Time</TH>
              <TH>Side</TH>
              <TH className="text-right">Price</TH>
              <TH className="text-right">Qty</TH>
              <TH className="text-right">Gross</TH>
              <TH>Venue</TH>
            </tr>
          </THead>
          <TBody>
            {trades.slice(0, 12).map((entry) => (
              <TR key={`${entry.id}_${entry.trade_id ?? entry.venue}`}>
                <TD className="num text-text3">{formatClock(entry.world_time_ms)}</TD>
                <TD>
                  <span
                    className={
                      entry.side === 'buy'
                        ? 'inline-flex items-center gap-1 text-profit'
                        : 'inline-flex items-center gap-1 text-loss'
                    }
                  >
                    {entry.side === 'buy' ? 'Buy' : 'Sell'}
                    {entry.big_print && <Badge tone="lavender">BIG</Badge>}
                  </span>
                </TD>
                <TD className="num text-right font-semibold text-text">
                  {formatUsd(entry.unit_price_cents)}
                </TD>
                <TD className="num text-right text-text2">{formatQty(entry.qty)}</TD>
                <TD className="num text-right text-text2">{formatUsd(entry.gross_cents)}</TD>
                <TD>
                  <span className="flex flex-wrap items-center gap-1">
                    <span className="rounded bg-white/6 px-1.5 py-0.5 text-[10px] text-text3">
                      {venueLabel(entry.venue)}
                    </span>
                    <PrintTags side={entry.side} relatedIds={entry.related_ids} />
                  </span>
                </TD>
              </TR>
            ))}
          </TBody>
        </Table>
      )}
    </Panel>
  )
}
