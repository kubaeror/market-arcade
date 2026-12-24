import { useState } from 'react'
import { Bookmark, BookmarkPlus, RotateCcw, SlidersHorizontal, Trash2 } from 'lucide-react'

import type { Category, MarketFacetsResponse } from '../../api/types'
import { facetVocabularyFromApi } from '../../lib/catalogFacets'
import { cn } from '../../lib/cn'
import type { MarketFilters, SavedView } from '../../lib/filters'
import { DEFAULT_MARKET_FILTERS } from '../../lib/filters'
import { Button } from '../ui/Button'
import {
  FacetCheckboxGroup,
  FilterField,
  FilterSection,
  FloatField,
  PriceField,
  ToggleRow,
  type FacetOption,
} from '../ui/Filters'
import { IconButton } from '../ui/IconButton'
import { Modal } from '../ui/Modal'
import { SearchInput } from '../ui/SearchInput'
import { SectionHeading } from '../ui/SectionHeading'
import { Select } from '../ui/Select'
import { SearchableSelect } from './SearchableSelect'

export interface FilterPanelProps {
  filters: MarketFilters
  categories: Category[]
  facets?: MarketFacetsResponse
  savedViews: SavedView[]
  activeCount: number
  onChange: (patch: Partial<MarketFilters>) => void
  onReset: () => void
  onApplyView: (view: SavedView) => void
  onSaveView: (name: string) => void
  onDeleteView: (id: string) => void
}

function facetOptions(
  rows: Array<{ id: string; name: string; count?: number; color?: string }> | undefined,
  fallback: FacetOption[],
): FacetOption[] {
  if (rows && rows.length > 0) {
    return rows.map((row) => ({
      value: row.id,
      label: row.name,
      count: row.count,
      color: row.color,
    }))
  }
  return fallback
}

