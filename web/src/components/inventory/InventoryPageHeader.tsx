import type { InventoryResponse } from '../../api/types'
import type { InventoryViewFilters } from '../../lib/inventoryFilters'
import { formatUsd } from '../../lib/format'
import { PURPLE_HERO_GRADIENT, heroAccentOverlay } from '../../lib/heroTheme'

/** Inventory title + live count/value summary line. */
export function InventoryPageHeader({
  data,
  filters,
  filteredCount,
  summary,
  fetching,
}: {
  data: InventoryResponse | undefined
  filters: InventoryViewFilters
  filteredCount: number
  summary: { totalUnits: number; totalValueCents: number }
  fetching: boolean
}) {
  return (
    <section
      aria-label="Inventory overview"
      data-hero-gradient="purple"
      className="relative overflow-hidden rounded-panel border border-white/10 px-4 py-4 shadow-card md:px-5"
      style={{ background: PURPLE_HERO_GRADIENT }}
    >
      <div
        className="pointer-events-none absolute inset-0"
        style={{
          background:
            'linear-gradient(90deg, rgba(16,15,20,0.78) 0%, rgba(16,15,20,0.56) 52%, rgba(16,15,20,0.2) 100%)',
        }}
        aria-hidden
      />
      <div
        className="pointer-events-none absolute inset-0"
        style={{ background: heroAccentOverlay('#ccd2ff') }}
        aria-hidden
      />
      <div className="relative flex flex-col gap-3 xl:flex-row xl:items-end xl:justify-between">
      <div>
        <div className="flex flex-wrap items-center gap-2">
          <h1 className="font-display text-2xl font-bold tracking-tight text-white">Inventory</h1>
          <span className="rounded-full border border-white/20 bg-white/12 px-2 py-0.5 text-[10px] font-semibold tracking-wide text-lavender uppercase backdrop-blur">
            Stacks · instances · storage
          </span>
          {fetching && <span className="text-[11px] text-white/75">Syncing valuations…</span>}
        </div>
        <p className="mt-1 text-xs text-white/80">
          {data ? (
            <>
              <span className="num font-semibold text-text">{filteredCount}</span> entr
              {filteredCount === 1 ? 'y' : 'ies'} shown ·{' '}
              <span className="num">{summary.totalUnits}</span> units · FVM{' '}
              <span className="num text-lavender">{formatUsd(summary.totalValueCents)}</span>
              {filters.lockerId && (
                <>
                  {' '}
                  · locker{' '}
                  <span className="text-text2">
                    {data.lockers?.find((locker) => locker.id === filters.lockerId)?.name ??
                      filters.lockerId}
                  </span>
                </>
              )}
            </>
          ) : (
            'Every stack, bundle and unique instance you own — grouped, sortable and ready for vault, market and crafting actions.'
          )}
        </p>
      </div>
      </div>
    </section>
  )
}
