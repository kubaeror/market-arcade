import { Flame } from 'lucide-react'

import type { ContainerOutcome } from '../../api/types'
import { rarityColor, rarityLabel } from '../../lib/catalogFacets'
import { editionText, wearText } from '../../lib/enumLabels'
import { cn } from '../../lib/cn'
import { floatView } from '../../lib/floatView'
import { formatFloatMicro, formatUsd, humanizeKey } from '../../lib/format'
import { isHitOutcome } from '../../lib/containers'
import { instanceDisplayName, itemDisplayName } from '../../lib/skuDisplay'
import { Badge, RarityPill } from '../ui/Badge'
import { FloatBadges } from '../ui/FloatBadges'
import { ItemFrame } from '../ui/ItemFrame'

/** Single opened container outcome card. */
export function ContainerOutcomeCard({
  outcome,
  index,
  checked,
  skipAnimation,
  bigPullThresholdCents,
  displayName,
  image,
  onToggle,
}: {
  outcome: ContainerOutcome
  index: number
  checked: boolean
  skipAnimation: boolean
  bigPullThresholdCents: number
  displayName: string
  image: string | null
  onToggle: (index: number) => void
}) {
  const hit = isHitOutcome(outcome, bigPullThresholdCents)
  const resolvedName = itemDisplayName({
    display_name: displayName,
    sku: outcome.sku,
    base_id: outcome.base_id,
  })
  const color = rarityColor(outcome.rarity)
  const floats = floatView({
    floatless:
      outcome.instance_id != null &&
      outcome.min_float_micro == null &&
      outcome.max_float_micro == null,
    float_micro: outcome.float_micro,
    float_percentile_bps: outcome.float_percentile_bps,
    float_tier: outcome.float_tier,
    float_badges: outcome.float_badges,
  })
  const variant = [
    wearText(outcome.wear),
    outcome.edition && outcome.edition !== 'normal' ? editionText(outcome.edition) : null,
    outcome.stat_trak && outcome.edition !== 'stattrak' ? 'StatTrak™' : null,
  ]
    .filter(Boolean)
    .join(' · ')
  return (
    <div
      className={cn(
        'relative flex items-start gap-2.5 rounded-card border p-2.5 transition-colors',
        hit
          ? 'border-lavender/50 bg-lavender/[0.055] shadow-[0_0_0_1px_rgba(128,108,245,0.15)]'
          : 'border-line bg-bg/40',
        checked && 'border-lavender/60 ring-1 ring-lavender/30',
        !skipAnimation && 'animate-slide-up',
      )}
      style={{
        background: hit
          ? undefined
          : `radial-gradient(120% 140% at 0% 0%, ${color}14 0%, transparent 55%), var(--color-canvas)`,
      }}
      data-testid="container-result"
      data-hit={hit ? 'true' : 'false'}
    >
      <input
        type="checkbox"
        checked={checked}
        onChange={() => onToggle(index)}
        aria-label={`Select ${resolvedName}`}
        className="mt-1 size-4 shrink-0 accent-lavender"
      />
      <ItemFrame
        image={image}
        alt={resolvedName}
        color={color}
        className="size-12 shrink-0 rounded-inner"
        imageClassName="p-1"
      />
      <div className="min-w-0 flex-1">
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0">
            <p className="line-clamp-1 text-xs font-semibold text-text" title={resolvedName}>
              {resolvedName}
            </p>
            <p className="mt-0.5 truncate text-micro text-text3">
              {variant || 'Stackable item'}
              {floats.float_micro != null ? ` · ${formatFloatMicro(floats.float_micro)}` : ''}
              {!floats.floatless && outcome.pattern_label ? ` · ${outcome.pattern_label}` : ''}
            </p>
          </div>
          <span className="num shrink-0 text-sm font-bold text-text">
            {formatUsd(outcome.estimated_value_cents)}
          </span>
        </div>
        <div className="mt-1.5 flex flex-wrap items-center gap-1">
          <RarityPill
            label={rarityLabel(outcome.rarity)}
            color={color}
            className="px-1.5 py-0 text-micro"
          />
          {hit && (
            <Badge tone="lavender" className="px-1.5 py-0 text-micro font-bold">
              <Flame className="size-2.5" aria-hidden /> HIT
              {outcome.big_pull ? ' · BIG PULL' : ''}
            </Badge>
          )}
          {outcome.stat_trak && outcome.edition !== 'stattrak' && (
            <Badge tone="info" className="px-1.5 py-0 text-micro">StatTrak™</Badge>
          )}
          {outcome.is_rare_special && (
            <Badge tone="lavender" className="px-1.5 py-0 text-micro">Rare special</Badge>
          )}
          <Badge tone="neutral" className="px-1.5 py-0 text-micro">
            {humanizeKey(outcome.group)}
          </Badge>
          <FloatBadges
            badges={floats.float_badges}
            tier={floats.float_tier}
            testId="container-float-badges"
          />
        </div>
        {outcome.instance_id && (
          <p className="num mt-1 truncate text-micro text-text3" title={`Instance ID: ${outcome.instance_id}`}>
            {instanceDisplayName(outcome.instance_id)}
          </p>
        )}
      </div>
    </div>
  )
}
