import { cn } from '../../lib/cn'
import { floatBadgeLabels, normalizeFloatBadges } from '../../lib/floatRarity'
import { Badge } from './Badge'

export interface FloatBadgesProps {
  badges?: readonly string[] | null
  tier?: string | null
  className?: string
  testId?: string
}

/** Accessible shared rare-float badges rendered identically on Marketplace,
 * VAULT730, inventory inspect, containers and the Hall of Fame. */
export function FloatBadges({
  badges,
  tier,
  className,
  testId = 'float-badges',
}: FloatBadgesProps) {
  const keys = normalizeFloatBadges(badges, tier)
  if (keys.length === 0) {
    return null
  }
  const labels = floatBadgeLabels(keys)
  return (
    <span
      data-testid={testId}
      className={cn('inline-flex flex-wrap items-center gap-1', className)}
      aria-label={`Rare float: ${labels.join(', ')}`}
    >
      {keys.map((key, index) => (
        <Badge
          key={key}
          tone={key === 'min_float' ? 'mint' : 'lavender-dim'}
          className="px-1.5 py-0 text-micro"
        >
          {labels[index]}
        </Badge>
      ))}
    </span>
  )
}
