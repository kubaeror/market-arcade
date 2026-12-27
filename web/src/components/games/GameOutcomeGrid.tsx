import { useState } from 'react'

import type { GameOutcomeWire } from '../../api/games'
import { formatFloatMicro, formatPercentBps, formatUsd, humanizeKey } from '../../lib/format'
import { groupGameOutcomes } from '../../lib/gameOutcomeGroups'
import { cn } from '../../lib/cn'
import { Badge } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'

export interface GameOutcomeLookupEntry {
  name: string
  image: string
}

export interface GameOutcomeGridProps {
  outcomes: GameOutcomeWire[]
  lookup?: ReadonlyMap<string, GameOutcomeLookupEntry>
  revealedCount?: number
  className?: string
  compact?: boolean
}

function outcomeVariant(outcome: GameOutcomeWire): string {
  return [
    outcome.kind === 'instance' ? 'Unique' : 'Stack ×1',
    outcome.float_micro != null ? `float ${formatFloatMicro(outcome.float_micro)}` : null,
    outcome.pattern_tier ? humanizeKey(outcome.pattern_tier) : null,
    outcome.pattern_seed != null ? `seed ${outcome.pattern_seed}` : null,
  ]
    .filter(Boolean)
    .join(' · ')
}

/** Client-resolved SKU-grouped outcome cards for compact wire/history outcomes.
 * Names and images come from catalog lookup with a readable SKU fallback;
 * single outcomes keep the existing card, duplicates collapse into `Name ×N`
 * with expandable individual details. */
export function GameOutcomeGrid({
  outcomes,
  lookup,
  revealedCount,
  className,
  compact = false,
}: GameOutcomeGridProps) {
  const [expanded, setExpanded] = useState<Set<string>>(() => new Set())
  const visibleCount =
    revealedCount == null ? outcomes.length : Math.min(outcomes.length, Math.max(0, revealedCount))
  const visible = outcomes.slice(0, visibleCount)
  const hiddenCount = outcomes.length - visible.length
  const groups = groupGameOutcomes(visible, { lookup })

  const toggleExpanded = (sku: string) => {
    setExpanded((current) => {
      const next = new Set(current)
      if (next.has(sku)) {
        next.delete(sku)
      } else {
        next.add(sku)
      }
      return next
    })
  }

  return (
    <div className={cn('min-w-0 space-y-2', className)} data-testid="game-outcome-grid">
      <div
        className={cn(
          'grid min-w-0 gap-2',
          compact
            ? 'grid-cols-1 sm:grid-cols-2'
            : 'grid-cols-1 sm:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4',
        )}
      >
        {groups.map((group) => {
          const resolved = lookup?.get(group.sku)
          if (group.count === 1) {
            const outcome = group.outcomes[0]
            return (
              <article
                key={`${outcome.item_id}:0`}
                data-testid="game-outcome"
                data-sku={outcome.sku}
                data-kind={outcome.kind}
                data-roll-bps={outcome.roll_bps}
                data-item-id={outcome.item_id}
                className="games-card games-outcome-card flex min-w-0 items-start gap-2.5 rounded-card border border-line bg-bg/50 p-2.5"
              >
                <span className="games-outcome-icon flex size-12 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line bg-canvas/70">
                  <ItemImage image={resolved?.image} alt={group.displayName} className="size-full p-1" />
                </span>
                <div className="min-w-0 flex-1">
                  <p className="line-clamp-1 text-xs font-semibold text-text" title={group.displayName}>
                    {group.displayName}
                  </p>
                  <p className="mt-1 truncate text-[10px] text-text3">{outcomeVariant(outcome)}</p>
                  <div className="mt-1.5 flex flex-wrap items-center justify-between gap-1">
                    <span className="num games-outcome-value text-sm font-bold text-text">
                      {formatUsd(outcome.estimated_value_cents)}
                    </span>
                    <Badge
                      tone="outline"
                      mono
                      data-tone="outline"
                      className="games-chip px-1.5 py-0 text-micro"
                    >
                      roll {outcome.roll_bps} bps ({formatPercentBps(outcome.roll_bps, { signed: false, trim: true })})
                    </Badge>
                  </div>
                </div>
              </article>
            )
          }
          const isExpanded = expanded.has(group.sku)
          const variant = [
            group.hasUnique ? 'Unique' : 'Stack',
            `${group.qty} outcome${group.qty === 1 ? '' : 's'}`,
            group.floatRangeMicro
              ? `float ${formatFloatMicro(group.floatRangeMicro.minMicro)}–${formatFloatMicro(group.floatRangeMicro.maxMicro)}`
              : null,
          ]
            .filter(Boolean)
            .join(' · ')
          return (
            <article
              key={group.sku}
              data-testid="game-outcome-group"
              data-sku={group.sku}
              data-count={group.count}
              data-qty={group.qty}
              className="games-card games-outcome-card games-outcome-group min-w-0 space-y-2 rounded-card border border-line bg-bg/50 p-2.5"
            >
              <div className="flex min-w-0 items-start gap-2.5">
                <span className="games-outcome-icon flex size-12 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line bg-canvas/70">
                  <ItemImage image={resolved?.image} alt={group.displayName} className="size-full p-1" />
                </span>
                <div className="min-w-0 flex-1">
                  <p className="line-clamp-1 text-xs font-semibold text-text" title={group.displayName}>
                    {group.displayName} ×{group.count}
                  </p>
                  <p className="mt-1 truncate text-[10px] text-text3">{variant}</p>
                  <div className="mt-1.5 flex flex-wrap items-center justify-between gap-1">
                    <span className="num games-outcome-value text-sm font-bold text-text">
                      {formatUsd(group.totalEstimatedValueCents)}
                    </span>
                    <span className="text-[10px] text-text3">total estimated</span>
                  </div>
                </div>
              </div>
              <button
                type="button"
                data-testid="game-outcome-expand"
                aria-expanded={isExpanded}
                onClick={() => toggleExpanded(group.sku)}
                className="rounded-control border border-line px-2 py-1 text-[10px] font-semibold text-text2 hover:border-line-strong hover:text-text"
              >
                {isExpanded ? 'Hide details' : 'Show details'}
              </button>
              {isExpanded && (
                <ul className="max-h-48 space-y-1 overflow-y-auto border-t border-line/70 pt-2">
                  {group.outcomes.map((outcome, index) => (
                    <li
                      key={`${outcome.item_id}:${index}`}
                      data-testid="game-outcome-detail"
                      data-item-id={outcome.item_id}
                      data-sku={outcome.sku}
                      className="flex flex-wrap items-center justify-between gap-1 rounded-card border border-line/60 bg-bg/30 px-2 py-1 text-[10px] text-text2"
                    >
                      <span className="min-w-0 truncate font-medium text-text">
                        {group.displayName}
                      </span>
                      <span className="num text-text3">
                        {outcomeVariant(outcome)} · {formatUsd(outcome.estimated_value_cents)}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </article>
          )
        })}
      </div>
      {hiddenCount > 0 && (
        <p className="text-xs text-text3" role="status">
          {hiddenCount} more outcome{hiddenCount === 1 ? '' : 's'} pending reveal…
        </p>
      )}
    </div>
  )
}
