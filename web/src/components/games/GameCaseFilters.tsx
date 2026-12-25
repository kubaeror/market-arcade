import {
  GAME_FAMILY_OPTIONS,
  GAME_ORDER_OPTIONS,
  GAME_POOL_OPTIONS,
  GAME_RARITY_OPTIONS,
  GAME_SORT_OPTIONS,
  type GameFilters,
} from '../../lib/gameFilters'
import { cn } from '../../lib/cn'
import { Select } from '../ui/Select'

export interface GameCaseFiltersProps {
  value: GameFilters
  onChange: (next: GameFilters) => void
  seasonOptions?: Array<{ value: string; label: string }>
  className?: string
}

const EMPTY_OPTION = [{ value: '', label: 'All' }]

/** Shared game-case filter/sort toolbar (reused by the cases browser and
 * Battle case picker). View/favorites state stays URL/local only. */
export function GameCaseFilters({
  value,
  onChange,
  seasonOptions = [],
  className,
}: GameCaseFiltersProps) {
  const patch = (next: Partial<GameFilters>) => onChange({ ...value, ...next })
  const seasons = [{ value: '', label: 'All seasons' }, ...seasonOptions]

  return (
    <section
      aria-label="Game case filters"
      data-testid="game-case-filters"
      className={cn(
        'games-panel grid min-w-0 grid-cols-1 gap-2.5 rounded-panel border border-line bg-surface p-3 sm:grid-cols-2 lg:grid-cols-4 xl:grid-cols-8',
        className,
      )}
    >
      <div className="min-w-0 space-y-1">
        <span className="text-[10px] font-semibold tracking-[0.1em] text-game-cyan/75 uppercase">
          Family
        </span>
        <Select
          aria-label="Family"
          size="sm"
          value={value.family}
          onChange={(next) => patch({ family: next as GameFilters['family'] })}
          options={[...EMPTY_OPTION, ...GAME_FAMILY_OPTIONS]}
        />
      </div>
      <div className="min-w-0 space-y-1">
        <span className="text-[10px] font-semibold tracking-[0.1em] text-game-cyan/75 uppercase">
          Rarity
        </span>
        <Select
          aria-label="Rarity"
          size="sm"
          value={value.rarity}
          onChange={(next) => patch({ rarity: next as GameFilters['rarity'] })}
          options={[...EMPTY_OPTION, ...GAME_RARITY_OPTIONS]}
        />
      </div>
      <div className="min-w-0 space-y-1">
        <span className="text-[10px] font-semibold tracking-[0.1em] text-game-cyan/75 uppercase">
          Pool type
        </span>
        <Select
          aria-label="Pool type"
          size="sm"
          value={value.pool_type}
          onChange={(next) => patch({ pool_type: next as GameFilters['pool_type'] })}
          options={[...EMPTY_OPTION, ...GAME_POOL_OPTIONS]}
        />
      </div>
      <div className="min-w-0 space-y-1">
        <span className="text-[10px] font-semibold tracking-[0.1em] text-game-cyan/75 uppercase">
          Season
        </span>
        <Select
          aria-label="Season"
          size="sm"
          value={value.season}
          onChange={(next) => patch({ season: next })}
          options={seasons}
        />
      </div>
      <div className="min-w-0 space-y-1">
        <span className="text-[10px] font-semibold tracking-[0.1em] text-game-cyan/75 uppercase">
          Availability
        </span>
        <Select
          aria-label="Availability"
          size="sm"
          value={value.available}
          onChange={(next) => patch({ available: next as GameFilters['available'] })}
          options={[
            { value: '', label: 'All' },
            { value: 'true', label: 'Available' },
            { value: 'false', label: 'Locked' },
          ]}
        />
      </div>
      <label className="min-w-0 space-y-1 text-[10px] font-semibold tracking-[0.1em] text-game-cyan/75 uppercase">
        Event tag
        <input
          type="text"
          value={value.event_tag}
          onChange={(event) => patch({ event_tag: event.target.value })}
          placeholder="boom:sticker_boom"
          className="h-8 w-full rounded-control border border-game-line bg-game-bg/70 px-2 text-xs text-text outline-none transition-colors focus:border-game-cyan/60"
        />
      </label>
      <div className="min-w-0 space-y-1">
        <span className="text-[10px] font-semibold tracking-[0.1em] text-game-cyan/75 uppercase">
          Sort
        </span>
        <Select
          aria-label="Sort"
          size="sm"
          value={value.sort}
          onChange={(next) => patch({ sort: next as GameFilters['sort'] })}
          options={GAME_SORT_OPTIONS}
        />
      </div>
      <div className="min-w-0 space-y-1">
        <span className="text-[10px] font-semibold tracking-[0.1em] text-game-cyan/75 uppercase">
          Order
        </span>
        <Select
          aria-label="Order"
          size="sm"
          value={value.order}
          onChange={(next) => patch({ order: next as GameFilters['order'] })}
          options={GAME_ORDER_OPTIONS}
        />
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-game-line/70 pt-2.5 sm:col-span-2 lg:col-span-4 xl:col-span-8">
        <label className="flex cursor-pointer items-center gap-2 text-xs text-text2">
          <input
            type="checkbox"
            checked={value.favorites}
            onChange={(event) => patch({ favorites: event.target.checked })}
            className="size-4 accent-lavender"
          />
          Favorites only
        </label>
        <div className="inline-flex items-center rounded-full border border-game-line bg-game-bg/60 p-1 shadow-[inset_0_1px_0_rgba(255,255,255,0.05)]">
          {(['grid', 'list'] as const).map((view) => (
            <button
              key={view}
              type="button"
              aria-pressed={value.view === view}
              onClick={() => patch({ view })}
              className={cn(
                'rounded-full border px-3 py-1 text-[11px] font-semibold capitalize transition-all',
                value.view === view
                  ? 'border-game-cyan/50 bg-gradient-to-r from-game-cyan/20 to-game-violet/25 text-white shadow-[0_0_14px_-2px_rgba(53,231,255,0.55)]'
                  : 'border-transparent text-text3 hover:text-text2',
              )}
            >
              {view === 'grid' ? 'Grid' : 'List'}
            </button>
          ))}
        </div>
      </div>
    </section>
  )
}
