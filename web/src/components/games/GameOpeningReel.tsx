import type { GameOutcomeWire } from '../../api/games'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { ItemImage } from '../ui/ItemImage'
import type { GameOutcomeLookupEntry } from './GameOutcomeGrid'

export interface GameOpeningReelProps {
  outcomes: GameOutcomeWire[]
  lookup?: ReadonlyMap<string, GameOutcomeLookupEntry>
  revealedCount?: number
  /** When true, cards/reel settle with CSS; instant-resolve/reduced-motion pass false. */
  animated?: boolean
  className?: string
}

/** Presentation-only horizontal opening strip. It duplicates only actual
 * outcomes already returned by the server (never fabricated items) and stays
 * hidden from assistive tech — the existing GameOutcomeGrid remains the
 * authoritative accessible result list and reveal counter. */
export function GameOpeningReel({
  outcomes,
  lookup,
  revealedCount,
  animated = false,
  className,
}: GameOpeningReelProps) {
  if (outcomes.length === 0) {
    return null
  }
  const visibleCount =
    revealedCount == null ? outcomes.length : Math.min(outcomes.length, Math.max(0, revealedCount))
  const visible = outcomes.slice(0, visibleCount)

  return (
    <div
      data-testid="game-opening-reel"
      data-animated={animated ? 'true' : 'false'}
      data-revealed-count={visible.length}
      aria-hidden="true"
      className={cn('games-reel-stage', className)}
    >
      <div
        data-testid="game-opening-reel-track"
        data-animated={animated ? 'true' : 'false'}
        className={cn(
          'games-reel-track',
          animated && 'games-reel-track-settle motion-reduce:animate-none',
        )}
      >
        {visible.map((outcome, index) => {
          const resolved = lookup?.get(outcome.sku)
          const name = itemDisplayName({ name: resolved?.name, sku: outcome.sku })
          return (
            <div
              key={`${outcome.item_id}:${index}`}
              data-testid="game-opening-reel-card"
              data-sku={outcome.sku}
              data-roll-bps={outcome.roll_bps}
              aria-hidden="true"
              className={cn(
                'games-reel-card',
                animated && 'games-reel-card-settle motion-reduce:animate-none',
              )}
            >
              <span className="games-outcome-icon flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-lg border">
                <ItemImage image={resolved?.image} alt="" className="size-full p-1" />
              </span>
              <p
                className="line-clamp-1 max-w-full text-center text-[11px] leading-tight font-semibold text-white"
                title={name}
              >
                {name}
              </p>
              <p className="num games-outcome-value text-xs leading-none font-bold">
                {formatUsd(outcome.estimated_value_cents)}
              </p>
            </div>
          )
        })}
      </div>
    </div>
  )
}
