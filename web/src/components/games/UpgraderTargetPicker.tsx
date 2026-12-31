import type { UpgraderTargetView } from '../../api/games'
import { Button } from '../ui/Button'
import { Skeleton } from '../ui/Skeleton'
import { InlineError } from '../ui/States'
import { UpgraderTargetPickerFilters } from './UpgraderTargetPickerFilters'
import { UpgraderTargetPickerRow } from './UpgraderTargetPickerRow'
import {
  useUpgraderTargetPicker,
  type UpgraderTargetPickerProps,
} from './useUpgraderTargetPicker'

export type { UpgraderTargetPickerProps } from './useUpgraderTargetPicker'

/** Read-only server target search with debounced query, category/value filters,
 * advisory presets, pagination and profile favorite targets. Target rows only
 * show server advisory values; authoritative chance comes from preview. */
export function UpgraderTargetPicker({
  stakeValueCents,
  selectedSku,
  onSelectTarget,
  disabled = false,
  className,
}: UpgraderTargetPickerProps) {
  const {
    search,
    setSearch,
    category,
    setCategory,
    minInput,
    setMinInput,
    maxInput,
    setMaxInput,
    preset,
    setPreset,
    favoritesOnly,
    setFavoritesOnly,
    favoriteSkus,
    preferencesLoaded,
    favoritePending,
    displayedItems,
    pinnedItems,
    pinnedQuery,
    targetsQuery,
    canUsePreset,
    nextCursor,
    loadMore,
    isFavorite,
    handleToggleFavorite,
  } = useUpgraderTargetPicker({ stakeValueCents })

  const renderRow = (target: UpgraderTargetView) => {
    const favorite = isFavorite(target)
    return (
      <UpgraderTargetPickerRow
        key={target.sku}
        target={target}
        favorite={favorite}
        selected={selectedSku === target.sku}
        disabled={disabled}
        favoriteDisabled={!preferencesLoaded || favoritePending}
        onUse={() => onSelectTarget(target)}
        onToggleFavorite={() => handleToggleFavorite(target)}
      />
    )
  }

  return (
    <section
      aria-label="Upgrader targets"
      data-testid="upgrader-target-picker"
      className={`games-panel games-panel-glow games-target-picker min-w-0 space-y-3 p-4 ${className ?? ''}`}
    >
      <header>
        <h2 className="font-display text-sm font-semibold text-text">Choose target</h2>
        <p className="mt-0.5 text-[11px] text-text3">
          Server-sorted targets. Presets only suggest targets; exact chance comes from preview.
        </p>
      </header>

      <UpgraderTargetPickerFilters
        search={search}
        setSearch={setSearch}
        category={category}
        setCategory={setCategory}
        minInput={minInput}
        setMinInput={setMinInput}
        maxInput={maxInput}
        setMaxInput={setMaxInput}
        preset={preset}
        setPreset={setPreset}
        favoritesOnly={favoritesOnly}
        setFavoritesOnly={setFavoritesOnly}
        disabled={disabled}
        canUsePreset={canUsePreset}
      />

      {favoriteSkus.length > 0 && (
        <section
          aria-label="Pinned favorite targets"
          data-testid="upgrader-pinned-favorites"
          className="games-pinned-panel space-y-2 p-2.5"
        >
          <h3 className="flex items-center gap-1.5 text-[11px] font-semibold text-warn">
            <span aria-hidden>★</span> Pinned favorites
          </h3>
          {pinnedItems.length > 0 ? (
            <ul className="space-y-1.5">{pinnedItems.map(renderRow)}</ul>
          ) : pinnedQuery.isError ? (
            <p className="text-[10px] text-text3">Could not load pinned favorites.</p>
          ) : pinnedQuery.isLoading ? (
            <p className="text-[10px] text-text3">Loading pinned favorites…</p>
          ) : (
            <p className="text-[10px] text-text3">No pinned favorites yet.</p>
          )}
        </section>
      )}

      {targetsQuery.isLoading && !targetsQuery.data ? (
        <div className="space-y-2" aria-hidden>
          {Array.from({ length: 3 }).map((_, index) => (
            <Skeleton key={index} className="h-16 w-full rounded-card" />
          ))}
        </div>
      ) : targetsQuery.isError && !targetsQuery.data ? (
        <InlineError
          error={targetsQuery.error}
          onRetry={() => void targetsQuery.refetch()}
        />
      ) : displayedItems.length === 0 ? (
        <p role="status" className="games-stat-tile text-center text-xs text-text3">
          No targets match these filters.
        </p>
      ) : (
        <>
          {targetsQuery.isError && (
            <InlineError
              error={targetsQuery.error}
              onRetry={() => void targetsQuery.refetch()}
            />
          )}
          <p className="num text-[10px] text-text3">
            {displayedItems.length} of {targetsQuery.data?.total ?? displayedItems.length} targets
            shown
          </p>
          <ul className="max-h-[520px] space-y-1.5 overflow-y-auto pr-1">
            {displayedItems.map(renderRow)}
          </ul>
          {nextCursor && (
            <div className="flex justify-center">
              <Button
                variant="secondary"
                size="sm"
                className="games-secondary"
                loading={targetsQuery.isFetching}
                onClick={loadMore}
              >
                Load more targets
              </Button>
            </div>
          )}
        </>
      )}
    </section>
  )
}
