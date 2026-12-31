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
import { parseUsdToCents } from '../../lib/format'
import { useToast } from '../ui/ToastContext'

const MAX_FAVORITE_TARGETS = 50

export const ELIGIBLE_CATEGORIES = [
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

export const CATEGORY_LABELS: Record<(typeof ELIGIBLE_CATEGORIES)[number], string> = {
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

export const CATEGORY_OPTIONS = [
  { value: '', label: 'All categories' },
  ...ELIGIBLE_CATEGORIES.map((category) => ({
    value: category,
    label: CATEGORY_LABELS[category],
  })),
]

export const PRESETS: Array<{ value: UpgradePreset; label: string; title: string }> = [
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

export function useUpgraderTargetPicker({
  stakeValueCents,
}: Pick<UpgraderTargetPickerProps, 'stakeValueCents'>) {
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

  return {
    search,
    setSearch,
    category,
    setCategory,
    minInput,
    setMinInput,
    maxInput,
    setMaxInput,
    preset,
    setPreset,
    favoritesOnly,
    setFavoritesOnly,
    favoriteSkus,
    preferencesLoaded: Boolean(preferencesQuery.data),
    favoritePending: toggleFavorite.isPending,
    displayedItems,
    pinnedItems,
    pinnedQuery,
    targetsQuery,
    canUsePreset,
    nextCursor,
    loadMore,
    isFavorite,
    handleToggleFavorite,
  }
}
