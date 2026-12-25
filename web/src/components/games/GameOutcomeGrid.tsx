import type { GameOutcomeWire } from '../../api/games'
import { formatFloatMicro, formatPercentBps, formatUsd, humanizeKey } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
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

/** Client-resolved outcome cards for compact wire/history outcomes. Names
 * and images come from catalog lookup with a readable SKU fallback. */
export function GameOutcomeGrid({
  outcomes,
  lookup,
  revealedCount,
  className,
  compact = false,
}: GameOutcomeGridProps) {
  const visibleCount =
    revealedCount == null ? outcomes.length : Math.min(outcomes.length, Math.max(0, revealedCount))
  const visible = outcomes.slice(0, visibleCount)
  const hiddenCount = outcomes.length - visible.length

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
        {visible.map((outcome, index) => {
          const resolved = lookup?.get(outcome.sku)
          const name = itemDisplayName({ name: resolved?.name, sku: outcome.sku })
          const variant = [
            outcome.kind === 'instance' ? 'Unique' : 'Stack ×1',
            outcome.float_micro != null ? `float ${formatFloatMicro(outcome.float_micro)}` : null,
            outcome.pattern_tier ? humanizeKey(outcome.pattern_tier) : null,
            outcome.pattern_seed != null ? `seed ${outcome.pattern_seed}` : null,
          ]
            .filter(Boolean)
            .join(' · ')
          return (
            <article
              key={`${outcome.item_id}:${index}`}
              data-testid="game-outcome"
              data-sku={outcome.sku}
              data-kind={outcome.kind}
              data-roll-bps={outcome.roll_bps}
              data-item-id={outcome.item_id}
              className="games-card games-outcome-card flex min-w-0 items-start gap-2.5 rounded-card border border-line bg-bg/50 p-2.5"
            >
              <span className="games-outcome-icon flex size-12 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line bg-canvas/70">
                <ItemImage
                  image={resolved?.image}
                  alt={name}
                  className="size-full p-1"
                />
              </span>
              <div className="min-w-0 flex-1">
                <p className="line-clamp-1 text-xs font-semibold text-text" title={name}>
                  {name}
                </p>
                <p className="num mt-0.5 truncate text-[10px] text-text3" title={outcome.sku}>
                  {outcome.sku}
                </p>
                <p className="mt-1 truncate text-[10px] text-text3">{variant}</p>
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
