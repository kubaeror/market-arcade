import type { InventoryResponse } from '../../api/types'
import type { InventoryViewFilters } from '../../lib/inventoryFilters'
import { formatUsd } from '../../lib/format'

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
    <div className="flex flex-col gap-3 xl:flex-row xl:items-end xl:justify-between">
      <div>
        <div className="flex flex-wrap items-center gap-2">
          <h1 className="font-display text-2xl font-bold tracking-tight text-text">Inventory</h1>
          <span className="rounded-full border border-lavender/30 bg-lavender/10 px-2 py-0.5 text-[10px] font-semibold tracking-wide text-lavender uppercase">
            Stacks · instances · lockers
          </span>
          {fetching && <span className="text-[11px] text-text3">Syncing valuations…</span>}
        </div>
        <p className="mt-1 text-xs text-text2">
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
  )
}
