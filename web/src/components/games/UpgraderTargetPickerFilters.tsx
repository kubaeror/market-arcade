import type { Dispatch, SetStateAction } from 'react'

import type { UpgradePreset } from '../../api/games'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { CATEGORY_OPTIONS, PRESETS } from './useUpgraderTargetPicker'

export function UpgraderTargetPickerFilters({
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
  disabled,
  canUsePreset,
}: {
  search: string
  setSearch: Dispatch<SetStateAction<string>>
  category: string
  setCategory: Dispatch<SetStateAction<string>>
  minInput: string
  setMinInput: Dispatch<SetStateAction<string>>
  maxInput: string
  setMaxInput: Dispatch<SetStateAction<string>>
  preset: UpgradePreset | null
  setPreset: Dispatch<SetStateAction<UpgradePreset | null>>
  favoritesOnly: boolean
  setFavoritesOnly: Dispatch<SetStateAction<boolean>>
  disabled: boolean
  canUsePreset: boolean
}) {
  return (
    <>
      <div className="games-target-filters grid min-w-0 grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-4">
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
              className="games-chip games-preset-chip disabled:opacity-40"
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
    </>
  )
}
