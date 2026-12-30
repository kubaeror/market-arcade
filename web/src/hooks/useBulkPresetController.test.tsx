import { act, renderHook } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { BulkPreset } from '../lib/bulkPresets'
import { useBulkPresetController } from './useBulkPresetController'

const defaults = {
  priceOffsetPercent: '',
  skuFilter: '',
  groupQtyCapText: '',
  sortBy: 'original',
  sortDir: 'desc',
}

function preset(overrides: Partial<BulkPreset> = {}): BulkPreset {
  return {
    id: 'preset_1',
    name: 'Quick cases',
    kind: 'vault_sell',
    price_offset_bps: -250,
    sku_filters: ['crate-4669_stack', 'case-1'],
    group_qty_cap: 5,
    sort_by: 'rarity',
    sort_dir: 'asc',
    ...overrides,
  }
}

describe('useBulkPresetController', () => {
  it('starts with the shared default config and forwards patches', () => {
    const onConfigChange = vi.fn()
    const { result } = renderHook(() => useBulkPresetController({ onConfigChange }))

    expect(result.current.presetConfig).toEqual(defaults)

    const patch = {
      priceOffsetPercent: '-2.5',
      skuFilter: 'ak, awp',
      groupQtyCapText: '12',
      sortBy: 'value' as const,
      sortDir: 'asc' as const,
    }
    act(() => {
      result.current.changePresetConfig(patch)
    })
    expect(result.current.presetConfig).toEqual(patch)
    expect(onConfigChange).toHaveBeenCalledWith(patch)
  })

  it('applies presets with price offset enabled and calls onApplyPreset', () => {
    const onApplyPreset = vi.fn()
    const applied = preset()
    const { result } = renderHook(() => useBulkPresetController({ onApplyPreset }))

    act(() => {
      result.current.applyPreset(applied)
    })
    expect(result.current.presetConfig).toEqual({
      priceOffsetPercent: '-2.5',
      skuFilter: 'crate-4669_stack, case-1',
      groupQtyCapText: '5',
      sortBy: 'rarity',
      sortDir: 'asc',
    })
    expect(onApplyPreset).toHaveBeenCalledWith(applied)
  })

  it('keeps priceOffsetPercent empty when includePriceOffset is false', () => {
    const onApplyPreset = vi.fn()
    const { result } = renderHook(() =>
      useBulkPresetController({ includePriceOffset: false, onApplyPreset }),
    )

    act(() => {
      result.current.changePresetConfig({ priceOffsetPercent: '7.5', skuFilter: 'case' })
    })
    expect(result.current.presetConfig.priceOffsetPercent).toBe('')
    expect(result.current.presetConfig.skuFilter).toBe('case')

    act(() => {
      result.current.applyPreset(preset())
    })
    expect(result.current.presetConfig).toEqual({
      priceOffsetPercent: '',
      skuFilter: 'crate-4669_stack, case-1',
      groupQtyCapText: '5',
      sortBy: 'rarity',
      sortDir: 'asc',
    })
    expect(onApplyPreset).toHaveBeenCalledTimes(1)
  })

  it('resets config to defaults and calls onReset', () => {
    const onReset = vi.fn()
    const { result } = renderHook(() =>
      useBulkPresetController({ includePriceOffset: false, onReset }),
    )

    act(() => {
      result.current.applyPreset(preset())
      result.current.changePresetConfig({ priceOffsetPercent: '3' })
    })
    expect(result.current.presetConfig.skuFilter).toBe('crate-4669_stack, case-1')

    act(() => {
      result.current.resetPresetConfig()
    })
    expect(result.current.presetConfig).toEqual(defaults)
    expect(onReset).toHaveBeenCalledTimes(1)
  })
})
