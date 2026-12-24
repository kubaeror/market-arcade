import { useMemo, useState } from 'react'
import { errorMessage } from '../../api/client'
import type {
  UpgradePreset,
  UpgraderTargetPage,
  UpgraderTargetRequest,
  UpgraderTargetView,
} from '../../api/games'
import {
  useGamePreferences,
  useToggleFavoriteGameTarget,
  useUpgraderTargets,
} from '../../hooks/gamesQueries'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { formatPercentBps, formatUsd, humanizeKey } from '../../lib/format'
import { parseUsdToCents } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { Skeleton } from '../ui/Skeleton'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'

const MAX_FAVORITE_TARGETS = 50

const ELIGIBLE_CATEGORIES = [
  'knives',
  'gloves',
  'rifles',
  'pistols',
  'smgs',
  'heavy',
  'equipment',
  'stickers',
  'charms',
  'agents',
  'music_kits',
  'pins',
  'patches',
  'graffiti',
  'collectibles',
] as const

const CATEGORY_LABELS: Record<(typeof ELIGIBLE_CATEGORIES)[number], string> = {
  knives: 'Knives',
  gloves: 'Gloves',
  rifles: 'Rifles',
  pistols: 'Pistols',
  smgs: 'SMGs',
  heavy: 'Heavy',
  equipment: 'Equipment',
  stickers: 'Stickers',
  charms: 'Charms',
  agents: 'Agents',
  music_kits: 'Music Kits',
  pins: 'Pins',
  patches: 'Patches',
  graffiti: 'Graffiti',
  collectibles: 'Collectibles',
}

const CATEGORY_OPTIONS = [
  { value: '', label: 'All categories' },
  ...ELIGIBLE_CATEGORIES.map((category) => ({
    value: category,
    label: CATEGORY_LABELS[category],
  })),
]

const PRESETS: Array<{ value: UpgradePreset; label: string; title: string }> = [
  { value: 'x1_5', label: '×1.5', title: 'Preset ×1.5 target value' },
  { value: 'x2', label: '×2', title: 'Preset ×2 target value' },
  { value: 'x5', label: '×5', title: 'Preset ×5 target value' },
  { value: 'x10', label: '×10', title: 'Preset ×10 target value' },
  { value: 'fifty_fifty', label: '50/50', title: 'Preset nearest 50% chance' },
]

function parseDollarFilter(raw: string): number | undefined {
  const trimmed = raw.trim()
  if (!trimmed) {
    return undefined
  }
  if (trimmed === '0') {
    return 0
  }
  const cents = parseUsdToCents(trimmed)
  return cents == null ? undefined : cents
}

export interface UpgraderTargetPickerProps {
  stakeValueCents?: number | null
  selectedSku?: string | null
  onSelectTarget: (target: UpgraderTargetView) => void
  disabled?: boolean
  className?: string
}

interface TargetRowProps {
  target: UpgraderTargetView
  favorite: boolean
  selected: boolean
  disabled: boolean
  favoriteDisabled: boolean
  onUse: () => void
  onToggleFavorite: () => void
}

