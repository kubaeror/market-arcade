import { useEffect, useState } from 'react'
import { Bookmark, BookmarkPlus, RotateCcw, SlidersHorizontal, Trash2 } from 'lucide-react'
import type { ReactNode } from 'react'

import type { Category } from '../../api/types'
import {
  COLLECTION_OPTIONS,
  EDITION_OPTIONS,
  RARITY_OPTIONS,
  WEAR_OPTIONS,
} from '../../lib/catalogFacets'
import { cn } from '../../lib/cn'
import type { MarketFilters, SavedView } from '../../lib/filters'
import { DEFAULT_MARKET_FILTERS } from '../../lib/filters'
import { Button } from '../ui/Button'
import { IconButton } from '../ui/IconButton'
import { Modal } from '../ui/Modal'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'

export interface FilterPanelProps {
  filters: MarketFilters
  categories: Category[]
  savedViews: SavedView[]
  activeCount: number
  onChange: (patch: Partial<MarketFilters>) => void
  onReset: () => void
  onApplyView: (view: SavedView) => void
  onSaveView: (name: string) => void
  onDeleteView: (id: string) => void
}

function PriceField({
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
          onChange={(event) => setDraft(event.target.value)}
          onBlur={commit}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              commit()
              event.currentTarget.blur()
            }
          }}
          aria-label={label}
          className="num h-8 w-full rounded-control border border-line bg-bg/70 pr-2 pl-6 text-xs text-text outline-none focus:border-cyan/50"
        />
      </div>
    </label>
  )
}

function ToggleRow({
  checked,
  onChange,
  label,
  hint,
}: {
  checked: boolean
  onChange: (checked: boolean) => void
  label: string
  hint?: string
}) {
  return (
    <label className="flex cursor-pointer items-start gap-2.5 rounded-lg px-1 py-1.5 transition-colors hover:bg-white/[0.03]">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
        className="mt-0.5 size-4 shrink-0 accent-cyan"
      />
      <span className="min-w-0">
        <span className="block text-xs font-medium text-text">{label}</span>
        {hint && <span className="block text-[10px] text-text3">{hint}</span>}
      </span>
    </label>
  )
}

