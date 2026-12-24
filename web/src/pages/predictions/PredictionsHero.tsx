import type { ReactNode } from 'react'
import { ChartSpline, Layers, Wallet } from 'lucide-react'

import type { PredictionConfig } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { Badge } from '../../components/ui/Badge'

export function PredictionsHero({
  config,
  openCount,
  openPositions,
  positionValue,
  vaultBalance,
}: {
  config: PredictionConfig | undefined
  openCount: number
  openPositions: number
  positionValue: number
  vaultBalance: number
}) {
  return (
  <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
    <div
      aria-hidden
      className="pointer-events-none absolute inset-0"
      style={{
        background:
          'radial-gradient(65% 120% at 4% 0%, rgba(183,167,255,0.16), transparent 58%), radial-gradient(60% 110% at 96% 0%, rgba(38,255,133,0.12), transparent 62%), linear-gradient(125deg, #221f2c 0%, #16141d 62%, #221f2c 100%)',
      }}
    />
    <div className="relative grid gap-4 p-4 lg:grid-cols-[minmax(0,1fr)_420px] lg:items-center lg:p-5">
      <div className="flex items-start gap-3.5">
        <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-lavender-dim/35 bg-lavender-dim/10 text-lavender-dim shadow-[0_0_28px_-10px_rgba(183,167,255,0.8)]">
          <ChartSpline className="size-5" aria-hidden />
        </span>
        <div>
          <p className="micro-label text-lavender-dim/80">Vault Predictions</p>
          <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
            Trade world outcomes, settled in Vault Balance.
          </h1>
          <p className="mt-1 max-w-2xl text-xs leading-relaxed text-text2">
            Binary YES/NO markets on verifiable world events — regime shifts, vault intake,
            Armory rotations, market prices, rivals and leagues. A CPMM pool prices each side
            between 1¢ and 99¢; every trade is server-priced and deterministic.
          </p>
          <div className="mt-2 flex flex-wrap items-center gap-1.5">
            <Badge tone="lavender-dim" mono>
              {config ? `${(config.fee_bps / 100).toFixed(2)}% fee` : '1.00% fee'}
            </Badge>
            <Badge tone="lavender">Settled in Vault Balance</Badge>
            <Badge tone="neutral">Separate Prediction Tape</Badge>
          </div>
        </div>
      </div>
      <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
        <HeroStat label="Open markets" value={String(openCount)} icon={<Layers className="size-3.5" />} />
        <HeroStat label="Your positions" value={String(openPositions)} icon={<ChartSpline className="size-3.5" />} />
        <HeroStat
          label="Position value"
          value={formatUsd(positionValue)}
          icon={<Wallet className="size-3.5" />}
        />
        <HeroStat
          label="Vault Balance"
          value={formatUsd(vaultBalance)}
          icon={<Wallet className="size-3.5" />}
          tone="lavender"
        />
      </div>
    </div>
  </section>
  )
}

function HeroStat({
  label,
  value,
  icon,
  tone = 'default',
}: {
  label: string
  value: string
  icon: ReactNode
  tone?: 'default' | 'lavender'
}) {
  return (
    <div className="rounded-card border border-line bg-bg/45 px-3 py-2.5">
      <p className="flex items-center gap-1 text-micro tracking-wide text-text3 uppercase">
        <span className={tone === 'lavender' ? 'text-lavender' : 'text-lavender-dim'}>{icon}</span> {label}
      </p>
      <p
        className={cn(
          'num mt-1 text-sm font-semibold',
          tone === 'lavender' ? 'text-lavender' : 'text-text',
        )}
      >
        {value}
      </p>
    </div>
  )
}