function TargetRow({
  target,
  favorite,
  selected,
  disabled,
  favoriteDisabled,
  onUse,
  onToggleFavorite,
}: TargetRowProps) {
  const name = itemDisplayName({ name: target.name, sku: target.sku })
  return (
    <li
      data-testid="upgrader-target-row"
      data-sku={target.sku}
      data-favorite={favorite ? 'true' : 'false'}
      className={`flex min-w-0 flex-wrap items-center gap-2.5 rounded-card border p-2.5 ${
        selected ? 'border-lavender-dim/60 bg-lavender-dim/8' : 'border-line bg-bg/40'
      }`}
    >
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-1.5">
          <p className="min-w-0 truncate text-xs font-semibold text-text" title={name}>
            {name}
          </p>
          {selected && <Badge tone="lavender">Selected</Badge>}
        </div>
        <p className="num truncate text-[10px] text-text3" title={target.sku}>
          {target.sku}
        </p>
        <div className="mt-1 flex flex-wrap items-center gap-1.5">
          <Badge tone="neutral" className="px-1.5 py-0 text-[9px]">
            {CATEGORY_LABELS[target.category as (typeof ELIGIBLE_CATEGORIES)[number]] ??
              humanizeKey(target.category)}
          </Badge>
          {target.stackable && (
            <Badge tone="outline" className="px-1.5 py-0 text-[9px]">
              Stackable
            </Badge>
          )}
          <span className="num text-[11px] font-semibold text-text">
            {formatUsd(target.expected_value_cents)}
          </span>
          <span className="text-[10px] text-text3">
            Advisory chance{' '}
            <span
              data-testid="upgrader-target-advisory-chance"
              className="num font-semibold text-text2"
            >
              {target.advisory_chance_bps != null
                ? formatPercentBps(target.advisory_chance_bps, { signed: false })
                : '—'}
            </span>
          </span>
        </div>
      </div>
      <div className="flex shrink-0 items-center gap-1.5">
        <button
          type="button"
          aria-pressed={favorite}
          aria-label={`${favorite ? 'Remove' : 'Add'} ${name} ${favorite ? 'from' : 'to'} favorites`}
          disabled={favoriteDisabled}
          onClick={onToggleFavorite}
          className={`flex size-8 items-center justify-center rounded-lg border transition-colors disabled:opacity-40 ${
            favorite
              ? 'border-warn/55 bg-warn/10 text-warn'
              : 'border-line bg-bg/50 text-text2 hover:border-warn/50 hover:text-warn'
          }`}
        >
          <span aria-hidden className="text-sm leading-none">
            {favorite ? '★' : '☆'}
          </span>
        </button>
        <Button
          variant={selected ? 'outline' : 'secondary'}
          size="sm"
          disabled={disabled}
          aria-pressed={selected}
          aria-label={`Use ${name} as target`}
          onClick={onUse}
        >
          Use target
        </Button>
      </div>
    </li>
  )
}

/** Read-only server target search with debounced query, category/value filters,
 * advisory presets, pagination and profile favorite targets. Target rows only
 * show server advisory values; authoritative chance comes from preview. */
