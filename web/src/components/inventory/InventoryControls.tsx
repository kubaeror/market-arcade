import {
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  ListChecks,
  Package,
  SlidersHorizontal,
  X,
} from 'lucide-react'

import { cn } from '../../lib/cn'
import {
  INVENTORY_CHIPS,
  type InventoryChipId,
} from '../../lib/inventory'
import {
  INVENTORY_GROUPINGS,
  INVENTORY_SORTS,
  activeInventoryFilterCount,
  type InventoryView,
  type InventoryViewFilters,
} from '../../lib/inventoryFilters'
import { Button } from '../ui/Button'
import { ButtonLink } from '../ui/ButtonLink'
import { CatalogToolbar } from '../ui/CatalogToolbar'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { ViewToggle } from '../ui/ViewToggle'

export function InventoryControls({
  filters,
  onChange,
  onOpenFilters,
  selectMode,
  onToggleSelectMode,
  onOpenRules,
  selectedCount,
}: {
  filters: InventoryViewFilters
  onChange: (patch: Partial<InventoryViewFilters>) => void
  onOpenFilters: () => void
  selectMode: boolean
  onToggleSelectMode: () => void
  onOpenRules: () => void
  selectedCount: number
}) {
  const activeCount = activeInventoryFilterCount(filters)

  const toggleChip = (chip: InventoryChipId) => {
    const next = filters.chips.includes(chip)
      ? filters.chips.filter((entry) => entry !== chip)
      : [...filters.chips, chip]
    onChange({ chips: next })
  }

  return (
    <CatalogToolbar
      title="Inventory catalog"
      meta={
        <>
          {filters.chips.length > 0 && (
            <span className="mr-2">
              <span className="num font-semibold text-text">{filters.chips.length}</span> smart
              {filters.chips.length === 1 ? ' filter' : ' filters'} active
            </span>
          )}
          Search by name, base or SKU; group, sort or filter server-side.
        </>
      }
      actions={
        <>
          <SearchInput
            value={filters.search}
            onChange={(value) => onChange({ search: value })}
            placeholder="Search inventory by name, base or SKU…"
            containerClassName="min-w-[200px] flex-1 sm:max-w-xs"
            inputSize="sm"
          />

          <label className="flex items-center gap-1.5 text-micro text-text3">
            <span className="hidden sm:inline">Group</span>
            <Select
              aria-label="Group inventory"
              size="sm"
              value={filters.groupBy}
              onChange={(value) => onChange({ groupBy: value })}
              options={INVENTORY_GROUPINGS}
              containerClassName="w-40"
            />
          </label>

          <label className="flex items-center gap-1.5 text-micro text-text3">
            <span className="hidden sm:inline">Sort</span>
            <Select
              aria-label="Sort inventory"
              size="sm"
              value={filters.sort}
              onChange={(value) => onChange({ sort: value })}
              options={INVENTORY_SORTS}
              containerClassName="w-40"
            />
          </label>

          <Button
            variant="secondary"
            size="sm"
            onClick={() => onChange({ sortDir: filters.sortDir === 'asc' ? 'desc' : 'asc' })}
            title={
              filters.sortDir === 'desc'
                ? 'Descending — click for ascending'
                : 'Ascending — click for descending'
            }
            leftIcon={
              filters.sortDir === 'desc' ? (
                <ArrowDown className="size-3.5" aria-hidden />
              ) : (
                <ArrowUp className="size-3.5" aria-hidden />
              )
            }
          >
            <span className="sr-only">Sort direction: </span>
            {filters.sortDir === 'desc' ? 'Desc' : 'Asc'}
          </Button>

          <ViewToggle<InventoryView>
            value={filters.view}
            onChange={(view) => onChange({ view })}
            ariaLabel="Layout"
          />

          <Button
            variant="secondary"
            size="sm"
            onClick={onOpenFilters}
            leftIcon={<SlidersHorizontal className="size-3.5" />}
          >
            Filters
            {activeCount > 0 && (
              <span className="num rounded-full bg-lavender px-1.5 text-micro font-bold text-on-accent">
                {activeCount}
              </span>
            )}
          </Button>

          <Button
            variant={selectMode ? 'active' : 'secondary'}
            size="sm"
            onClick={onToggleSelectMode}
            aria-pressed={selectMode}
            leftIcon={<CheckCircle2 className="size-3.5" />}
          >
            {selectMode ? `Selecting${selectedCount > 0 ? ` (${selectedCount})` : ''}` : 'Select'}
          </Button>

          <Button
            variant="secondary"
            size="sm"
            onClick={onOpenRules}
            leftIcon={<ListChecks className="size-3.5" />}
          >
            Auto-file rules
          </Button>

          <ButtonLink
            to="/inventory/containers"
            variant="secondary"
            size="sm"
            leftIcon={<Package className="size-3.5" aria-hidden />}
          >
            Container Bay
          </ButtonLink>
          <ButtonLink to="/trade-up" variant="ghost" size="sm">
            Trade-Up
          </ButtonLink>
        </>
      }
      chips={
        <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Smart filters">
          {INVENTORY_CHIPS.map((chip) => {
            const active = filters.chips.includes(chip.id)
            return (
              <button
                key={chip.id}
                type="button"
                title={chip.title}
                aria-pressed={active}
                onClick={() => toggleChip(chip.id)}
                className={cn(
                  'inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-micro font-medium whitespace-nowrap transition-colors',
                  active ? 'chip-active' : 'chip-idle',
                )}
              >
                {chip.label}
                {active && <X className="size-3" aria-hidden />}
              </button>
            )
          })}
          {filters.chips.length > 0 && (
            <button
              type="button"
              onClick={() => onChange({ chips: [] })}
              className="ml-1 text-micro font-medium text-text3 transition-colors hover:text-lavender"
            >
              Clear chips
            </button>
          )}
        </div>
      }
    />
  )
}
