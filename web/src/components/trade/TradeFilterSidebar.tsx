import { useEffect, useMemo, useState } from 'react'
import { RotateCcw, SlidersHorizontal } from 'lucide-react'

import type { TradeFacets } from '../../api/types'
import { cn } from '../../lib/cn'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { formatUsd } from '../../lib/format'
import {
  activeTradeFilterCount,
  addRecentTradeSearch,
  DEFAULT_TRADE_FILTERS,
  csvHas,
  toggleCsv,
  readRecentTradeSearches,
  type TradeFilters,
} from '../../lib/tradeFilters'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import {
  CheckRow,
  DiscountField,
  FloatField,
  PriceField,
  ToggleRow,
} from './TradeFilterControls'
import { TradeSavedFilters } from './TradeSavedFilters'

export interface TradeFilterSidebarProps {
  filters: TradeFilters
  facets?: TradeFacets
  profileId: string
  vaultBalanceCents: number
  onChange: (patch: Partial<TradeFilters>) => void
  onReset: () => void
}

export function TradeFilterSidebar({
  filters,
  facets,
  profileId,
  vaultBalanceCents,
  onChange,
  onReset,
}: TradeFilterSidebarProps) {
  const activeCount = activeTradeFilterCount(filters)
  const [searchDraft, setSearchDraft] = useState(filters.search)
  const [recent, setRecent] = useState<string[]>(() => readRecentTradeSearches(profileId))
  const [recentSelection, setRecentSelection] = useState('')

  useResetOnChange(filters.search, () => {
    setSearchDraft(filters.search)
  })
  useResetOnChange(profileId, () => {
    setRecent(readRecentTradeSearches(profileId))
    setRecentSelection('')
  })

  // Debounce free-text search into the URL/API query (~250 ms).
  useEffect(() => {
    if (searchDraft === filters.search) {
      return
    }
    const timer = window.setTimeout(() => {
      onChange({ search: searchDraft, page: 1 })
      if (searchDraft.trim()) {
        setRecent(addRecentTradeSearch(profileId, searchDraft))
      }
    }, 250)
    return () => window.clearTimeout(timer)
  }, [searchDraft, filters.search, onChange, profileId])

  const applyRecent = (value: string) => {
    setRecentSelection(value)
    if (!value) {
      return
    }
    setSearchDraft(value)
    setRecent(addRecentTradeSearch(profileId, value))
    onChange({ search: value, page: 1 })
  }

  const effectiveCategories = useMemo(() => {
    const fromCats = filters.categories ? filters.categories.split(',').filter(Boolean) : []
    if (fromCats.length > 0) {
      return fromCats
    }
    return filters.category ? [filters.category] : []
  }, [filters.category, filters.categories])

  const fitsFunds =
    filters.priceMaxCents !== '' && filters.priceMaxCents === String(vaultBalanceCents)
  const categoryOptions = facets?.categories ?? []
  const wearOptions = facets?.wears ?? []
  const editionOptions = facets?.editions ?? []
  const rarityOptions = facets?.rarities ?? []
  const collectionOptions = facets?.collections ?? []
  const patternOptions = facets?.pattern_tiers ?? []

  return (
    <div className="space-y-4" data-testid="trade-filter-sidebar">
      <div className="flex items-center justify-between gap-2">
        <h2 className="micro-label flex items-center gap-1.5 text-text2">
          <SlidersHorizontal className="size-3.5 text-lavender-dim" aria-hidden /> Filters
          {activeCount > 0 && (
            <span className="num rounded-full bg-purple/25 px-1.5 text-[10px] text-lavender">
              {activeCount}
            </span>
          )}
        </h2>
        <button
          type="button"
          onClick={onReset}
          disabled={activeCount === 0 && filters.sort === DEFAULT_TRADE_FILTERS.sort}
          className="inline-flex items-center gap-1 text-[11px] text-text2 transition-colors hover:text-lavender disabled:opacity-40"
        >
          <RotateCcw className="size-3" aria-hidden /> Reset
        </button>
      </div>

      <TradeSavedFilters filters={filters} profileId={profileId} onChange={onChange} />

      <SearchInput
        value={searchDraft}
        onChange={setSearchDraft}
        placeholder="Search name, SKU, collection…"
        aria-label="Search Trade inventory"
        inputSize="sm"
      />

      {recent.length > 0 && (
        <div className="space-y-1">
          <Select
            aria-label="Recent searches"
            size="sm"
            value={recentSelection}
            onChange={applyRecent}
            placeholder="Recent searches…"
            options={recent.map((term) => ({ value: term, label: term }))}
          />
          {recentSelection && (
            <button
              type="button"
              onClick={() => setRecentSelection('')}
              className="text-[10px] text-text3 hover:text-lavender"
            >
              Clear recent selection
            </button>
          )}
        </div>
      )}

      <section className="space-y-2">
        <h3 className="text-[10px] font-semibold tracking-wide text-text3 uppercase">Price</h3>
        <div className="grid grid-cols-2 gap-2">
          <PriceField
            label="Min price"
            cents={filters.priceMinCents}
            onCommit={(cents) => onChange({ priceMinCents: cents, page: 1 })}
          />
          <PriceField
            label="Max price"
            cents={filters.priceMaxCents}
            onCommit={(cents) => onChange({ priceMaxCents: cents, page: 1 })}
          />
        </div>
        <div className="grid grid-cols-2 gap-2">
          <DiscountField
            label="Min discount vs Steam (%)"
            bps={filters.minDiscountBps}
            onCommit={(bps) => onChange({ minDiscountBps: bps, page: 1 })}
          />
          <div className="flex flex-wrap content-end gap-1.5 pb-0.5">
            {[
              { label: 'Under $5', cents: '500' },
              { label: 'Under $25', cents: '2500' },
              { label: 'Under $100', cents: '10000' },
            ].map((preset) => (
              <button
                key={preset.cents}
                type="button"
                onClick={() => onChange({ priceMaxCents: preset.cents, page: 1 })}
                className={cn(
                  'rounded-full border px-2 py-0.5 text-[10px] transition-colors',
                  filters.priceMaxCents === preset.cents
                    ? 'border-purple/60 bg-purple/20 text-lavender'
                    : 'border-line text-text2 hover:border-line-strong hover:text-text',
                )}
              >
                {preset.label}
              </button>
            ))}
          </div>
        </div>
        <button
          type="button"
          aria-pressed={fitsFunds}
          onClick={() =>
            onChange({
              priceMaxCents: fitsFunds ? '' : String(Math.max(0, vaultBalanceCents)),
              page: 1,
            })
          }
          className={cn(
            'flex w-full items-center justify-between gap-2 rounded-lg border px-2.5 py-1.5 text-left text-[11px] transition-colors',
            fitsFunds
              ? 'border-purple/55 bg-purple/15 text-lavender'
              : 'border-line bg-bg/40 text-text2 hover:border-line-strong hover:text-text',
          )}
        >
          <span>
            <span className="block font-medium">Fit to my funds</span>
            <span className="num block text-[10px] text-text3">
              Max {formatUsd(Math.max(0, vaultBalanceCents))} · Vault balance
            </span>
          </span>
          <span className="text-[10px] font-semibold">{fitsFunds ? 'On' : 'Use'}</span>
        </button>
        <ToggleRow
          checked={filters.onlyBelowSteam}
          onChange={(checked) => onChange({ onlyBelowSteam: checked, page: 1 })}
          label="Only below Steam"
          hint={
            facets
              ? `${facets.below_steam_count} positions below simulated Steam reference`
              : 'Priced below simulated Steam reference'
          }
        />
        <ToggleRow
          checked={filters.favoritesOnly}
          onChange={(checked) => onChange({ favoritesOnly: checked, page: 1 })}
          label="Favorites only"
          hint="Starred SKUs saved on this profile"
        />
      </section>

      {categoryOptions.length > 0 && (
        <fieldset className="space-y-1">
          <legend className="mb-1 text-[10px] font-semibold tracking-wide text-text3 uppercase">
            Type / Category
          </legend>
          <div className="max-h-40 space-y-0.5 overflow-y-auto pr-0.5">
            {categoryOptions.map((category) => (
              <CheckRow
                key={category.id}
                label={category.name}
                count={category.count}
                checked={effectiveCategories.includes(category.id)}
                onChange={(checked) => {
                  const base = effectiveCategories.join(',')
                  onChange({
                    category: '',
                    categories: toggleCsv(base, category.id, checked),
                    page: 1,
                  })
                }}
              />
            ))}
          </div>
        </fieldset>
      )}

      {wearOptions.length > 0 && (
        <fieldset className="space-y-1">
          <legend className="mb-1 text-[10px] font-semibold tracking-wide text-text3 uppercase">
            Exterior
          </legend>
          <div className="grid grid-cols-2 gap-x-2 gap-y-0.5">
            {wearOptions.map((wear) => (
              <CheckRow
                key={wear.id}
                label={`${wear.id.toUpperCase()} · ${wear.name}`}
                count={wear.count}
                checked={csvHas(filters.wear, wear.id)}
                onChange={(checked) =>
                  onChange({ wear: toggleCsv(filters.wear, wear.id, checked), page: 1 })
                }
              />
            ))}
          </div>
        </fieldset>
      )}

      <section className="space-y-1.5">
        <h3 className="text-[10px] font-semibold tracking-wide text-text3 uppercase">Trade lock</h3>
        <div className="grid grid-cols-2 gap-1.5">
          {(
            [
              { value: 'any', label: 'Any' },
              { value: 'instant', label: 'Instant only' },
              { value: 'locked', label: 'Locked' },
              { value: 'ending_soon', label: 'Ending soon' },
            ] as const
          ).map((option) => (
            <button
              key={option.value}
              type="button"
              aria-pressed={filters.lock === option.value}
              onClick={() =>
                onChange({
                  lock: option.value,
                  endingWithinMs:
                    option.value === 'ending_soon' ? filters.endingWithinMs : '',
                  page: 1,
                })
              }
              className={cn(
                'h-7 rounded-md border text-[11px] transition-colors',
                filters.lock === option.value
                  ? 'border-purple/60 bg-purple/20 text-lavender'
                  : 'border-line bg-bg/40 text-text2 hover:border-line-strong hover:text-text',
              )}
            >
              {option.label}
            </button>
          ))}
        </div>
        {filters.lock === 'ending_soon' && (
          <label className="block">
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
              Ending window
            </span>
            <Select
              aria-label="Ending soon window"
              size="sm"
              value={filters.endingWithinMs || '86400000'}
              onChange={(value) =>
                onChange({
                  endingWithinMs: value === '86400000' ? '' : value,
                  page: 1,
                })
              }
              options={[
                { value: '21600000', label: 'Within 6 hours' },
                { value: '86400000', label: 'Within 24 hours' },
                { value: '259200000', label: 'Within 72 hours' },
              ]}
            />
          </label>
        )}
      </section>

      {editionOptions.length > 0 && (
        <fieldset className="space-y-1">
          <legend className="mb-1 text-[10px] font-semibold tracking-wide text-text3 uppercase">
            Edition
          </legend>
          <div className="space-y-0.5">
            {editionOptions.map((edition) => (
              <CheckRow
                key={edition.id}
                label={edition.name}
                count={edition.count}
                checked={csvHas(filters.edition, edition.id)}
                onChange={(checked) =>
                  onChange({ edition: toggleCsv(filters.edition, edition.id, checked), page: 1 })
                }
              />
            ))}
          </div>
        </fieldset>
      )}

      <section className="space-y-1.5">
        <h3 className="text-[10px] font-semibold tracking-wide text-text3 uppercase">Stickers</h3>
        <ToggleRow
          checked={filters.hasStickers}
          onChange={(checked) => onChange({ hasStickers: checked, page: 1 })}
          label="With stickers"
        />
        <label className="block">
          <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
            Min stickers
          </span>
          <Select
            aria-label="Minimum applied stickers"
            size="sm"
            value={filters.minStickers}
            onChange={(value) => onChange({ minStickers: value, page: 1 })}
            options={[
              { value: '', label: 'Any' },
              { value: '1', label: '1+' },
              { value: '2', label: '2+' },
              { value: '3', label: '3+' },
              { value: '4', label: '4+' },
            ]}
          />
        </label>
      </section>

      <section className="grid grid-cols-2 gap-2">
        <FloatField
          label="Float min"
          micro={filters.floatMinMicro}
          onCommit={(micro) => onChange({ floatMinMicro: micro, page: 1 })}
        />
        <FloatField
          label="Float max"
          micro={filters.floatMaxMicro}
          onCommit={(micro) => onChange({ floatMaxMicro: micro, page: 1 })}
        />
      </section>

      {rarityOptions.length > 0 && (
        <label className="block">
          <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
            Rarity / Quality
          </span>
          <Select
            aria-label="Rarity"
            size="sm"
            value={filters.rarity}
            onChange={(value) => onChange({ rarity: value, page: 1 })}
            placeholder="Any rarity"
            options={rarityOptions.map((rarity) => ({
              value: rarity.id,
              label: `${rarity.name} (${rarity.count})`,
            }))}
          />
        </label>
      )}

      {collectionOptions.length > 0 && (
        <label className="block">
          <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
            Collection
          </span>
          <Select
            aria-label="Collection"
            size="sm"
            value={filters.collection}
            onChange={(value) => onChange({ collection: value, page: 1 })}
            placeholder="Any collection"
            options={collectionOptions.map((collection) => ({
              value: collection.id,
              label: `${collection.name} (${collection.count})`,
            }))}
          />
        </label>
      )}

      {patternOptions.length > 0 && (
        <label className="block">
          <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
            Pattern / Phase
          </span>
          <Select
            aria-label="Pattern tier"
            size="sm"
            value={filters.patternTier}
            onChange={(value) => onChange({ patternTier: value, page: 1 })}
            placeholder="Any pattern"
            options={patternOptions.map((pattern) => ({
              value: pattern.id,
              label: `${pattern.name} (${pattern.count})`,
            }))}
          />
        </label>
      )}
    </div>
  )
}
