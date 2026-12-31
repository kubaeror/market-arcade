import type { UpgraderTargetView } from '../../api/games'
import { formatPercentBps, formatUsd, humanizeKey } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import {
  CATEGORY_LABELS,
  ELIGIBLE_CATEGORIES,
} from './useUpgraderTargetPicker'

export function UpgraderTargetPickerRow({
  target,
  favorite,
  selected,
  disabled,
  favoriteDisabled,
  onUse,
  onToggleFavorite,
}: {
  target: UpgraderTargetView
  favorite: boolean
  selected: boolean
  disabled: boolean
  favoriteDisabled: boolean
  onUse: () => void
  onToggleFavorite: () => void
}) {
  const name = itemDisplayName({ name: target.name, sku: target.sku })
  return (
    <li
      data-testid="upgrader-target-row"
      data-sku={target.sku}
      data-favorite={favorite ? 'true' : 'false'}
      data-selected={selected ? 'true' : 'false'}
      className="games-target-row flex min-w-0 flex-wrap items-center gap-2.5 p-2.5"
    >
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-1.5">
          <p
            className="min-w-0 truncate text-xs font-semibold text-text"
            title={`${name} · SKU ${target.sku}`}
          >
            {name}
          </p>
          {selected && (
            <Badge tone="lavender" data-tone="lavender" className="games-chip">
              Selected
            </Badge>
          )}
        </div>
        <div className="mt-1 flex flex-wrap items-center gap-1.5">
          <Badge tone="neutral" data-tone="outline" className="games-chip px-1.5 py-0 text-micro">
            {CATEGORY_LABELS[target.category as (typeof ELIGIBLE_CATEGORIES)[number]] ??
              humanizeKey(target.category)}
          </Badge>
          {target.stackable && (
            <Badge tone="outline" data-tone="outline" className="games-chip px-1.5 py-0 text-micro">
              Stackable
            </Badge>
          )}
          <span className="num text-[11px] font-semibold text-text">
            {formatUsd(target.expected_value_cents)}
          </span>
          <span className="text-[10px] text-text3">
            Advisory chance{' '}
            <span
              data-testid="upgrader-target-advisory-chance"
              className="num font-semibold text-text2"
            >
              {target.advisory_chance_bps != null
                ? formatPercentBps(target.advisory_chance_bps, { signed: false })
                : '—'}
            </span>
          </span>
        </div>
      </div>
      <div className="flex shrink-0 items-center gap-1.5">
        <button
          type="button"
          aria-pressed={favorite}
          aria-label={`${favorite ? 'Remove' : 'Add'} ${name} ${favorite ? 'from' : 'to'} favorites`}
          disabled={favoriteDisabled}
          onClick={onToggleFavorite}
          className="games-fav-toggle flex size-8 items-center justify-center transition-colors disabled:opacity-40"
        >
          <span aria-hidden className="text-sm leading-none">
            {favorite ? '★' : '☆'}
          </span>
        </button>
        <Button
          variant={selected ? 'outline' : 'secondary'}
          size="sm"
          className="games-use-btn"
          disabled={disabled}
          aria-pressed={selected}
          aria-label={`Use target: ${name}`}
          onClick={onUse}
        >
          Use target
        </Button>
      </div>
    </li>
  )
}
