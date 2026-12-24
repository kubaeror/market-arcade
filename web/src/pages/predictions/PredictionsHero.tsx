import type { ReactNode } from 'react'
import { ChartSpline, Layers, Wallet } from 'lucide-react'

import type { PredictionConfig } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { PageHeader } from '../../components/layout/PageHeader'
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
    <PageHeader
      hero
      icon={<ChartSpline className="size-5" aria-hidden />}
      eyebrow="Vault Predictions"
      title="Trade world outcomes, settled in Vault Balance."
      subtitle="Binary YES/NO markets on verifiable world events — regime shifts, vault intake, Armory rotations, market prices, rivals and leagues. A CPMM pool prices each side between 1¢ and 99¢; every trade is server-priced and deterministic."
      badges={
        <>
          <Badge tone="info" mono>
            {config ? `${(config.fee_bps / 100).toFixed(2)}% fee` : '1.00% fee'}
          </Badge>
          <Badge tone="lavender">Settled in Vault Balance</Badge>
          <Badge tone="neutral">Separate Prediction Tape</Badge>
        </>
      }
    >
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
    </PageHeader>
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
        <span className={tone === 'lavender' ? 'text-lavender' : 'text-lavender-dim'}>{icon}</span>{' '}
        {label}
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
