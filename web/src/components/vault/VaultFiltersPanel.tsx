import { useState } from 'react'
import { RotateCcw, SlidersHorizontal } from 'lucide-react'

import type { Category, MarketFacetsResponse } from '../../api/types'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { facetVocabularyFromApi } from '../../lib/catalogFacets'
import { Select } from '../ui/Select'
import { SearchInput } from '../ui/SearchInput'
import {
  activeVaultFilterCount,
  DEFAULT_VAULT_FILTERS,
  VAULT_DISCOUNT_OPTIONS,
  type VaultFilters,
} from '../../lib/vaultFilters'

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
  useResetOnChange(cents, () => {
    setDraft(cents ? (Number(cents) / 100).toFixed(2) : '')
  })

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
          className="num h-8 w-full rounded-control border border-line bg-bg/70 pr-2 pl-6 text-xs text-text outline-none focus:border-purple/60"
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
        className="mt-0.5 size-4 shrink-0 accent-purple"
      />
      <span className="min-w-0">
        <span className="block text-xs font-medium text-text">{label}</span>
        {hint && <span className="block text-[10px] text-text3">{hint}</span>}
      </span>
    </label>
  )
}

export function VaultFiltersPanel({
  filters,
  categories,
  facets,
  onChange,
  onReset,
}: {
  filters: VaultFilters
  categories: Category[]
  facets?: MarketFacetsResponse
  onChange: (patch: Partial<VaultFilters>) => void
  onReset: () => void
}) {
  const activeCount = activeVaultFilterCount(filters)
  const vocab = facetVocabularyFromApi(facets)
  const sortedCategories = [...categories].sort((a, b) => a.order - b.order)
  return (
    <div className="space-y-4">
      <div className="flex items-center justify-between">
        <h2 className="micro-label flex items-center gap-1.5 text-text2">
          <SlidersHorizontal className="size-3.5 text-lavender-dim" aria-hidden /> Filters
          {activeCount > 0 && (
            <span className="num rounded-full bg-purple/20 px-1.5 text-[10px] text-lavender-dim">
              {activeCount}
            </span>
          )}
        </h2>
        <button
          type="button"
          onClick={onReset}
          disabled={activeCount === 0 && filters.sort === DEFAULT_VAULT_FILTERS.sort}
          className="inline-flex items-center gap-1 text-[11px] text-text3 transition-colors hover:text-lavender-dim disabled:opacity-40"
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
            className={`rounded-full border px-2 py-0.5 text-[10px] transition-colors ${
              filters.priceMaxCents === preset.cents
                ? 'border-purple/55 bg-purple/15 text-lavender'
                : 'border-line text-text2 hover:border-line-strong hover:text-text'
            }`}
          >
            {preset.label}
          </button>
        ))}
      </div>

      <div className="space-y-2.5">
        <div>
          <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Category</span>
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
        </div>

        <div>
          <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
            Price range (USD)
          </span>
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
        </div>

        <div>
          <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Rarity</span>
          <Select
            aria-label="Rarity"
            size="sm"
            value={filters.rarity}
            onChange={(value) => onChange({ rarity: value })}
            placeholder="Any rarity"
            options={vocab.rarities.map((option) => ({ value: option.value, label: option.label }))}
          />
        </div>

        <div>
          <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Collection</span>
          <Select
            aria-label="Collection"
            size="sm"
            value={filters.collection}
            onChange={(value) => onChange({ collection: value })}
            placeholder="Any collection"
            options={vocab.collections.map((option) => ({
              value: option.value,
              label: option.label,
            }))}
          />
        </div>

        <div className="grid grid-cols-2 gap-2">
          <label className="block">
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Wear</span>
            <Select
              aria-label="Wear"
              size="sm"
              value={filters.wear}
              onChange={(value) => onChange({ wear: value })}
              placeholder="Any"
              options={vocab.wears.map((option) => ({ value: option.value, label: option.label }))}
            />
          </label>
          <label className="block">
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Edition</span>
            <Select
              aria-label="Edition"
              size="sm"
              value={filters.edition}
              onChange={(value) => onChange({ edition: value })}
              placeholder="Any"
              options={vocab.editions.map((option) => ({
                value: option.value,
                label: option.label,
              }))}
            />
          </label>
        </div>

        <div className="grid grid-cols-2 gap-2">
          <label className="block">
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Discount</span>
            <Select
              aria-label="Minimum discount vs Steam reference"
              size="sm"
              value={filters.minDiscountBps}
              onChange={(value) => onChange({ minDiscountBps: value })}
              options={VAULT_DISCOUNT_OPTIONS}
            />
          </label>
          <label className="block">
            <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">
              Intake state
            </span>
            <Select
              aria-label="Intake state"
              size="sm"
              value={filters.intakeState}
              onChange={(value) => onChange({ intakeState: value })}
              options={[
                { value: '', label: 'Any intake' },
                { value: 'open', label: 'Open' },
                { value: 'limited', label: 'Limited' },
                { value: 'full', label: 'Full' },
                { value: 'reopening', label: 'Reopening' },
              ]}
            />
          </label>
        </div>
      </div>

      <div className="-mx-1 space-y-0.5 border-t border-line pt-3">
        <ToggleRow
          checked={filters.onlySale}
          onChange={(checked) => onChange({ onlySale: checked })}
          label="On sale"
          hint="SKUs with an active Vault promo right now"
        />
        <ToggleRow
          checked={filters.belowSteam}
          onChange={(checked) => onChange({ belowSteam: checked })}
          label="Below Steam"
          hint="Only SKUs priced below their simulated Steam reference"
        />
        <ToggleRow
          checked={filters.inStock}
          onChange={(checked) => onChange({ inStock: checked })}
          label="In stock"
          hint="Hide sold-out SKUs"
        />
      </div>
    </div>
  )
}