export function FilterPanel({
  filters,
  categories,
  facets,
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
  const vocab = facetVocabularyFromApi(facets)
  const sortedCategories = [...categories].sort((a, b) => a.order - b.order)

  const categoryOptions: FacetOption[] =
    facets?.categories && facets.categories.length > 0
      ? [...facets.categories]
          .sort((a, b) => a.order - b.order)
          .map((category) => ({
            value: category.id,
            label: category.name,
            count: category.count,
          }))
      : sortedCategories.map((category) => ({ value: category.id, label: category.name }))

  const wearOptions = facetOptions(facets?.wears, vocab.wears)
  const editionOptions = facetOptions(facets?.editions, vocab.editions)
  const rarityOptions = facetOptions(facets?.rarities, vocab.rarities)
  const collectionOptions = facetOptions(facets?.collections, vocab.collections)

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
    <div className="space-y-3.5">
      <SectionHeading
        title="Filters"
        size="sm"
        icon={<SlidersHorizontal className="size-4" />}
        count={activeCount}
        action={
          <button
            type="button"
            onClick={onReset}
            disabled={activeCount === 0 && filters.sort === DEFAULT_MARKET_FILTERS.sort}
            className="inline-flex items-center gap-1 text-micro text-text3 transition-colors hover:text-lavender disabled:opacity-40"
          >
            <RotateCcw className="size-3" aria-hidden /> Reset
          </button>
        }
      />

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
              'rounded-full border px-2 py-0.5 text-micro transition-colors',
              filters.priceMaxCents === preset.cents ? 'chip-active' : 'chip-idle',
            )}
          >
            {preset.label}
          </button>
        ))}
      </div>

      <div className="space-y-1 border-t border-line pt-2">
        <FilterSection title="Price" defaultOpen>
          <div className="grid grid-cols-2 gap-2">
            <PriceField
              label="Min price"
              cents={filters.priceMinCents}
              onCommit={(cents) => onChange({ priceMinCents: cents })}
            />
            <PriceField
              label="Max price"
              cents={filters.priceMaxCents}
              onCommit={(cents) => onChange({ priceMaxCents: cents })}
            />
          </div>
        </FilterSection>

        <FilterSection title="Category / weapon" defaultOpen>
          <div className="space-y-2">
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
            <FacetCheckboxGroup
              ariaLabel="Categories"
              options={categoryOptions}
              selected={(value) => filters.category === value}
              onToggle={(value, checked) => onChange({ category: checked ? value : '' })}
              maxHeightClass="max-h-40"
              emptyLabel="No categories reported"
            />
          </div>
        </FilterSection>

        <FilterSection title="Wear / exterior">
          <FacetCheckboxGroup
            ariaLabel="Wear"
            options={wearOptions}
            selected={(value) => filters.wear === value}
            onToggle={(value, checked) => onChange({ wear: checked ? value : '' })}
          />
        </FilterSection>

        <FilterSection title="Edition">
          <FacetCheckboxGroup
            ariaLabel="Edition"
            options={editionOptions}
            selected={(value) => filters.edition === value}
            onToggle={(value, checked) => onChange({ edition: checked ? value : '' })}
          />
        </FilterSection>

        <FilterSection title="Float range">
          <div className="grid grid-cols-2 gap-2">
            <FloatField
              label="Float min"
              micro={filters.floatMinMicro}
              onCommit={(micro) => onChange({ floatMinMicro: micro })}
            />
            <FloatField
              label="Float max"
              micro={filters.floatMaxMicro}
              onCommit={(micro) => onChange({ floatMaxMicro: micro })}
            />
          </div>
        </FilterSection>

        <FilterSection title="Rarity">
          <FacetCheckboxGroup
            ariaLabel="Rarity"
            options={rarityOptions}
            selected={(value) => filters.rarity === value}
            onToggle={(value, checked) => onChange({ rarity: checked ? value : '' })}
            maxHeightClass="max-h-48"
          />
        </FilterSection>

        <FilterSection title="Collection">
          <FacetCheckboxGroup
            ariaLabel="Collection"
            options={collectionOptions}
            selected={(value) => filters.collection === value}
            onToggle={(value, checked) => onChange({ collection: checked ? value : '' })}
            maxHeightClass="max-h-48"
          />
        </FilterSection>

        <FilterSection
          title="Sticker taxonomy"
          defaultOpen={
            filters.category === 'stickers' ||
            Boolean(
              filters.stickerType ||
                filters.stickerEffect ||
                filters.tournament ||
                filters.team,
            )
          }
        >
          <div className="space-y-2">
            <FilterField label="Sticker type">
              <SearchableSelect
                label="Sticker type"
                testId="filter-sticker-type"
                value={filters.stickerType}
                onChange={(value) => onChange({ stickerType: value })}
                placeholder="All sticker types"
                options={vocab.stickerTypes}
              />
            </FilterField>
            <FilterField label="Effect">
              <SearchableSelect
                label="Sticker effect"
                testId="filter-sticker-effect"
                value={filters.stickerEffect}
                onChange={(value) => onChange({ stickerEffect: value })}
                placeholder="All sticker effects"
                options={vocab.stickerEffects}
              />
            </FilterField>
            <FilterField label="Tournament">
              <SearchableSelect
                label="Tournament"
                testId="filter-tournament"
                value={filters.tournament}
                onChange={(value) => onChange({ tournament: value })}
                placeholder="All tournaments"
                options={vocab.tournaments}
              />
            </FilterField>
            <FilterField label="Team">
              <SearchableSelect
                label="Team"
                testId="filter-team"
                value={filters.team}
                onChange={(value) => onChange({ team: value })}
                placeholder="All teams"
                options={vocab.teams}
              />
            </FilterField>
          </div>
        </FilterSection>

        <FilterSection title="Delivery & discount" defaultOpen>
          <div className="-mx-1 space-y-0.5">
            <ToggleRow
              checked={filters.onlyDiscounted}
              onChange={(checked) => onChange({ onlyDiscounted: checked })}
              label="Only with discount"
              hint="Best ask below the simulated Steam reference"
            />
            <ToggleRow
              checked={filters.onlyWithOrders}
              onChange={(checked) => onChange({ onlyWithOrders: checked })}
              label="Instant delivery (live quotes)"
              hint="Best bid or ask currently resting"
            />
            <ToggleRow
              checked={filters.onlyListed}
              onChange={(checked) => onChange({ onlyListed: checked })}
              label="Buy now only (listed)"
              hint="Only SKUs with a live ask you can buy immediately"
            />
          </div>
        </FilterSection>
      </div>

      <div className="border-t border-line pt-3">
        <div className="mb-2 flex items-center justify-between">
          <h3 className="flex items-center gap-1.5 text-micro font-semibold tracking-wide text-text2 uppercase">
            <Bookmark className="size-3 text-lavender-dim" aria-hidden /> Saved filters
          </h3>
          <button
            type="button"
            onClick={() => setSaveOpen(true)}
            className="inline-flex items-center gap-1 text-micro font-medium text-lavender-dim hover:underline"
          >
            <BookmarkPlus className="size-3" aria-hidden /> Save filter
          </button>
        </div>
        {savedViews.length === 0 ? (
          <p className="text-micro leading-relaxed text-text3">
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
                  className="min-w-0 flex-1 truncate rounded-control border border-line bg-canvas/50 px-2 py-1.5 text-left text-micro text-text2 transition-colors hover:border-purple/45 hover:text-text"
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
        mobileFullscreen={false}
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
            className="h-10 w-full rounded-control border border-line bg-canvas px-3 text-sm text-text outline-none placeholder:text-text3 focus:border-purple/60"
          />
        </label>
      </Modal>
    </div>
  )
}
