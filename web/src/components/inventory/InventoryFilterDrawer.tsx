import { useEffect, useState } from 'react'
import { RotateCcw, SlidersHorizontal } from 'lucide-react'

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
import { Button } from '../ui/Button'
import { Drawer } from '../ui/Drawer'
import { Select } from '../ui/Select'

function MoneyField({
  label,
  cents,
  onCommit,
}: {
  label: string
  cents: string
  onCommit: (cents: string) => void
}) {
  const [draft, setDraft] = useState(cents ? (Number(cents) / 100).toFixed(2) : '')
  useEffect(() => {
    setDraft(cents ? (Number(cents) / 100).toFixed(2) : '')
  }, [cents])
  const commit = () => {
    const trimmed = draft.trim().replace(/[$,\s]/g, '')
    if (trimmed === '') {
      onCommit('')
      return
    }
    const value = Number(trimmed)
    if (Number.isFinite(value) && value >= 0) {
      onCommit(String(Math.round(value * 100)))
    } else {
      setDraft(cents ? (Number(cents) / 100).toFixed(2) : '')
    }
  }
  return (
    <label className="block">
      <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">{label}</span>
      <div className="relative">
        <span className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-xs text-text3">
          $
        </span>
        <input
          type="text"
          inputMode="decimal"
          value={draft}
          placeholder="0.00"
          aria-label={label}
          onChange={(event) => setDraft(event.target.value)}
          onBlur={commit}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              commit()
              event.currentTarget.blur()
            }
          }}
          className="num h-8 w-full rounded-control border border-line bg-bg/70 pr-2 pl-6 text-xs text-text outline-none focus:border-lavender/50"
        />
      </div>
    </label>
  )
}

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
    <Drawer
      open={open}
      onClose={onClose}
      side="bottom"
      title={
        <span className="flex items-center gap-2">
          <SlidersHorizontal className="size-4 text-lavender" aria-hidden /> Inventory filters
        </span>
      }
      subtitle="Server-side filters combine with smart chips and your locker selection"
      bodyClassName="pb-2"
      footer={
        <div className="flex gap-2">
          <Button
            variant="secondary"
            fullWidth
            onClick={resetFilters}
            leftIcon={<RotateCcw className="size-4" />}
          >
            Reset filters
          </Button>
          <Button variant="primary" fullWidth onClick={onClose}>
            Show results
          </Button>
        </div>
      }
    >
      <div className="space-y-4">
        <div className="grid gap-3 sm:grid-cols-2">
          <div>
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
              Category
            </span>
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
          </div>
          <div>
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Rarity</span>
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
          </div>
          <div>
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
              Collection
            </span>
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
          </div>
          <div>
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
              Wear / exterior
            </span>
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
          </div>
          <div>
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
              Edition / quality
            </span>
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
          </div>
          <div>
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
              Float min (0–1)
            </span>
            <input
              type="text"
              inputMode="decimal"
              aria-label="Float min"
              value={filters.floatMinMicro ? (Number(filters.floatMinMicro) / 1_000_000).toString() : ''}
              placeholder="0.0000"
              onChange={(event) => {
                const parsed = Number.parseFloat(event.target.value)
                onChange({
                  floatMinMicro:
                    event.target.value.trim() === ''
                      ? ''
                      : Number.isFinite(parsed) && parsed >= 0
                        ? String(Math.round(parsed * 1_000_000))
                        : filters.floatMinMicro,
                })
              }}
              className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-lavender/50"
            />
          </div>
          <div>
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
              Float max (0–1)
            </span>
            <input
              type="text"
              inputMode="decimal"
              aria-label="Float max"
              value={filters.floatMaxMicro ? (Number(filters.floatMaxMicro) / 1_000_000).toString() : ''}
              placeholder="1.0000"
              onChange={(event) => {
                const parsed = Number.parseFloat(event.target.value)
                onChange({
                  floatMaxMicro:
                    event.target.value.trim() === ''
                      ? ''
                      : Number.isFinite(parsed) && parsed >= 0
                        ? String(Math.round(parsed * 1_000_000))
                        : filters.floatMaxMicro,
                })
              }}
              className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-lavender/50"
            />
          </div>
          <div>
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Status</span>
            <Select
              aria-label="Status filter"
              size="sm"
              value={filters.status}
              onChange={(value) => onChange({ status: value })}
              options={[
                { value: '', label: 'Any status' },
                { value: 'available', label: 'Available' },
                { value: 'locked', label: 'Locked' },
                { value: 'listed', label: 'Listed' },
              ]}
            />
          </div>
          <div>
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Kind</span>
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
          </div>
          <div>
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Source</span>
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
          </div>
          <MoneyField
            label="Min total value"
            cents={filters.minValueCents}
            onCommit={(cents) => onChange({ minValueCents: cents })}
          />
          <MoneyField
            label="Max total value"
            cents={filters.maxValueCents}
            onCommit={(cents) => onChange({ maxValueCents: cents })}
          />
        </div>
        <label className="flex cursor-pointer items-start gap-2.5 rounded-lg px-1 py-1.5 hover:bg-white/[0.03]">
          <input
            type="checkbox"
            checked={filters.hasStickers}
            onChange={(event) => onChange({ hasStickers: event.target.checked })}
            className="mt-0.5 size-4 accent-lavender"
          />
          <span>
            <span className="block text-xs font-medium text-text">Has applied stickers</span>
            <span className="block text-[10px] text-text3">
              Only unique instances with at least one applied sticker
            </span>
          </span>
        </label>
        {activeCount > 0 && (
          <p className="text-[11px] text-text3">
            {activeCount} filter{activeCount === 1 ? '' : 's'} active (including smart chips and locker selection)
          </p>
        )}
      </div>
    </Drawer>
  )
}
