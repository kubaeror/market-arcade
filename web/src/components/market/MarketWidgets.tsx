import type { ReactNode } from 'react'
import { Activity, BarChart3, Brain, CircleDollarSign, Gauge, ShieldCheck } from 'lucide-react'

import type { ConsensusSnapshot, DemandSignal, MarketQuote, MarketItemSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionText } from '../../lib/enumLabels'
import {
  formatPercentBps,
  formatQty,
  formatRateBps,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { ProgressBar } from '../ui/ProgressBar'
import { ChangeBadge } from '../ui/Usd'

export function PriceStatsPanel({ item }: { item: MarketItemSummary & { stats?: MarketQuote } }) {
  const stats = item.stats
  const rows: Array<{ label: string; value: ReactNode }> = [
    { label: 'Last trade', value: item.last_price_cents != null ? formatUsd(item.last_price_cents) : '—' },
    {
      label: 'Steam ref (simulated)',
      value: <span className="text-lavender-dim">{formatUsd(item.reference_price_cents)}</span>,
    },
    {
      label: 'Fair Value Mark',
      value: (
        <span className="text-lavender-dim">
          {formatUsd(item.fvm_cents)}{' '}
          <span className="text-[10px] font-normal text-text3">
            conf {formatRateBps(item.confidence_bps, 0)}
          </span>
        </span>
      ),
    },
    {
      label: 'Best bid',
      value: item.best_bid_cents != null ? <span className="text-profit">{formatUsd(item.best_bid_cents)}</span> : '—',
    },
    {
      label: 'Best ask',
      value: item.best_ask_cents != null ? <span className="text-loss">{formatUsd(item.best_ask_cents)}</span> : '—',
    },
    {
      label: 'Spread',
      value:
        item.spread_bps != null
          ? formatPercentBps(item.spread_bps, { signed: false, decimals: 2 })
          : '—',
    },
    {
      label: '24h change',
      value: <ChangeBadge bps={item.change_24h_bps} />,
    },
    {
      label: '7d change',
      value: <ChangeBadge bps={item.change_7d_bps} />,
    },
    {
      label: '24h volume',
      value: `${formatQty(item.volume_24h_qty)} units · ${formatUsd(item.volume_24h_gross_cents)}`,
    },
    {
      label: '24h range',
      value:
        stats?.low_24h_cents != null && stats?.high_24h_cents != null
          ? `${formatUsd(stats.low_24h_cents)} – ${formatUsd(stats.high_24h_cents)}`
          : '—',
    },
    {
      label: 'Catalog seed',
      value: formatUsd(item.seed_price_cents),
    },
    {
      label: 'Liquidity tier',
      value: <span className="capitalize">{humanizeKey(item.liquidity_tier)}</span>,
    },
  ]

  return (
    <Panel
      title="Price & market stats"
      subtitle="All values computed server-side; Steam reference is simulated"
      icon={<CircleDollarSign className="size-4" />}
      bodyClassName="p-3"
    >
      <dl className="grid grid-cols-2 gap-x-4 gap-y-3 sm:grid-cols-3">
        {rows.map((row) => (
          <div key={row.label} className="min-w-0 rounded-lg border border-line/70 bg-bg/35 px-2.5 py-2">
            <dt className="truncate text-[10px] tracking-wide text-text3 uppercase">{row.label}</dt>
            <dd className="num mt-1 text-[13px] font-semibold break-words text-text">{row.value}</dd>
          </div>
        ))}
      </dl>
    </Panel>
  )
}

export function DemandWidget({ demand }: { demand: DemandSignal }) {
  const tone =
    demand.label === 'heating' ? 'profit' : demand.label === 'cooling' ? 'loss' : 'info'
  return (
    <Panel
      title="Demand pulse"
      subtitle="Live VAULT730 meta popularity indicator"
      icon={<Activity className="size-4" />}
      bodyClassName="space-y-3 p-3.5"
    >
      <div className="flex items-center justify-between gap-2">
        <Badge tone={tone}>
          <Gauge className="size-3" aria-hidden /> {humanizeKey(demand.label)}
        </Badge>
        <span className="num text-xs text-text2">
          score {(demand.score_bps / 100).toFixed(1)}
        </span>
      </div>
      <ProgressBar
        value={Math.min(20_000, Math.max(0, demand.score_bps))}
        max={20_000}
        tone={demand.label === 'heating' ? 'profit' : demand.label === 'cooling' ? 'loss' : 'lavender-dim'}
        size="sm"
        label={`Demand score ${(demand.score_bps / 100).toFixed(1)} · neutral 100.0`}
      />
      <p className="text-[11px] leading-relaxed text-text3">
        Demand shifts over game ticks with attention signals and events. Around 100 is steady; above
        is heating, below is cooling.
      </p>
    </Panel>
  )
}

export function ConsensusWidget({ consensus }: { consensus: ConsensusSnapshot }) {
  return (
    <Panel
      title="Analyst consensus"
      subtitle={`${consensus.analyst_count} analysts · 7-day target range`}
      icon={<Brain className="size-4" />}
      tone="lavender-dim"
      bodyClassName="space-y-3 p-3.5"
    >
      <div className="grid grid-cols-3 gap-2">
        <div className="rounded-lg border border-line bg-bg/40 p-2.5">
          <p className="text-[10px] tracking-wide text-text3 uppercase">Median target</p>
          <p className="num mt-1 text-base font-semibold text-lavender-dim">
            {formatUsd(consensus.median_target_cents)}
          </p>
        </div>
        <div className="rounded-lg border border-line bg-bg/40 p-2.5">
          <p className="text-[10px] tracking-wide text-text3 uppercase">Expected</p>
          <p className="mt-1">
            <ChangeBadge bps={consensus.expected_change_bps} />
          </p>
        </div>
        <div className="rounded-lg border border-line bg-bg/40 p-2.5">
          <p className="text-[10px] tracking-wide text-text3 uppercase">Confidence</p>
          <p className="num mt-1 text-base font-semibold text-text">
            {formatRateBps(consensus.confidence_bps, 0)}
          </p>
        </div>
      </div>

      <div className="space-y-1.5">
        <div className="flex h-2 overflow-hidden rounded-full bg-white/8">
          <div className="bg-profit" style={{ width: `${consensus.bullish_bps / 100}%` }} />
          <div className="bg-text3/50" style={{ width: `${consensus.neutral_bps / 100}%` }} />
          <div className="bg-loss" style={{ width: `${consensus.bearish_bps / 100}%` }} />
        </div>
        <div className="num flex items-center justify-between text-[10px]">
          <span className="text-profit">Bullish {formatRateBps(consensus.bullish_bps, 0)}</span>
          <span className="text-text3">Neutral {formatRateBps(consensus.neutral_bps, 0)}</span>
          <span className="text-loss">Bearish {formatRateBps(consensus.bearish_bps, 0)}</span>
        </div>
      </div>

      <div className="flex items-center justify-between text-[11px] text-text3">
        <span className="num">
          Range {formatUsd(consensus.low_target_cents)} – {formatUsd(consensus.high_target_cents)}
        </span>
        <span className="num">Updated {formatWorldTime(consensus.updated_at_ms)}</span>
      </div>

      {consensus.estimates.length > 0 && (
        <div className="grid gap-1.5 sm:grid-cols-2">
          {consensus.estimates.slice(0, 6).map((estimate) => (
            <div
              key={estimate.analyst_id}
              className="flex items-center justify-between gap-2 rounded-lg border border-line/70 bg-bg/30 px-2 py-1.5 text-[11px]"
            >
              <span className="min-w-0 truncate text-text2">
                {estimate.analyst_name}
                <span className="ml-1 text-[10px] text-text3">{humanizeKey(estimate.style)}</span>
              </span>
              <span className="num shrink-0 font-medium text-text">
                {formatUsd(estimate.target_cents)}
              </span>
            </div>
          ))}
        </div>
      )}
    </Panel>
  )
}

export function MarketBadges({
  item,
}: {
  item: MarketItemSummary & { stats?: MarketQuote }
}) {
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      <Badge tone="neutral">{item.category_name}</Badge>
      {item.collection_name && <Badge tone="neutral">{item.collection_name}</Badge>}
      {item.provenance_eligible && (
        <Badge tone="lavender-dim">
          <ShieldCheck className="size-3" aria-hidden /> Pedigree eligible
        </Badge>
      )}
      {item.wear_name && <Badge tone="outline">{item.wear_name}</Badge>}
      {item.edition && item.edition !== 'normal' && (
        <Badge tone="outline">{editionText(item.edition)}</Badge>
      )}
      {item.stackable && <Badge tone="neutral">Stackable</Badge>}
      {item.demand && (
        <Badge
          tone={item.demand.label === 'heating' ? 'profit' : item.demand.label === 'cooling' ? 'loss' : 'info'}
          className={cn('capitalize')}
        >
          {item.demand.label}
        </Badge>
      )}
      {item.stats?.liquidity_tier && (
        <Badge tone="neutral">
          <BarChart3 className="size-3" aria-hidden /> {humanizeKey(item.stats.liquidity_tier)} liquidity
        </Badge>
      )}
    </div>
  )
}
