import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { Check, Layers, Plus } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { COLLECTION_OPTIONS, RARITY_OPTIONS, editionLabel, wearLabel } from '../../lib/catalogFacets'
import { formatFloatMicro, formatUsd, humanizeKey } from '../../lib/format'
import {
  TRADE_UP_COVERT_RARITIES,
  TRADE_UP_STANDARD_RARITIES,
  statTrakOf,
  type TradeUpMode,
} from '../../lib/inventory'
import { Badge, RarityPill } from '../ui/Badge'
import { Button } from '../ui/Button'
import { buttonClasses } from '../ui/Button'
import { EmptyState, ErrorState } from '../ui/States'
import { ItemImage } from '../ui/ItemImage'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { SkeletonRows } from '../ui/Skeleton'
import { Tooltip } from '../ui/Tooltip'

type CandidateSort = 'value_asc' | 'value_desc' | 'name' | 'float_asc'

const CANDIDATE_SORTS: Array<{ value: CandidateSort; label: string }> = [
  { value: 'value_asc', label: 'Value: low to high' },
  { value: 'value_desc', label: 'Value: high to low' },
  { value: 'name', label: 'Name A–Z' },
  { value: 'float_asc', label: 'Float: low to high' },
]

function itemKeyOf(item: InventoryItem): string {
  return item.instance_id ?? item.id
}

