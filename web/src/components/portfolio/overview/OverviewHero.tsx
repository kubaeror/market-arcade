import { BarChart3, PieChart as PieIcon, TrendingUp, Wallet } from 'lucide-react'

import type { InventoryResponse, MeResponse } from '../../../api/types'
import { formatPercentBps, formatSignedUsd, formatUsd } from '../../../lib/format'
import { Badge } from '../../ui/Badge'
import { KpiCard, MiniKpi } from './overviewParts'

export function OverviewHero({
  me,
  inventory,
  items,
  predictionValue,
  openPositions,
  roiBps,
  externalInflows,
}: {
  me: MeResponse
  inventory: InventoryResponse | undefined
  items: InventoryResponse['items']
  predictionValue: number
  openPositions: number
  roiBps: number | null
  externalInflows: number
}) {
  return (
    <>
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(65% 130% at 4% 0%, rgba(128,108,245,0.16), transparent 58%), radial-gradient(55% 110% at 96% 0%, rgba(183,167,255,0.1), transparent 62%)',
          }}
        />
        <div className="relative grid gap-5 p-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,420px)] lg:items-center lg:p-5">
          <div>
            <p className="micro-label text-lavender/80">Net worth</p>
            <p className="num mt-1.5 font-display text-4xl leading-none font-bold tracking-tight text-text">
              {formatUsd(me.net_worth_cents)}
            </p>
            <div className="mt-2 flex flex-wrap items-center gap-1.5">
              <Badge tone={roiBps != null && roiBps >= 0 ? 'profit' : 'loss'}>
                ROI vs external inflows{' '}
                {roiBps != null ? formatPercentBps(roiBps) : '—'}
              </Badge>
              <Badge tone="neutral">
                External inflows {formatUsd(externalInflows)}
              </Badge>
              {me.titles.length > 0 && (
                <Badge tone="lavender">{me.titles.length} title{me.titles.length === 1 ? '' : 's'}</Badge>
              )}
            </div>
            <p className="mt-2 max-w-2xl text-[11px] leading-relaxed text-text3">
              Net worth = Market + Vault balances + escrow + inventory FVM + prediction marks −
              debt. External inflows (starting balances, codes, cash rewards) are excluded from
              trading performance and League Score.
            </p>
          </div>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <MiniKpi label="Market Balance" value={formatUsd(me.balances.market_cents)} tone="lavender-dim" />
            <MiniKpi label="Vault Balance" value={formatUsd(me.balances.vault_cents)} tone="lavender" />
            <MiniKpi label="Inventory FVM" value={formatUsd(me.inventory_fvm_cents)} />
            <MiniKpi
              label="Liabilities"
              value={formatUsd(me.debt_cents)}
              tone={me.debt_cents > 0 ? 'loss' : 'default'}
            />
          </div>
        </div>
      </section>

      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <KpiCard
          icon={<PieIcon className="size-4" aria-hidden />}
          label="Inventory value (FVM)"
          value={formatUsd(me.inventory_fvm_cents)}
          caption={`${inventory?.instance_count ?? items.filter((i) => i.kind === 'instance').length} instances · ${inventory?.stack_count ?? items.filter((i) => i.kind === 'stack').length} stacks · cost basis ${formatUsd(me.inventory_cost_basis_cents)}`}
        />
        <KpiCard
          icon={<TrendingUp className="size-4" aria-hidden />}
          label="Unrealized P&L"
          value={formatSignedUsd(me.unrealized_pnl_cents)}
          tone={me.unrealized_pnl_cents >= 0 ? 'profit' : 'loss'}
          caption="Live inventory marks vs cost basis"
        />
        <KpiCard
          icon={<BarChart3 className="size-4" aria-hidden />}
          label="Realized P&L"
          value={formatSignedUsd(me.realized_profit_cents)}
          tone={me.realized_profit_cents >= 0 ? 'profit' : 'loss'}
          caption="Lifetime realized trading P&L"
        />
        <KpiCard
          icon={<Wallet className="size-4" aria-hidden />}
          label="Prediction positions"
          value={formatUsd(predictionValue)}
          caption={`${openPositions} open position${(openPositions) === 1 ? '' : 's'}`}
        />
      </div>
    </>
  )
}