export function UpgraderTargetPicker({
  stakeValueCents,
  selectedSku,
  onSelectTarget,
  disabled = false,
  className,
}: UpgraderTargetPickerProps) {
  const preferencesQuery = useGamePreferences()
  const toggleFavorite = useToggleFavoriteGameTarget()
  const toast = useToast()

  const [search, setSearch] = useState('')
  const [category, setCategory] = useState('')
  const [minInput, setMinInput] = useState('')
  const [maxInput, setMaxInput] = useState('')
  const [preset, setPreset] = useState<UpgradePreset | null>(null)
  const [favoritesOnly, setFavoritesOnly] = useState(false)
  const debouncedSearch = useDebouncedValue(search.trim(), 250)

  const favoriteSkus = useMemo(
    () => preferencesQuery.data?.favorite_target_skus ?? [],
    [preferencesQuery.data?.favorite_target_skus],
  )

  const stakeValue = stakeValueCents != null && stakeValueCents > 0 ? stakeValueCents : undefined
  const baseParams = useMemo<UpgraderTargetRequest>(() => {
    const params: UpgraderTargetRequest = { limit: 20 }
    if (debouncedSearch) params.q = debouncedSearch
    if (category) params.category = category
    const minCents = parseDollarFilter(minInput)
    if (minCents !== undefined) params.min_value_cents = minCents
    const maxCents = parseDollarFilter(maxInput)
    if (maxCents !== undefined) params.max_value_cents = maxCents
    if (preset) params.preset = preset
    if (stakeValue !== undefined) params.stake_value_cents = stakeValue
    if (favoritesOnly) params.favorites_only = true
    return params
  }, [debouncedSearch, category, minInput, maxInput, preset, stakeValue, favoritesOnly])

  const filterKey = JSON.stringify(baseParams)
  const [pager, setPager] = useState<{
    key: string
    cursors: Array<string | undefined>
    pages: Record<string, UpgraderTargetPage>
  }>({ key: filterKey, cursors: [undefined], pages: {} })
  useResetOnChange(filterKey, () => {
    setPager({ key: filterKey, cursors: [undefined], pages: {} })
  })

  const activeCursor = pager.cursors[pager.cursors.length - 1]
  const activeKey = activeCursor ?? '__first__'
  const queryParams = useMemo<UpgraderTargetRequest>(
    () => (activeCursor ? { ...baseParams, cursor: activeCursor } : baseParams),
    [baseParams, activeCursor],
  )
  const targetsQuery = useUpgraderTargets(queryParams)

  const displayedItems = useMemo(() => {
    const pages: Record<string, UpgraderTargetPage> = { ...pager.pages }
    if (targetsQuery.data) {
      pages[activeKey] = targetsQuery.data
    }
    const seen = new Set<string>()
    const merged: UpgraderTargetView[] = []
    for (const cursor of pager.cursors) {
      const page = pages[cursor ?? '__first__']
      for (const item of page?.items ?? []) {
        if (!seen.has(item.sku)) {
          seen.add(item.sku)
          merged.push(item)
        }
      }
    }
    return merged
  }, [pager, targetsQuery.data, activeKey])

  const pinnedParams = useMemo<UpgraderTargetRequest>(() => {
    const params: UpgraderTargetRequest = { favorites_only: true, limit: 50 }
    if (stakeValue !== undefined) params.stake_value_cents = stakeValue
    return params
  }, [stakeValue])
  const pinnedQuery = useUpgraderTargets(pinnedParams, favoriteSkus.length > 0)
  const pinnedItems = useMemo(() => {
    const bySku = new Map<string, UpgraderTargetView>()
    for (const item of pinnedQuery.data?.items ?? []) {
      bySku.set(item.sku, item)
    }
    for (const item of displayedItems) {
      if (favoriteSkus.includes(item.sku)) {
        bySku.set(item.sku, item)
      }
    }
    return [...bySku.values()]
  }, [pinnedQuery.data?.items, displayedItems, favoriteSkus])

  const isFavorite = (target: UpgraderTargetView) =>
    preferencesQuery.data ? favoriteSkus.includes(target.sku) : target.favorite

  const handleToggleFavorite = (target: UpgraderTargetView) => {
    if (!preferencesQuery.data || toggleFavorite.isPending) {
      return
    }
    const favorite = !favoriteSkus.includes(target.sku)
    if (favorite && favoriteSkus.length >= MAX_FAVORITE_TARGETS) {
      toast.error('You can favorite at most 50 target SKUs.', 'Favorites full')
      return
    }
    toggleFavorite.mutate(
      {
        sku: target.sku,
        favorite,
        currentFavoriteSkus: favoriteSkus,
      },
      {
        onError: (error) => toast.error(errorMessage(error), 'Favorite update failed'),
      },
    )
  }

  const canUsePreset = stakeValue !== undefined
  const nextCursor = targetsQuery.data?.next_cursor ?? null
  const loadMore = () => {
    if (!nextCursor || !targetsQuery.data || targetsQuery.isFetching) {
      return
    }
    setPager((previous) => ({
      ...previous,
      pages: { ...previous.pages, [activeKey]: targetsQuery.data },
      cursors: [...previous.cursors, nextCursor],
    }))
  }

  const renderRow = (target: UpgraderTargetView) => {
    const favorite = isFavorite(target)
    return (
      <TargetRow
        key={target.sku}
        target={target}
        favorite={favorite}
        selected={selectedSku === target.sku}
        disabled={disabled}
        favoriteDisabled={!preferencesQuery.data || toggleFavorite.isPending}
        onUse={() => onSelectTarget(target)}
        onToggleFavorite={() => handleToggleFavorite(target)}
      />
    )
  }

  return (
    <section
      aria-label="Upgrader targets"
      data-testid="upgrader-target-picker"
      className={`min-w-0 space-y-3 rounded-panel border border-line bg-surface p-4 shadow-card ${className ?? ''}`}
    >
      <header>
        <h2 className="font-display text-sm font-semibold text-text">Choose target</h2>
        <p className="mt-0.5 text-[11px] text-text3">
          Server-sorted targets. Presets only suggest targets; exact chance comes from preview.
        </p>
      </header>

      <div className="grid min-w-0 grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-4">
        <div className="min-w-0 sm:col-span-2">
          <SearchInput
            value={search}
            onChange={setSearch}
            aria-label="Search targets"
            placeholder="Search targets by name or SKU…"
            inputSize="sm"
          />
        </div>
        <Select
          aria-label="Category"
          size="sm"
          value={category}
          onChange={setCategory}
          options={CATEGORY_OPTIONS}
        />
        <div className="grid min-w-0 grid-cols-2 gap-2">
          <input
            type="text"
            inputMode="decimal"
            aria-label="Min value ($)"
            placeholder="Min $"
            value={minInput}
            onChange={(event) => setMinInput(event.target.value)}
            className="h-8 min-w-0 rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-purple/60"
          />
          <input
            type="text"
            inputMode="decimal"
            aria-label="Max value ($)"
            placeholder="Max $"
            value={maxInput}
            onChange={(event) => setMaxInput(event.target.value)}
            className="h-8 min-w-0 rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-purple/60"
          />
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2">
        <div
          className="flex flex-wrap items-center gap-1.5"
          role="group"
          aria-label="Target presets"
        >
          {PRESETS.map((item) => (
            <button
              key={item.value}
              type="button"
              title={item.title}
              aria-pressed={preset === item.value}
              disabled={disabled || !canUsePreset}
              onClick={() =>
                setPreset((current) => (current === item.value ? null : item.value))
              }
              className={`rounded-full border px-2.5 py-1 text-[11px] font-semibold transition-colors disabled:opacity-40 ${
                preset === item.value
                  ? 'border-lavender-dim/55 bg-lavender-dim/12 text-lavender'
                  : 'border-line bg-bg/40 text-text2 hover:border-line-strong hover:text-text'
              }`}
            >
              {item.label}
            </button>
          ))}
        </div>
        <label className="flex cursor-pointer items-center gap-2 text-xs text-text2">
          <input
            type="checkbox"
            checked={favoritesOnly}
            onChange={(event) => setFavoritesOnly(event.target.checked)}
            className="size-4 accent-lavender"
          />
          Favorites only
        </label>
      </div>
      {!canUsePreset && (
        <p className="text-[10px] text-text3">Select stake items to enable presets.</p>
      )}

      {favoriteSkus.length > 0 && (
        <section
          aria-label="Pinned favorite targets"
          data-testid="upgrader-pinned-favorites"
          className="space-y-2 rounded-card border border-warn/25 bg-warn/5 p-2.5"
        >
          <h3 className="flex items-center gap-1.5 text-[11px] font-semibold text-warn">
            <span aria-hidden>★</span> Pinned favorites
          </h3>
          {pinnedItems.length > 0 ? (
            <ul className="space-y-1.5">{pinnedItems.map(renderRow)}</ul>
          ) : pinnedQuery.isError ? (
            <p className="text-[10px] text-text3">Could not load pinned favorites.</p>
          ) : pinnedQuery.isLoading ? (
            <p className="text-[10px] text-text3">Loading pinned favorites…</p>
          ) : (
            <p className="text-[10px] text-text3">No pinned favorites yet.</p>
          )}
        </section>
      )}

      {targetsQuery.isLoading && !targetsQuery.data ? (
        <div className="space-y-2" aria-hidden>
          {Array.from({ length: 3 }).map((_, index) => (
            <Skeleton key={index} className="h-16 w-full rounded-card" />
          ))}
        </div>
      ) : targetsQuery.isError && !targetsQuery.data ? (
        <InlineError
          error={targetsQuery.error}
          onRetry={() => void targetsQuery.refetch()}
        />
      ) : displayedItems.length === 0 ? (
        <p role="status" className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
          No targets match these filters.
        </p>
      ) : (
        <>
          {targetsQuery.isError && (
            <InlineError
              error={targetsQuery.error}
              onRetry={() => void targetsQuery.refetch()}
            />
          )}
          <p className="num text-[10px] text-text3">
            {displayedItems.length} of {targetsQuery.data?.total ?? displayedItems.length} targets
            shown
          </p>
          <ul className="max-h-[520px] space-y-1.5 overflow-y-auto pr-1">
            {displayedItems.map(renderRow)}
          </ul>
          {nextCursor && (
            <div className="flex justify-center">
              <Button
                variant="secondary"
                size="sm"
                loading={targetsQuery.isFetching}
                onClick={loadMore}
              >
                Load more targets
              </Button>
            </div>
          )}
        </>
      )}
    </section>
  )
}