/** Left column of the Trade-Up builder: eligible owned instances with filters. */
export function TradeUpCandidatePanel({
  eligibleCandidates,
  selectedIds,
  requiredSlots,
  mode,
  loading,
  error,
  onRetry,
  incompatibleReason,
  onAdd,
  onRemove,
}: {
  eligibleCandidates: InventoryItem[]
  selectedIds: string[]
  requiredSlots: number
  mode: TradeUpMode
  loading: boolean
  error: unknown
  onRetry: () => void
  incompatibleReason: (item: InventoryItem) => string | null
  onAdd: (item: InventoryItem) => void
  onRemove: (index: number) => void
}) {
  const [search, setSearch] = useState('')
  const [rarityFilter, setRarityFilter] = useState('')
  const [collectionFilter, setCollectionFilter] = useState('')
  const [stattrakFilter, setStattrakFilter] = useState<'all' | 'stattrak' | 'normal'>('all')
  const [wearFilter, setWearFilter] = useState('')
  const [sort, setSort] = useState<CandidateSort>('value_asc')

  const rarityTiers = mode === 'covert' ? TRADE_UP_COVERT_RARITIES : TRADE_UP_STANDARD_RARITIES
  const rarityOptions = [
    { value: '', label: 'Any rarity' },
    ...RARITY_OPTIONS.filter((option) => rarityTiers.has(option.value)).map((option) => ({
      value: option.value,
      label: option.label,
    })),
  ]

  const collectionsInCandidates = useMemo(() => {
    const ids = new Set<string>()
    for (const item of eligibleCandidates) {
      if (item.collection) ids.add(item.collection)
    }
    return [...ids].map((id) => ({
      value: id,
      label: COLLECTION_OPTIONS.find((option) => option.value === id)?.label ?? humanizeKey(id),
    }))
  }, [eligibleCandidates])

  const filteredCandidates = useMemo(() => {
    const term = search.trim().toLowerCase()
    const filtered = eligibleCandidates.filter((item) => {
      if (term) {
        const haystack = `${item.name} ${item.base_name} ${item.sku}`.toLowerCase()
        if (!haystack.includes(term)) return false
      }
      if (rarityFilter && item.rarity !== rarityFilter) return false
      if (collectionFilter && (item.collection ?? '') !== collectionFilter) return false
      if (stattrakFilter === 'stattrak' && !statTrakOf(item)) return false
      if (stattrakFilter === 'normal' && statTrakOf(item)) return false
      if (wearFilter && item.wear !== wearFilter) return false
      return true
    })
    return filtered.sort((a, b) => {
      switch (sort) {
        case 'value_desc':
          return b.unit_value_cents - a.unit_value_cents || a.name.localeCompare(b.name)
        case 'name':
          return a.name.localeCompare(b.name)
        case 'float_asc':
          return (a.float_micro ?? 0) - (b.float_micro ?? 0)
        default:
          return a.unit_value_cents - b.unit_value_cents || a.name.localeCompare(b.name)
      }
    })
  }, [collectionFilter, eligibleCandidates, rarityFilter, search, sort, stattrakFilter, wearFilter])

  return (
        <section className="panel-surface flex max-h-[calc(100vh-140px)] min-h-[420px] flex-col overflow-hidden xl:sticky xl:top-[120px]">
          <header className="flex items-center justify-between gap-2 border-b border-line px-3 py-3">
            <div>
              <h2 className="flex items-center gap-2 font-display text-sm font-semibold text-text">
                <Layers className="size-4 text-gold" aria-hidden /> Eligible instances
              </h2>
              <p className="mt-0.5 text-[10px] text-text3">
                {filteredCandidates.length} shown · {eligibleCandidates.length} eligible for {mode}
              </p>
            </div>
            <Badge tone="neutral">{selectedIds.length}/{requiredSlots}</Badge>
          </header>
          <div className="space-y-2 border-b border-line p-3">
            <SearchInput
              value={search}
              onChange={setSearch}
              placeholder="Search eligible skins…"
              inputSize="sm"
            />
            <div className="grid grid-cols-2 gap-2">
              <Select
                aria-label="Filter eligible rarity"
                size="sm"
                value={rarityFilter}
                onChange={setRarityFilter}
                options={rarityOptions}
              />
              <Select
                aria-label="Filter collection"
                size="sm"
                value={collectionFilter}
                onChange={setCollectionFilter}
                options={[{ value: '', label: 'Any collection' }, ...collectionsInCandidates]}
              />
              <Select
                aria-label="Filter StatTrak"
                size="sm"
                value={stattrakFilter}
                onChange={(value) =>
                  setStattrakFilter(value as 'all' | 'stattrak' | 'normal')
                }
                options={[
                  { value: 'all', label: 'All editions' },
                  { value: 'stattrak', label: 'StatTrak only' },
                  { value: 'normal', label: 'Non-StatTrak' },
                ]}
              />
              <Select
                aria-label="Filter wear"
                size="sm"
                value={wearFilter}
                onChange={setWearFilter}
                options={[
                  { value: '', label: 'Any wear' },
                  { value: 'fn', label: 'Factory New' },
                  { value: 'mw', label: 'Minimal Wear' },
                  { value: 'ft', label: 'Field-Tested' },
                  { value: 'ww', label: 'Well-Worn' },
                  { value: 'bs', label: 'Battle-Scarred' },
                ]}
              />
              <Select
                aria-label="Sort eligible inputs"
                size="sm"
                value={sort}
                onChange={(value) => setSort(value as CandidateSort)}
                options={CANDIDATE_SORTS}
                containerClassName="col-span-2"
              />
            </div>
          </div>

          <div className="min-h-0 flex-1 overflow-y-auto p-2.5">
            {loading ? (
              <SkeletonRows rows={6} />
            ) : error != null ? (
              <ErrorState
                error={error}
                title="Could not load inventory"
                onRetry={onRetry}
                compact
              />
            ) : eligibleCandidates.length === 0 ? (
              <EmptyState
                title={`No eligible ${mode} inputs`}
                description="Trade-up inputs are unlocked unique weapon skins with a trade-up rarity, not Souvenir or Contraband. Open containers or buy eligible skins to build a contract."
                action={
                  <div className="flex flex-wrap justify-center gap-2">
                    <Link to="/vault" className={buttonClasses('primary', 'sm')}>
                      Browse skins
                    </Link>
                    <Link to="/inventory/containers" className={buttonClasses('secondary', 'sm')}>
                      Container Bay
                    </Link>
                  </div>
                }
                className="py-8"
              />
            ) : filteredCandidates.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-6 text-center text-xs text-text3">
                No eligible inputs match these filters.
              </p>
            ) : (
              <ul className="space-y-1.5">
                {filteredCandidates.map((item) => {
                  const key = itemKeyOf(item)
                  const selectedIndex = selectedIds.indexOf(key)
                  const selected = selectedIndex >= 0
                  const contractFull = selectedIds.length >= requiredSlots
                  const incompatibility = selected ? null : incompatibleReason(item)
                  const disabledReason = selected
                    ? null
                    : contractFull
                      ? `Contract is full (${requiredSlots}/${requiredSlots} slots). Remove an input first.`
                      : incompatibility
                  return (
                    <li key={key}>
                      <div
                        className={cn(
                          'flex items-center gap-2 rounded-card border p-2 transition-colors',
                          selected
                            ? 'border-gold/45 bg-gold/[0.05]'
                            : 'border-line bg-bg/40',
                        )}
                        data-testid="tradeup-candidate"
                        data-sku={item.sku}
                      >
                        <span
                          className="flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line"
                          style={{
                            background: `radial-gradient(100% 100% at 50% 0%, ${item.rarity_color}28, #16141d 72%)`,
                          }}
                        >
                          <ItemImage
                            image={item.image}
                            alt={item.name}
                            className="size-full p-1"
                            glowColor={item.rarity_color}
                          />
                        </span>
                        <div className="min-w-0 flex-1">
                          <p className="truncate text-[11px] font-semibold text-text" title={item.name}>
                            {item.name}
                          </p>
                          <p className="num mt-0.5 truncate text-[10px] text-text3">
                            {formatFloatMicro(item.float_micro)} ·{' '}
                            {[wearLabel(item.wear), editionLabel(item.edition)].filter(Boolean).join(' · ')}
                          </p>
                          <div className="mt-1 flex flex-wrap items-center gap-1">
                            <RarityPill
                              label={item.rarity_name}
                              color={item.rarity_color}
                              className="px-1.5 py-0 text-[9px]"
                            />
                            <span className="num text-[10px] text-text2">
                              {formatUsd(item.unit_value_cents)}
                            </span>
                          </div>
                        </div>
                        {selected ? (
                          <Button
                            variant="secondary"
                            size="xs"
                            onClick={() => onRemove(selectedIndex)}
                            leftIcon={<Check className="size-3" />}
                            aria-label={`Remove ${item.name} from contract`}
                          >
                            Added
                          </Button>
                        ) : disabledReason ? (
                          <Tooltip content={disabledReason}>
                            <span>
                              <Button
                                variant="secondary"
                                size="xs"
                                disabled
                                leftIcon={<Plus className="size-3" />}
                                aria-label={`Add ${item.name} (unavailable)`}
                              >
                                Add
                              </Button>
                            </span>
                          </Tooltip>
                        ) : (
                          <Button
                            variant="secondary"
                            size="xs"
                            onClick={() => onAdd(item)}
                            leftIcon={<Plus className="size-3" />}
                            aria-label={`Add ${item.name} to contract`}
                          >
                            Add
                          </Button>
                        )}
                      </div>
                    </li>
                  )
                })}
              </ul>
            )}
          </div>
        </section>
  )
}
