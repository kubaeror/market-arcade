import { useEffect, useMemo, useState } from 'react'
import { RotateCcw, SlidersHorizontal } from 'lucide-react'

import type { TradeFacets } from '../../api/types'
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
import { Button } from '../ui/Button'
import {
  DiscountField,
  FacetCheckbox,
  FacetCheckboxGroup,
  FilterControls,
  FilterField,
  FilterSection,
  FloatField,
  PriceField,
  ToggleRow,
  type FacetOption,
} from '../ui/Filters'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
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
  const [searchSync, setSearchSync] = useState({
    observed: filters.search,
    committed: filters.search,
  })

  // Sync external URL changes (reset/preset/recent) into the draft, but never
  // let a delayed echo of our own debounced commit overwrite a newer local edit.
  if (searchSync.observed !== filters.search) {
    const isOwnEcho = filters.search === searchSync.committed
    setSearchSync({
      observed: filters.search,
      committed: isOwnEcho ? searchSync.committed : filters.search,
    })
    if (!isOwnEcho && searchDraft !== filters.search) {
      setSearchDraft(filters.search)
    }
  }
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
      setSearchSync((current) => ({ ...current, committed: searchDraft }))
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
    setSearchSync((current) => ({ ...current, committed: value }))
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
  const categoryOptions: FacetOption[] = (facets?.categories ?? []).map((category) => ({
    value: category.id,
    label: category.name,
    count: category.count,
  }))
  const wearOptions: FacetOption[] = (facets?.wears ?? []).map((wear) => ({
    value: wear.id,
    label: `${wear.id.toUpperCase()} · ${wear.name}`,
    count: wear.count,
  }))
  const editionOptions: FacetOption[] = (facets?.editions ?? []).map((edition) => ({
    value: edition.id,
    label: edition.name,
    count: edition.count,
  }))
  const rarityOptions = facets?.rarities ?? []
  const collectionOptions = facets?.collections ?? []
  const patternOptions = facets?.pattern_tiers ?? []

  return (
    <div className="space-y-3" data-testid="trade-filter-sidebar">
      <div className="flex items-center justify-between gap-2">
        <h2 className="micro-label flex items-center gap-1.5 text-text2">
          <SlidersHorizontal className="size-3.5 text-lavender-dim" aria-hidden /> Filters
          {activeCount > 0 && (
            <span className="num rounded-full bg-purple/25 px-1.5 text-micro text-lavender">
              {activeCount}
            </span>
          )}
        </h2>
        <Button
          variant="ghost"
          size="xs"
          onClick={onReset}
          disabled={activeCount === 0 && filters.sort === DEFAULT_TRADE_FILTERS.sort}
          leftIcon={<RotateCcw className="size-3" aria-hidden />}
        >
          Reset
        </Button>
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
            <Button
              variant="ghost"
              size="xs"
              onClick={() => setRecentSelection('')}
              className="text-micro"
            >
              Clear recent selection
            </Button>
          )}
        </div>
      )}

      <FilterSection title="Price" defaultOpen>
        <FilterControls>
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
                <Button
                  key={preset.cents}
                  size="xs"
                  variant={filters.priceMaxCents === preset.cents ? 'active' : 'secondary'}
                  className="rounded-full"
                  onClick={() => onChange({ priceMaxCents: preset.cents, page: 1 })}
                >
                  {preset.label}
                </Button>
              ))}
            </div>
          </div>
          <Button
            variant={fitsFunds ? 'active' : 'secondary'}
            size="md"
            fullWidth
            aria-pressed={fitsFunds}
            onClick={() =>
              onChange({
                priceMaxCents: fitsFunds ? '' : String(Math.max(0, vaultBalanceCents)),
                page: 1,
              })
            }
            className="h-auto justify-between px-2.5 py-1.5 text-left"
          >
            <span className="min-w-0">
              <span className="block text-xs font-medium">Fit to my funds</span>
              <span className="num block text-micro font-normal opacity-80">
                Max {formatUsd(Math.max(0, vaultBalanceCents))} · Vault balance
              </span>
            </span>
            <span className="text-micro font-semibold">{fitsFunds ? 'On' : 'Use'}</span>
          </Button>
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
        </FilterControls>
      </FilterSection>

      {categoryOptions.length > 0 && (
        <FilterSection title="Type / Category" defaultOpen>
          <FacetCheckboxGroup
            ariaLabel="Categories"
            options={categoryOptions}
            selected={(value) => effectiveCategories.includes(value)}
            onToggle={(value, checked) => {
              const base = effectiveCategories.join(',')
              onChange({
                category: '',
                categories: toggleCsv(base, value, checked),
                page: 1,
              })
            }}
            maxHeightClass="max-h-40"
          />
        </FilterSection>
      )}

      {wearOptions.length > 0 && (
        <FilterSection title="Exterior" defaultOpen>
          <div className="grid grid-cols-2 gap-x-2 gap-y-0.5">
            {wearOptions.map((wear) => (
              <FacetCheckbox
                key={wear.value}
                label={wear.label}
                count={wear.count}
                checked={csvHas(filters.wear, wear.value)}
                onChange={(checked) =>
                  onChange({ wear: toggleCsv(filters.wear, wear.value, checked), page: 1 })
                }
              />
            ))}
          </div>
        </FilterSection>
      )}

      <FilterSection title="Vault/Trade lock" defaultOpen>
        <div className="grid grid-cols-2 gap-1.5">
          {(
            [
              { value: 'any', label: 'Any' },
              { value: 'instant', label: 'Instant only' },
              { value: 'locked', label: 'Locked on Vault/Trade' },
              { value: 'ending_soon', label: 'Ending soon' },
            ] as const
          ).map((option) => (
            <Button
              key={option.value}
              size="xs"
              variant={filters.lock === option.value ? 'active' : 'secondary'}
              aria-pressed={filters.lock === option.value}
              onClick={() =>
                onChange({
                  lock: option.value,
                  endingWithinMs:
                    option.value === 'ending_soon' ? filters.endingWithinMs : '',
                  page: 1,
                })
              }
            >
              {option.label}
            </Button>
          ))}
        </div>
        {filters.lock === 'ending_soon' && (
          <div className="mt-1.5">
            <FilterField label="Ending window">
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
            </FilterField>
          </div>
        )}
      </FilterSection>

      {editionOptions.length > 0 && (
        <FilterSection title="Edition" defaultOpen>
          <FacetCheckboxGroup
            ariaLabel="Editions"
            options={editionOptions}
            selected={(value) => csvHas(filters.edition, value)}
            onToggle={(value, checked) =>
              onChange({ edition: toggleCsv(filters.edition, value, checked), page: 1 })
            }
            maxHeightClass="max-h-32"
          />
        </FilterSection>
      )}

      <FilterSection title="Stickers">
        <FilterControls>
          <ToggleRow
            checked={filters.hasStickers}
            onChange={(checked) => onChange({ hasStickers: checked, page: 1 })}
            label="With stickers"
          />
          <FilterField label="Min stickers">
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
          </FilterField>
        </FilterControls>
      </FilterSection>

      <FilterSection title="Float" defaultOpen>
        <div className="grid grid-cols-2 gap-2">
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
        </div>
      </FilterSection>

      {rarityOptions.length > 0 && (
        <FilterField label="Rarity / Quality">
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
        </FilterField>
      )}

      {collectionOptions.length > 0 && (
        <FilterField label="Collection">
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
        </FilterField>
      )}

      {patternOptions.length > 0 && (
        <FilterField label="Pattern / Phase">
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
        </FilterField>
      )}
    </div>
  )
}
