import { Layers, Lock, TrendingDown, TrendingUp, Wallet } from 'lucide-react'

import { cn } from '../../lib/cn'
import { formatQty, formatSignedUsd, formatUsd } from '../../lib/format'
import { Card } from '../ui/Card'

export interface InventorySummaryData {
  totalValueCents: number
  totalPnlCents: number
  totalCostCents?: number
  totalUnits: number
  instanceCount: number
  stackCount: number
  lockedCount: number
  listedCount: number
}

export function InventorySummaryCards({ summary }: { summary: InventorySummaryData }) {
  const pnlPositive = summary.totalPnlCents > 0
  const pnlNegative = summary.totalPnlCents < 0
  const pnlPct =
    summary.totalCostCents && summary.totalCostCents > 0
      ? (summary.totalPnlCents / summary.totalCostCents) * 100
      : null
  return (
    <div className="grid grid-cols-2 gap-3 xl:grid-cols-4" data-testid="inventory-summary">
      <Card className="flex items-center gap-3 p-3">
        <span className="flex size-9 shrink-0 items-center justify-center rounded-[10px] border border-lavender-dim/30 bg-lavender-dim/10 text-lavender-dim">
          <Wallet className="size-4" aria-hidden />
        </span>
        <div className="min-w-0">
          <p className="micro-label text-text3">Total FVM value</p>
          <p className="num mt-0.5 text-lg font-bold text-text">{formatUsd(summary.totalValueCents)}</p>
          <p className="num text-[10px] text-text3">{formatQty(summary.totalUnits)} units on book</p>
        </div>
      </Card>
      <Card className="flex items-center gap-3 p-3">
        <span
          className={cn(
            'flex size-9 shrink-0 items-center justify-center rounded-[10px] border',
            pnlPositive
              ? 'border-profit/30 bg-profit/10 text-profit'
              : pnlNegative
                ? 'border-loss/30 bg-loss/10 text-loss'
                : 'border-line bg-raised text-text3',
          )}
        >
          {pnlNegative ? (
            <TrendingDown className="size-4" aria-hidden />
          ) : (
            <TrendingUp className="size-4" aria-hidden />
          )}
        </span>
        <div className="min-w-0">
          <p className="micro-label text-text3">Unrealized P&amp;L</p>
          <p
            className={cn(
              'num mt-0.5 text-lg font-bold',
              pnlPositive ? 'text-profit' : pnlNegative ? 'text-loss' : 'text-text',
            )}
          >
            {formatSignedUsd(summary.totalPnlCents)}
          </p>
          <p className="num text-[10px] text-text3">
            {pnlPct != null ? `${pnlPct >= 0 ? '+' : ''}${pnlPct.toFixed(2)}% vs cost basis` : 'Mark-to-FVM'}
          </p>
        </div>
      </Card>
      <Card className="flex items-center gap-3 p-3">
        <span className="flex size-9 shrink-0 items-center justify-center rounded-[10px] border border-warn/30 bg-warn/10 text-warn">
          <Lock className="size-4" aria-hidden />
        </span>
        <div className="min-w-0">
          <p className="micro-label text-text3">Locked / Listed</p>
          <p className="num mt-0.5 text-lg font-bold text-text">
            {summary.lockedCount}{' '}
            <span className="text-xs font-medium text-text3">locked</span> · {summary.listedCount}{' '}
            <span className="text-xs font-medium text-text3">listed</span>
          </p>
          <p className="text-[10px] text-text3">Locked rows are blocked; listed rows sit in orders</p>
        </div>
      </Card>
      <Card className="flex items-center gap-3 p-3">
        <span className="flex size-9 shrink-0 items-center justify-center rounded-[10px] border border-lavender/30 bg-lavender/10 text-lavender">
          <Layers className="size-4" aria-hidden />
        </span>
        <div className="min-w-0">
          <p className="micro-label text-text3">Stacks / Instances</p>
          <p className="num mt-0.5 text-lg font-bold text-text">
            {formatQty(summary.stackCount)}{' '}
            <span className="text-xs font-medium text-text3">stacks</span> ·{' '}
            {formatQty(summary.instanceCount)}{' '}
            <span className="text-xs font-medium text-text3">instances</span>
          </p>
          <p className="text-[10px] text-text3">Unique skins are tracked instance by instance</p>
        </div>
      </Card>
    </div>
  )
}
