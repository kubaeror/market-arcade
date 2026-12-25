import { RotateCcw } from 'lucide-react'

import type { Category } from '../../api/types'
import {
  COLLECTION_OPTIONS,
  EDITION_OPTIONS,
  RARITY_OPTIONS,
  WEAR_OPTIONS,
} from '../../lib/catalogFacets'
import { SOURCE_LABELS } from '../../lib/inventory'
import {
  activeInventoryFilterCount,
  DEFAULT_INVENTORY_FILTERS,
  type InventoryViewFilters,
} from '../../lib/inventoryFilters'
import {
  FilterDrawer,
  FilterField,
  FloatField,
  PriceField,
  ToggleRow,
} from '../ui/Filters'
import { Select } from '../ui/Select'

export function InventoryFilterDrawer({
  open,
  onClose,
  filters,
  categories,
  onChange,
}: {
  open: boolean
  onClose: () => void
  filters: InventoryViewFilters
  categories: Category[]
  onChange: (patch: Partial<InventoryViewFilters>) => void
}) {
  const activeCount = activeInventoryFilterCount(filters)
  const sortedCategories = [...categories].sort((a, b) => a.order - b.order)
  const resetFilters = () =>
    onChange({
      search: DEFAULT_INVENTORY_FILTERS.search,
      category: DEFAULT_INVENTORY_FILTERS.category,
      rarity: DEFAULT_INVENTORY_FILTERS.rarity,
      collection: DEFAULT_INVENTORY_FILTERS.collection,
      wear: DEFAULT_INVENTORY_FILTERS.wear,
      edition: DEFAULT_INVENTORY_FILTERS.edition,
      floatMinMicro: DEFAULT_INVENTORY_FILTERS.floatMinMicro,
      floatMaxMicro: DEFAULT_INVENTORY_FILTERS.floatMaxMicro,
      status: DEFAULT_INVENTORY_FILTERS.status,
      source: DEFAULT_INVENTORY_FILTERS.source,
      kind: DEFAULT_INVENTORY_FILTERS.kind,
      hasStickers: false,
      minValueCents: '',
      maxValueCents: '',
      chips: [],
    })

  return (
    <FilterDrawer
      open={open}
      onClose={onClose}
      title="Inventory filters"
      subtitle="Server-side filters combine with smart chips and your locker selection"
      showCount={false}
      resetLabel="Reset filters"
      applyLabel="Show results"
      onReset={resetFilters}
      footerNote={
        activeCount > 0
          ? `${activeCount} filter${activeCount === 1 ? '' : 's'} active (including smart chips and locker selection)`
          : undefined
      }
    >
      <div className="space-y-4">
        <div className="grid gap-3 sm:grid-cols-2">
          <FilterField label="Category">
            <Select
              aria-label="Category filter"
              size="sm"
              value={filters.category}
              onChange={(value) => onChange({ category: value })}
              options={[
                { value: '', label: 'All categories' },
                ...sortedCategories.map((category) => ({
                  value: category.id,
                  label: category.name,
                })),
              ]}
            />
          </FilterField>
          <FilterField label="Rarity">
            <Select
              aria-label="Rarity filter"
              size="sm"
              value={filters.rarity}
              onChange={(value) => onChange({ rarity: value })}
              options={[
                { value: '', label: 'Any rarity' },
                ...RARITY_OPTIONS.map((option) => ({
                  value: option.value,
                  label: option.label,
                })),
              ]}
            />
          </FilterField>
          <FilterField label="Collection">
            <Select
              aria-label="Collection filter"
              size="sm"
              value={filters.collection}
              onChange={(value) => onChange({ collection: value })}
              options={[
                { value: '', label: 'Any collection' },
                ...COLLECTION_OPTIONS.map((option) => ({
                  value: option.value,
                  label: option.label,
                })),
              ]}
            />
          </FilterField>
          <FilterField label="Wear / exterior">
            <Select
              aria-label="Wear filter"
              size="sm"
              value={filters.wear}
              onChange={(value) => onChange({ wear: value })}
              options={[
                { value: '', label: 'Any exterior' },
                ...WEAR_OPTIONS.map((option) => ({ value: option.value, label: option.label })),
              ]}
            />
          </FilterField>
          <FilterField label="Edition / quality">
            <Select
              aria-label="Edition filter"
              size="sm"
              value={filters.edition}
              onChange={(value) => onChange({ edition: value })}
              options={[
                { value: '', label: 'Any edition' },
                ...EDITION_OPTIONS.map((option) => ({ value: option.value, label: option.label })),
              ]}
            />
          </FilterField>
          <FloatField
            label="Float min (0–1)"
            micro={filters.floatMinMicro}
            onCommit={(micro) => onChange({ floatMinMicro: micro })}
          />
          <FloatField
            label="Float max (0–1)"
            micro={filters.floatMaxMicro}
            onCommit={(micro) => onChange({ floatMaxMicro: micro })}
          />
          <FilterField label="Status">
            <Select
              aria-label="Status filter"
              size="sm"
              value={filters.status}
              onChange={(value) => onChange({ status: value })}
              options={[
                { value: '', label: 'Any status' },
                { value: 'available', label: 'Available (no locks)' },
                { value: 'locked', label: 'Locked (any platform)' },
                { value: 'listed', label: 'Listed' },
              ]}
            />
          </FilterField>
          <FilterField label="Kind">
            <Select
              aria-label="Kind filter"
              size="sm"
              value={filters.kind}
              onChange={(value) => onChange({ kind: value })}
              options={[
                { value: '', label: 'Stacks & instances' },
                { value: 'instance', label: 'Unique instances' },
                { value: 'stack', label: 'Stacks' },
              ]}
            />
          </FilterField>
          <FilterField label="Source">
            <Select
              aria-label="Source filter"
              size="sm"
              value={filters.source}
              onChange={(value) => onChange({ source: value })}
              options={[
                { value: '', label: 'Any source' },
                ...Object.entries(SOURCE_LABELS).map(([value, label]) => ({ value, label })),
              ]}
            />
          </FilterField>
          <PriceField
            label="Min total value"
            cents={filters.minValueCents}
            onCommit={(cents) => onChange({ minValueCents: cents })}
          />
          <PriceField
            label="Max total value"
            cents={filters.maxValueCents}
            onCommit={(cents) => onChange({ maxValueCents: cents })}
          />
        </div>
        <ToggleRow
          label="Has applied stickers"
          hint="Only unique instances with at least one applied sticker"
          checked={filters.hasStickers}
          onChange={(hasStickers) => onChange({ hasStickers })}
        />
        {activeCount > 0 && (
          <p className="flex items-center gap-1.5 text-micro text-text3">
            <RotateCcw className="size-3" aria-hidden />
            {activeCount} filter{activeCount === 1 ? '' : 's'} active — reset restores defaults
          </p>
        )}
      </div>
    </FilterDrawer>
  )
}
