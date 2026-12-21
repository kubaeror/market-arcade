import type { JournalStats } from '../../lib/journal'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatQty, formatSignedUsd, formatUsd } from '../../lib/format'

export function JournalSummaryCards({
  entriesCount,
  filteredCount,
  tagCount,
  bucketCount,
  stats,
}: {
  entriesCount: number
  filteredCount: number
  tagCount: number
  bucketCount: number
  stats: { overall: JournalStats; byTag: JournalStats[] }
}) {
  return (
        <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-5">
          <StatCard label="Entries in view" value={formatQty(filteredCount)} caption={`${entriesCount} total loaded`} />
          <StatCard
            label="Known realized P&L"
            value={formatSignedUsd(stats.overall.pnlCents)}
            tone={stats.overall.pnlCents >= 0 ? 'profit' : 'loss'}
            caption={`${stats.overall.resolvedCount} entries with reported P&L`}
          />
          <StatCard
            label="Win rate"
            value={
              stats.overall.winRateBps != null
                ? formatPercentBps(stats.overall.winRateBps, { signed: false })
                : '—'
            }
            caption={`${stats.overall.wins}W · ${stats.overall.losses}L`}
          />
          <StatCard
            label="ROI on known results"
            value={stats.overall.roiBps != null ? formatPercentBps(stats.overall.roiBps) : '—'}
            tone={
              stats.overall.roiBps == null ? 'default' : stats.overall.roiBps >= 0 ? 'profit' : 'loss'
            }
            caption={`basis ${formatUsd(stats.overall.costCents)}`}
          />
          <StatCard
            label="Strategy tags"
            value={String(tagCount)}
            caption={`${bucketCount} tag buckets`}
          />
        </div>
  )
}

function StatCard({
  label,
  value,
  caption,
  tone = 'default',
}: {
  label: string
  value: string
  caption: string
  tone?: 'default' | 'profit' | 'loss'
}) {
  return (
    <article className="card-surface p-3.5">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'num mt-1 text-lg font-bold',
          tone === 'profit' ? 'text-profit' : tone === 'loss' ? 'text-loss' : 'text-text',
        )}
      >
        {value}
      </p>
      <p className="mt-1 text-[10px] text-text3">{caption}</p>
    </article>
  )
}
