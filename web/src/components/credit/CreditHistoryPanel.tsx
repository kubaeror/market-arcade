import { History } from 'lucide-react'

import type { CreditHistoryEntry } from '../../api/types'
import { shortRef } from '../../lib/actorLabels'
import { formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { formatLtvPercent } from '../../lib/credit'
import { Badge, type BadgeTone } from '../ui/Badge'
import { EmptyState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

function kindTone(kind: string): BadgeTone {
  switch (kind) {
    case 'borrow':
      return 'lavender-dim'
    case 'repay':
      return 'profit'
    case 'margin_call':
    case 'margin_cure':
      return 'warn'
    case 'liquidation':
      return 'loss'
    default:
      return 'neutral'
  }
}

export function CreditHistoryPanel({
  entries,
  loading = false,
}: {
  entries: CreditHistoryEntry[]
  loading?: boolean
}) {
  return (
    <section className="panel-surface overflow-hidden">
      <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
        <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-text2">
          <History className="size-4" aria-hidden />
        </span>
        <div>
          <h2 className="font-display text-sm font-semibold text-text">Credit history</h2>
          <p className="text-[11px] text-text3">
            Loans, repayments, collateral changes, margin calls and liquidations
          </p>
        </div>
      </header>
      {loading ? (
        <div className="space-y-2 p-4">
          {Array.from({ length: 3 }).map((_, index) => (
            <div key={index} className="h-8 animate-pulse rounded bg-white/5" />
          ))}
        </div>
      ) : entries.length === 0 ? (
        <div className="p-4">
          <EmptyState
            title="No credit activity yet"
            description="Borrowing against collateral, repayments, collateral moves and margin events will be recorded here."
          />
        </div>
      ) : (
        <Table>
          <THead>
            <TR>
              <TH>Time</TH>
              <TH>Event</TH>
              <TH className="text-right">Amount</TH>
              <TH className="text-right">LTV</TH>
              <TH>Loan</TH>
              <TH>Note</TH>
            </TR>
          </THead>
          <TBody>
            {entries.map((entry) => (
              <TR key={entry.id}>
                <TD className="num whitespace-nowrap text-text3">{formatWorldTime(entry.at_ms)}</TD>
                <TD>
                  <Badge tone={kindTone(entry.kind)}>{humanizeKey(entry.kind)}</Badge>
                </TD>
                <TD className="num text-right font-medium text-text">
                  {formatUsd(entry.amount_cents)}
                </TD>
                <TD className="num text-right text-text2">{formatLtvPercent(entry.ltv_bps)}</TD>
                <TD className="num text-[11px] text-text3" title={entry.loan_id ?? undefined}>
                  {entry.loan_id ? shortRef(entry.loan_id) : '—'}
                </TD>
                <TD className="max-w-[260px] text-[11px] text-text2">{entry.note || '—'}</TD>
              </TR>
            ))}
          </TBody>
        </Table>
      )}
    </section>
  )
}
