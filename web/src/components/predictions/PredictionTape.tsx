import { Link } from 'react-router-dom'
import { Radio } from 'lucide-react'

import type { PredictionTapeEntry } from '../../api/types'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { useIncrementalWindow } from '../../hooks/useIncrementalWindow'
import { shortRef } from '../../lib/actorLabels'
import { cn } from '../../lib/cn'
import { formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { formatPredictionCents, formatSharesMicro } from '../../lib/predictions'
import { Badge } from '../ui/Badge'
import { ListWindowControls } from '../ui/ListWindowControls'

function tapeTone(entry: PredictionTapeEntry): string {
  if (entry.side === 'yes') {
    return 'text-profit'
  }
  if (entry.side === 'no') {
    return 'text-loss'
  }
  return 'text-text2'
}

function tapeDescription(entry: PredictionTapeEntry): string {
  const action = entry.action || entry.kind
  if (entry.kind === 'trade' || action === 'buy' || action === 'sell') {
    const side = entry.side ? entry.side.toUpperCase() : '—'
    return `${humanizeKey(action)} ${side} · ${formatSharesMicro(entry.shares_micro)} shares @ ${formatPredictionCents(entry.price_cents)}`
  }
  if (entry.outcome === true) {
    return 'Resolved YES · winning shares paid 100¢'
  }
  if (entry.outcome === false) {
    return 'Resolved NO · winning shares paid 100¢'
  }
  if (entry.note) {
    return entry.note
  }
  return `${humanizeKey(entry.kind)}${entry.side ? ` · ${entry.side.toUpperCase()}` : ''}`
}

export function PredictionTapeList({
  entries,
  compact = false,
  marketQuestions,
}: {
  entries: PredictionTapeEntry[]
  compact?: boolean
  marketQuestions?: ReadonlyMap<string, string>
}) {
  const directory = useActorDirectory()
  const initial = compact ? 12 : 30
  const window = useIncrementalWindow({
    total: entries.length,
    step: initial,
    initial,
    resetKey: compact ? 'compact' : 'full',
  })
  if (entries.length === 0) {
    return (
      <p className="rounded-card border border-dashed border-line px-3 py-6 text-center text-xs text-text3">
        No Prediction Tape entries yet. Trades and settlements appear here separate from the
        skin Global Tape.
      </p>
    )
  }
  return (
    <div className="space-y-2">
    <ul className="space-y-1.5">
      {entries.slice(0, window.visibleCount).map((entry) => (
        <li
          key={`${entry.id}-${entry.kind}`}
          className="rounded-lg border border-line/70 bg-bg/35 px-2.5 py-2 text-[11px]"
        >
          <div className="flex items-center justify-between gap-2">
            <Link
              to={`/predictions/${encodeURIComponent(entry.market_id)}`}
              className="truncate font-medium text-text hover:text-lavender-dim"
              title={entry.market_id}
            >
              {marketQuestions?.get(entry.market_id) ?? `Prediction market ${shortRef(entry.market_id)}`}
            </Link>
            <span className="num shrink-0 text-[10px] text-text3">
              {formatWorldTime(entry.at_ms)}
            </span>
          </div>
          <p className={cn('mt-0.5', tapeTone(entry))}>{tapeDescription(entry)}</p>
          <div className="mt-1 flex flex-wrap items-center justify-between gap-1 text-[10px] text-text3">
            <span className="num truncate">
              <span title={entry.actor_id}>{directory.label(entry.actor_id, 'Trader')}</span> ·{' '}
              {humanizeKey(entry.kind)}
            </span>
            <span className="num flex items-center gap-1.5">
              {entry.amount_cents > 0 && <span>{formatUsd(entry.amount_cents)}</span>}
              {entry.fee_cents > 0 && <span>fee {formatUsd(entry.fee_cents)}</span>}
              {entry.kind !== 'trade' && <Badge tone="neutral">settlement</Badge>}
            </span>
          </div>
        </li>
      ))}
    </ul>
    {entries.length > initial && (
      <ListWindowControls
        visible={window.visibleCount}
        total={entries.length}
        step={initial}
        hasMore={window.hasMore}
        onShowMore={window.showMore}
        loadMoreLabel="Show more prediction tape"
        itemLabel="entries"
        ariaLabel="Prediction tape pagination"
      />
    )}
    </div>
  )
}

export function PredictionTapePanel({
  entries,
  marketQuestions,
}: {
  entries: PredictionTapeEntry[]
  marketQuestions?: ReadonlyMap<string, string>
}) {
  return (
    <section className="panel-surface overflow-hidden">
      <header className="flex items-center gap-2 border-b border-line px-4 py-3">
        <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender-dim">
          <Radio className="size-4" aria-hidden />
        </span>
        <div>
          <h2 className="font-display text-sm font-semibold text-text">Prediction Tape</h2>
          <p className="text-[11px] text-text3">
            Public prediction trades &amp; settlements — separate from the skin Global Tape
          </p>
        </div>
      </header>
      <div className="max-h-[560px] overflow-y-auto p-3">
        <PredictionTapeList entries={entries} compact marketQuestions={marketQuestions} />
      </div>
    </section>
  )
}
