import { useEffect, useMemo, useState } from 'react'
import { Bookmark, RotateCcw, SlidersHorizontal } from 'lucide-react'

import type { TradeFacets } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import {
  activeTradeFilterCount,
  DEFAULT_SAVED_TRADE_FILTERS,
  DEFAULT_TRADE_FILTERS,
  floatInputToMicro,
  microToFloatInput,
  readSavedTradeFilters,
  writeSavedTradeFilters,
  type SavedTradeFilter,
  type TradeFilters,
} from '../../lib/tradeFilters'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'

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
    <label className="block min-w-0">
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

function FloatField({
  label,
  micro,
  onCommit,
}: {
  label: string
  micro: string
  onCommit: (micro: string) => void
}) {
  const [draft, setDraft] = useState(microToFloatInput(micro))
  useEffect(() => {
    setDraft(microToFloatInput(micro))
  }, [micro])

  const commit = () => {
    if (draft.trim() === '') {
      onCommit('')
      return
    }
    const parsed = floatInputToMicro(draft)
    if (parsed == null) {
      setDraft(microToFloatInput(micro))
      return
    }
    onCommit(String(parsed))
  }

  return (
    <label className="block min-w-0">
      <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">{label}</span>
      <input
        type="text"
        inputMode="decimal"
        value={draft}
        placeholder="0.0000"
        onChange={(event) => setDraft(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === 'Enter') {
            commit()
            event.currentTarget.blur()
          }
        }}
        aria-label={label}
        className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-purple/60"
      />
    </label>
  )
}

function CheckRow({
  checked,
  onChange,
  label,
  count,
}: {
  checked: boolean
  onChange: (checked: boolean) => void
  label: string
  count?: number
}) {
  return (
    <label className="flex cursor-pointer items-center gap-2 rounded-md px-1 py-1 text-xs transition-colors hover:bg-white/[0.03]">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
        className="size-3.5 shrink-0 accent-purple"
      />
      <span className="min-w-0 flex-1 truncate text-text2">{label}</span>
      {count != null && <span className="num text-[10px] text-text3">{count}</span>}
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
    <label className="flex cursor-pointer items-start gap-2 rounded-md px-1 py-1 transition-colors hover:bg-white/[0.03]">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
        className="mt-0.5 size-3.5 shrink-0 accent-purple"
      />
      <span className="min-w-0">
        <span className="block text-xs font-medium text-text">{label}</span>
        {hint && <span className="block text-[10px] text-text3">{hint}</span>}
      </span>
    </label>
  )
}

function toggleCsv(raw: string, id: string, checked: boolean): string {
  const current = raw ? raw.split(',').filter(Boolean) : []
  const next = checked
    ? current.includes(id)
      ? current
      : [...current, id]
    : current.filter((value) => value !== id)
  return next.join(',')
}

function csvHas(raw: string, id: string): boolean {
  return raw.split(',').includes(id)
}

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
  const [saved, setSaved] = useState<SavedTradeFilter[]>(() => readSavedTradeFilters(profileId))
  const [selectedSavedId, setSelectedSavedId] = useState('')
  const [saveName, setSaveName] = useState('')

  useEffect(() => {
    setSaved(readSavedTradeFilters(profileId))
    setSelectedSavedId('')
  }, [profileId])

  const allSaved = useMemo(() => [...DEFAULT_SAVED_TRADE_FILTERS, ...saved], [saved])
  const effectiveCategories = useMemo(() => {
    const fromCats = filters.categories ? filters.categories.split(',').filter(Boolean) : []
    if (fromCats.length > 0) {
      return fromCats
    }
    return filters.category ? [filters.category] : []
  }, [filters.category, filters.categories])

  const applySaved = () => {
    const chosen = allSaved.find((entry) => entry.id === selectedSavedId)
    if (chosen) {
      onChange({ ...chosen.filters, page: 1 })
    }
  }

  const deleteSaved = () => {
    if (!selectedSavedId) {
      return
    }
    const next = saved.filter((entry) => entry.id !== selectedSavedId)
    setSaved(next)
    writeSavedTradeFilters(profileId, next)
    setSelectedSavedId('')
  }

  const saveCurrent = () => {
    const name = saveName.trim()
    if (!name) {
      return
    }
    const entry: SavedTradeFilter = {
      id: `saved_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 6)}`,
      name,
      filters: { ...filters, page: 1 },
      createdAt: Date.now(),
    }
    const next = [...saved.filter((item) => item.name !== name), entry]
    setSaved(next)
    writeSavedTradeFilters(profileId, next)
    setSelectedSavedId(entry.id)
    setSaveName('')
  }

  const fitsFunds =
    filters.priceMaxCents !== '' && filters.priceMaxCents === String(vaultBalanceCents)
  const selectedSaved = allSaved.find((entry) => entry.id === selectedSavedId)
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

      <section className="space-y-1.5 rounded-lg border border-line/80 bg-bg/35 p-2">
        <h3 className="flex items-center gap-1 text-[10px] font-semibold tracking-wide text-text3 uppercase">
          <Bookmark className="size-3" aria-hidden /> Saved filters
        </h3>
        <Select
          aria-label="Saved filters"
          size="sm"
          value={selectedSavedId}
          onChange={setSelectedSavedId}
          placeholder="Choose saved filter…"
          options={allSaved.map((entry) => ({
            value: entry.id,
            label: entry.preset ? `${entry.name} (preset)` : entry.name,
          }))}
        />
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={applySaved}
            disabled={!selectedSaved}
            className="h-7 flex-1 rounded-md border border-purple/40 bg-purple/15 px-2 text-[11px] font-semibold text-lavender transition-colors hover:bg-purple/25 disabled:opacity-40"
          >
            Apply
          </button>
          <button
            type="button"
            onClick={deleteSaved}
            disabled={!selectedSaved || Boolean(selectedSaved.preset)}
            className="h-7 rounded-md border border-line px-2 text-[11px] text-text2 transition-colors hover:border-loss/40 hover:text-loss disabled:opacity-40"
          >
            Delete
          </button>
        </div>
        <div className="flex items-center gap-1.5">
          <input
            type="text"
            value={saveName}
            onChange={(event) => setSaveName(event.target.value)}
            aria-label="Saved filter name"
            placeholder="Filter name…"
            className="h-7 min-w-0 flex-1 rounded-md border border-line bg-bg/70 px-2 text-[11px] text-text outline-none placeholder:text-text3 focus:border-purple/60"
            onKeyDown={(event) => {
              if (event.key === 'Enter') {
                saveCurrent()
              }
            }}
          />
          <button
            type="button"
            onClick={saveCurrent}
            disabled={!saveName.trim()}
            className="h-7 shrink-0 rounded-md border border-line bg-raised px-2 text-[11px] font-medium text-text transition-colors hover:border-purple/45 disabled:opacity-40"
          >
            Save current
          </button>
        </div>
      </section>

      <SearchInput
        value={filters.search}
        onChange={(value) => onChange({ search: value, page: 1 })}
        placeholder="Search name, SKU, collection…"
        aria-label="Search Trade inventory"
        inputSize="sm"
      />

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
        <div className="flex flex-wrap gap-1.5">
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
          <span className="text-[10px] font-semibold">{fitsFunds ? 'On' : 'Apply'}</span>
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
            ] as const
          ).map((option) => (
            <button
              key={option.value}
              type="button"
              aria-pressed={filters.lock === option.value}
              onClick={() => onChange({ lock: option.value, page: 1 })}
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
