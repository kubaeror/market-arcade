import { useCallback, useState } from 'react'

import type { BulkPresetConfig } from '../components/inventory/BulkPresetBar'
import {
  formatPriceOffsetPercent,
  type BulkPreset,
  type BulkSortDir,
} from '../lib/bulkPresets'

export interface UseBulkPresetControllerOptions {
  includePriceOffset?: boolean
  onConfigChange?: (patch: Partial<BulkPresetConfig>) => void
  onApplyPreset?: (preset: BulkPreset) => void
  onReset?: () => void
}

export interface BulkPresetController {
  presetConfig: BulkPresetConfig
  changePresetConfig: (patch: Partial<BulkPresetConfig>) => void
  applyPreset: (preset: BulkPreset) => void
  resetPresetConfig: () => void
}

const INITIAL_SORT_DIR: BulkSortDir = 'desc'

function initialPresetConfig(): BulkPresetConfig {
  return {
    priceOffsetPercent: '',
    skuFilter: '',
    groupQtyCapText: '',
    sortBy: 'original',
    sortDir: INITIAL_SORT_DIR,
  }
}

/** Shared preset-config state for bulk sell modals. Presets only fill modal
 * fields; callbacks let each modal keep its selection/results behavior. */
export function useBulkPresetController(
  options: UseBulkPresetControllerOptions = {},
): BulkPresetController {
  const {
    includePriceOffset = true,
    onConfigChange,
    onApplyPreset,
    onReset,
  } = options
  const [presetConfig, setPresetConfig] = useState<BulkPresetConfig>(initialPresetConfig)

  const changePresetConfig = useCallback(
    (patch: Partial<BulkPresetConfig>) => {
      setPresetConfig((current) => {
        const next = { ...current }
        if (patch.skuFilter !== undefined) next.skuFilter = patch.skuFilter
        if (patch.groupQtyCapText !== undefined) next.groupQtyCapText = patch.groupQtyCapText
        if (patch.sortBy !== undefined) next.sortBy = patch.sortBy
        if (patch.sortDir !== undefined) next.sortDir = patch.sortDir
        if (includePriceOffset && patch.priceOffsetPercent !== undefined) {
          next.priceOffsetPercent = patch.priceOffsetPercent
        }
        return next
      })
      onConfigChange?.(patch)
    },
    [includePriceOffset, onConfigChange],
  )

  const applyPreset = useCallback(
    (preset: BulkPreset) => {
      setPresetConfig((current) => ({
        ...current,
        skuFilter: preset.sku_filters.join(', '),
        groupQtyCapText: String(preset.group_qty_cap),
        sortBy: preset.sort_by,
        sortDir: preset.sort_dir,
        priceOffsetPercent: includePriceOffset
          ? formatPriceOffsetPercent(preset.price_offset_bps)
          : current.priceOffsetPercent,
      }))
      onApplyPreset?.(preset)
    },
    [includePriceOffset, onApplyPreset],
  )

  const resetPresetConfig = useCallback(() => {
    setPresetConfig(initialPresetConfig())
    onReset?.()
  }, [onReset])

  return { presetConfig, changePresetConfig, applyPreset, resetPresetConfig }
}
