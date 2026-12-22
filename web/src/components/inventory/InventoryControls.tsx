import { Link } from 'react-router-dom'
import {
  ArrowDown,
  ArrowUp,
  CheckCircle2,
  LayoutGrid,
  List,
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
import { buttonClasses } from '../ui/buttonClasses'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'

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
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <SearchInput
          value={filters.search}
          onChange={(value) => onChange({ search: value })}
          placeholder="Search inventory by name, base or SKU…"
          containerClassName="min-w-[200px] flex-1 sm:max-w-xs"
          inputSize="sm"
        />

        <label className="flex items-center gap-1.5 text-[11px] text-text3">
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

        <label className="flex items-center gap-1.5 text-[11px] text-text3">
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

        <button
          type="button"
          onClick={() => onChange({ sortDir: filters.sortDir === 'asc' ? 'desc' : 'asc' })}
          title={filters.sortDir === 'desc' ? 'Descending — click for ascending' : 'Ascending — click for descending'}
          className="inline-flex h-8 items-center gap-1 rounded-control border border-line bg-bg/60 px-2.5 text-[11px] text-text2 transition-colors hover:border-lavender/40 hover:text-lavender"
        >
          {filters.sortDir === 'desc' ? (
            <ArrowDown className="size-3.5" aria-hidden />
          ) : (
            <ArrowUp className="size-3.5" aria-hidden />
          )}
          <span className="sr-only">
            Sort direction: {filters.sortDir === 'desc' ? 'descending' : 'ascending'}
          </span>
          <span aria-hidden>{filters.sortDir === 'desc' ? 'Desc' : 'Asc'}</span>
        </button>

        <div
          role="group"
          aria-label="Layout"
          className="flex items-center gap-0.5 rounded-control border border-line bg-bg/60 p-0.5"
        >
          {(
            [
              { id: 'grid', label: 'Grid view', icon: LayoutGrid },
              { id: 'list', label: 'List view', icon: List },
            ] as Array<{ id: InventoryView; label: string; icon: typeof LayoutGrid }>
          ).map((option) => {
            const Icon = option.icon
            const active = filters.view === option.id
            return (
              <button
                key={option.id}
                type="button"
                aria-label={option.label}
                aria-pressed={active}
                title={option.label}
                onClick={() => onChange({ view: option.id })}
                className={cn(
                  'flex size-7 items-center justify-center rounded-lg transition-colors',
                  active ? 'bg-lavender/15 text-lavender' : 'text-text3 hover:text-text',
                )}
              >
                <Icon className="size-3.5" aria-hidden />
              </button>
            )
          })}
        </div>

        <Button
          variant="secondary"
          size="sm"
          onClick={onOpenFilters}
          leftIcon={<SlidersHorizontal className="size-3.5" />}
        >
          Filters
          {activeCount > 0 && (
            <span className="num rounded-full bg-lavender px-1.5 text-[10px] font-bold text-[#100f14]">
              {activeCount}
            </span>
          )}
        </Button>

        <Button
          variant={selectMode ? 'primary' : 'secondary'}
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

        <Link to="/inventory/containers" className={buttonClasses('secondary', 'sm')}>
          <Package className="size-3.5" aria-hidden /> Container Bay
        </Link>
        <Link to="/trade-up" className={buttonClasses('ghost', 'sm')}>
          Trade-Up
        </Link>
      </div>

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
                'inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-[11px] font-medium whitespace-nowrap transition-colors',
                active
                  ? 'border-lavender/45 bg-lavender/12 text-lavender'
                  : 'border-line bg-white/3 text-text2 hover:border-line-strong hover:text-text',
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
            className="ml-1 text-[11px] text-text3 hover:text-text"
          >
            Clear chips
          </button>
        )}
      </div>
    </div>
  )
}