export function FilterPanel({
  filters,
  categories,
  savedViews,
  activeCount,
  onChange,
  onReset,
  onApplyView,
  onSaveView,
  onDeleteView,
}: FilterPanelProps) {
  const [saveOpen, setSaveOpen] = useState(false)
  const [viewName, setViewName] = useState('')
  const sortedCategories = [...categories].sort((a, b) => a.order - b.order)

  const submitSave = () => {
    const name = viewName.trim()
    if (!name) {
      return
    }
    onSaveView(name)
    setViewName('')
    setSaveOpen(false)
  }

  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <h2 className="micro-label flex items-center gap-1.5 text-text2">
          <SlidersHorizontal className="size-3.5 text-cyan" aria-hidden /> Filters
          {activeCount > 0 && (
            <span className="num rounded-full bg-cyan/15 px-1.5 text-[10px] text-cyan">
              {activeCount}
            </span>
          )}
        </h2>
        <button
          type="button"
          onClick={onReset}
          disabled={activeCount === 0 && filters.sort === DEFAULT_MARKET_FILTERS.sort}
          className="inline-flex items-center gap-1 text-[11px] text-text3 transition-colors hover:text-cyan disabled:opacity-40"
        >
          <RotateCcw className="size-3" aria-hidden /> Reset
        </button>
      </div>

      <SearchInput
        value={filters.search}
        onChange={(value) => onChange({ search: value })}
        placeholder="Search skins, cases, collections…"
        inputSize="sm"
      />

      <div className="flex flex-wrap gap-1.5">
        {[
          { label: 'Under $5', cents: '500' },
          { label: 'Under $25', cents: '2500' },
          { label: 'Under $100', cents: '10000' },
        ].map((preset) => (
          <button
            key={preset.cents}
            type="button"
            onClick={() => onChange({ priceMaxCents: preset.cents })}
            className={cn(
              'rounded-full border px-2 py-0.5 text-[10px] transition-colors',
              filters.priceMaxCents === preset.cents
                ? 'border-cyan/40 bg-cyan/10 text-cyan'
                : 'border-line text-text2 hover:border-line-strong hover:text-text',
            )}
          >
            {preset.label}
          </button>
        ))}
      </div>

      <div className="space-y-2.5">
        <FilterSection title="Category">
          <Select
            aria-label="Category"
            size="sm"
            value={filters.category}
            onChange={(value) => onChange({ category: value })}
            placeholder="All categories"
            options={sortedCategories.map((category) => ({
              value: category.id,
              label: category.name,
            }))}
          />
        </FilterSection>

        <FilterSection title="Price range (USD)">
          <div className="grid grid-cols-2 gap-2">
            <PriceField
              label="Min"
              cents={filters.priceMinCents}
              onCommit={(cents) => onChange({ priceMinCents: cents })}
            />
            <PriceField
              label="Max"
              cents={filters.priceMaxCents}
              onCommit={(cents) => onChange({ priceMaxCents: cents })}
            />
          </div>
        </FilterSection>

        <FilterSection title="Rarity">
          <Select
            aria-label="Rarity"
            size="sm"
            value={filters.rarity}
            onChange={(value) => onChange({ rarity: value })}
            placeholder="Any rarity"
            options={RARITY_OPTIONS.map((option) => ({ value: option.value, label: option.label }))}
          />
        </FilterSection>

        <FilterSection title="Collection">
          <Select
            aria-label="Collection"
            size="sm"
            value={filters.collection}
            onChange={(value) => onChange({ collection: value })}
            placeholder="Any collection"
            options={COLLECTION_OPTIONS.map((option) => ({ value: option.value, label: option.label }))}
          />
        </FilterSection>

        <div className="grid grid-cols-2 gap-2">
          <FilterSection title="Wear">
            <Select
              aria-label="Wear"
              size="sm"
              value={filters.wear}
              onChange={(value) => onChange({ wear: value })}
              placeholder="Any"
              options={WEAR_OPTIONS.map((option) => ({ value: option.value, label: option.label }))}
            />
          </FilterSection>
          <FilterSection title="Edition">
            <Select
              aria-label="Edition"
              size="sm"
              value={filters.edition}
              onChange={(value) => onChange({ edition: value })}
              placeholder="Any"
              options={EDITION_OPTIONS.map((option) => ({ value: option.value, label: option.label }))}
            />
          </FilterSection>
        </div>
      </div>

      <div className="-mx-1 space-y-0.5 border-t border-line pt-3">
        <ToggleRow
          checked={filters.onlyDiscounted}
          onChange={(checked) => onChange({ onlyDiscounted: checked })}
          label="Discounted vs Steam"
          hint="Best ask below the simulated reference"
        />
        <ToggleRow
          checked={filters.onlyWithOrders}
          onChange={(checked) => onChange({ onlyWithOrders: checked })}
          label="Live quotes only"
          hint="Best bid or ask currently resting"
        />
      </div>

      <div className="border-t border-line pt-3">
        <div className="mb-2 flex items-center justify-between">
          <h3 className="micro-label flex items-center gap-1.5 text-text2">
            <Bookmark className="size-3 text-gold" aria-hidden /> Saved views
          </h3>
          <button
            type="button"
            onClick={() => setSaveOpen(true)}
            className="inline-flex items-center gap-1 text-[11px] font-medium text-cyan hover:underline"
          >
            <BookmarkPlus className="size-3" aria-hidden /> Save current
          </button>
        </div>
        {savedViews.length === 0 ? (
          <p className="text-[11px] leading-relaxed text-text3">
            Save a filter combination to reopen it in one click. Views are stored locally in this
            browser.
          </p>
        ) : (
          <ul className="space-y-1">
            {savedViews.map((view) => (
              <li key={view.id} className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => onApplyView(view)}
                  className="min-w-0 flex-1 truncate rounded-lg border border-line bg-bg/50 px-2 py-1.5 text-left text-[11px] text-text2 transition-colors hover:border-cyan/40 hover:text-text"
                  title={`Apply saved view: ${view.name}`}
                >
                  {view.name}
                </button>
                <IconButton
                  label={`Delete saved view ${view.name}`}
                  size="sm"
                  tone="ghost"
                  onClick={() => onDeleteView(view.id)}
                >
                  <Trash2 className="size-3.5" />
                </IconButton>
              </li>
            ))}
          </ul>
        )}
      </div>

      <Modal
        open={saveOpen}
        onClose={() => setSaveOpen(false)}
        title="Save current view"
        description="Store this filter combination locally for quick access."
        size="sm"
        footer={
          <>
            <Button variant="ghost" onClick={() => setSaveOpen(false)}>
              Cancel
            </Button>
            <Button variant="primary" disabled={!viewName.trim()} onClick={submitSave}>
              Save view
            </Button>
          </>
        }
      >
        <label className="block">
          <span className="mb-1.5 block text-xs font-medium text-text2">View name</span>
          <input
            data-autofocus
            type="text"
            value={viewName}
            maxLength={40}
            placeholder="e.g. AK redlines under $20"
            onChange={(event) => setViewName(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') {
                submitSave()
              }
            }}
            className="h-10 w-full rounded-control border border-line bg-bg px-3 text-sm text-text outline-none placeholder:text-text3 focus:border-cyan/60"
          />
        </label>
      </Modal>
    </div>
  )
}

function FilterSection({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div>
      <p className="mb-1 text-[10px] tracking-wide text-text3 uppercase">{title}</p>
      {children}
    </div>
  )
}
