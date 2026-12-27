import { useMemo, useState } from 'react'
import { Bookmark, Save, Trash2 } from 'lucide-react'

import {
  useProfilePreferencesState,
  useUpdateProfilePreferences,
} from '../../hooks/profilePreferences'
import {
  BULK_PRESET_GROUP_QTY_MAX,
  BULK_PRESETS_MAX,
  createPreferenceId,
  defaultProfilePreferences,
  parsePriceOffsetPercent,
  validateBulkPreset,
  validateProfilePreferences,
  type BulkPreset,
  type BulkPresetKind,
  type BulkPresetSort,
  type BulkSortDir,
} from '../../lib/bulkPresets'
import { formatApiError } from '../../api/client'
import { Button } from '../ui/Button'

export type BulkSortOption = BulkPresetSort | 'original'

export interface BulkPresetConfig {
  priceOffsetPercent: string
  skuFilter: string
  groupQtyCapText: string
  sortBy: BulkSortOption
  sortDir: BulkSortDir
}

export interface BulkPresetBarProps {
  kind: BulkPresetKind
  config: BulkPresetConfig
  onConfigChange: (patch: Partial<BulkPresetConfig>) => void
  onApplyPreset: (preset: BulkPreset) => void
  priceOffsetEnabled?: boolean
  disabled?: boolean
}

/** Saved bulk presets + deterministic sort controls shared by bulk modals.
 * Applying a preset only fills modal fields; nothing is executed here. */
export function BulkPresetBar({
  kind,
  config,
  onConfigChange,
  onApplyPreset,
  priceOffsetEnabled = false,
  disabled = false,
}: BulkPresetBarProps) {
  const { preferences, usable, loading, error: prefsError } =
    useProfilePreferencesState(true)
  const update = useUpdateProfilePreferences()
  const [selectedId, setSelectedId] = useState('')
  const [saveName, setSaveName] = useState('')
  const [formError, setFormError] = useState<string | null>(null)
  const [status, setStatus] = useState<string | null>(null)

  const kindPresets = useMemo(
    () => preferences.bulk_presets.filter((preset) => preset.kind === kind),
    [kind, preferences.bulk_presets],
  )
  const effectiveSelectedId = kindPresets.some((preset) => preset.id === selectedId)
    ? selectedId
    : ''
  const selectedPreset =
    kindPresets.find((preset) => preset.id === effectiveSelectedId) ?? null

  const parseForm = (): BulkPreset | string => {
    const name = saveName.trim()
    if (!name) {
      return 'Enter a preset name.'
    }
    const offsetBps = priceOffsetEnabled
      ? parsePriceOffsetPercent(config.priceOffsetPercent)
      : 0
    if (offsetBps == null) {
      return 'Price offset must be between -50% and +50% with at most 2 decimals.'
    }
    const filters = config.skuFilter
      .split(/[,\n]/)
      .map((value) => value.trim())
      .filter((value) => value.length > 0)
    const capText = config.groupQtyCapText.trim()
    const cap = capText === '' ? BULK_PRESET_GROUP_QTY_MAX : Number(capText)
    if (!/^\d+$/.test(capText === '' ? '1' : capText) || !Number.isInteger(cap) || cap < 1 || cap > BULK_PRESET_GROUP_QTY_MAX) {
      return `Group qty cap must be between 1 and ${BULK_PRESET_GROUP_QTY_MAX}.`
    }
    const existing = kindPresets.find(
      (preset) => preset.name.toLowerCase() === name.toLowerCase(),
    )
    if (!existing && kindPresets.length >= BULK_PRESETS_MAX) {
      return `At most ${BULK_PRESETS_MAX} presets can be saved. Delete one first.`
    }
    const sortBy: BulkPresetSort =
      config.sortBy === 'original' ? 'value' : config.sortBy
    const sortDir: BulkSortDir =
      config.sortBy === 'original' ? 'desc' : config.sortDir
    const candidate: BulkPreset = {
      id: existing?.id ?? createPreferenceId('preset'),
      name,
      kind,
      price_offset_bps: offsetBps,
      sku_filters: filters,
      group_qty_cap: cap,
      sort_by: sortBy,
      sort_dir: sortDir,
    }
    const validated = validateBulkPreset(candidate)
    if (!validated.ok) {
      return validated.error
    }
    const next = existing
      ? preferences.bulk_presets.map((preset) =>
          preset.id === existing.id ? validated.value : preset,
        )
      : [...preferences.bulk_presets, validated.value]
    const full = validateProfilePreferences({
      ...defaultProfilePreferences(),
      ...preferences,
      bulk_presets: next,
    })
    if (!full.ok) {
      return full.error
    }
    return validated.value
  }

  const savePreset = async () => {
    if (!usable || disabled || update.isPending) {
      return
    }
    setFormError(null)
    setStatus(null)
    const parsed = parseForm()
    if (typeof parsed === 'string') {
      setFormError(parsed)
      return
    }
    const existing = preferences.bulk_presets.some((preset) => preset.id === parsed.id)
    const next = existing
      ? preferences.bulk_presets.map((preset) =>
          preset.id === parsed.id ? parsed : preset,
        )
      : [...preferences.bulk_presets, parsed]
    try {
      await update.mutateAsync({
        patch: {
          schema_version: 1,
          bulk_presets: next,
        },
      })
      setSelectedId(parsed.id)
      setSaveName('')
      setStatus(`Saved preset “${parsed.name}”.`)
    } catch (error) {
      setFormError(formatApiError(error))
    }
  }

  const deletePreset = async () => {
    if (!usable || disabled || !selectedPreset || update.isPending) {
      return
    }
    setFormError(null)
    setStatus(null)
    const next = preferences.bulk_presets.filter((preset) => preset.id !== selectedPreset.id)
    try {
      await update.mutateAsync({
        patch: { schema_version: 1, bulk_presets: next },
      })
      setSelectedId('')
      setStatus(`Deleted preset “${selectedPreset.name}”.`)
    } catch (error) {
      setFormError(formatApiError(error))
    }
  }

  const applySelected = () => {
    if (!usable || disabled || !selectedPreset) {
      return
    }
    setFormError(null)
    setStatus(`Applied “${selectedPreset.name}” — review fields, then confirm the action.`)
    onApplyPreset(selectedPreset)
  }

  const controlsDisabled = disabled || update.isPending

  return (
    <section
      aria-label="Bulk presets and group sorting"
      data-testid="bulk-preset-bar"
      className="space-y-2 rounded-card border border-line bg-bg/40 p-2.5 text-micro"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="flex items-center gap-1.5 font-semibold text-text2">
          <Bookmark className="size-3.5 text-lavender" aria-hidden /> Saved presets & group order
        </h3>
        {loading && <span className="text-text3">Loading presets…</span>}
      </div>

      {!usable && !loading && (
        <p
          role="status"
          data-testid="bulk-presets-unavailable"
          className="rounded-control border border-warn/25 bg-warn/[0.06] px-2 py-1.5 text-warn"
        >
          Saved presets unavailable — {prefsError ? formatApiError(prefsError) : 'preferences could not be loaded.'} Local fields and sorting still work.
        </p>
      )}

      <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
        {priceOffsetEnabled && (
          <label className="block">
            <span className="mb-1 block text-[11px] font-medium text-text2">Price offset %</span>
            <input
              type="text"
              inputMode="decimal"
              aria-label="Price offset percent"
              value={config.priceOffsetPercent}
              disabled={controlsDisabled}
              onChange={(event) =>
                onConfigChange({ priceOffsetPercent: event.target.value })
              }
              placeholder="e.g. -2.5"
              className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-purple/60 disabled:opacity-50"
            />
          </label>
        )}
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-text2">SKU filter</span>
          <input
            type="text"
            aria-label="Preset SKU filter"
            value={config.skuFilter}
            disabled={controlsDisabled}
            onChange={(event) => onConfigChange({ skuFilter: event.target.value })}
            placeholder="SKU contains, comma-separated"
            className="h-8 w-full rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-purple/60 disabled:opacity-50"
          />
        </label>
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-text2">Group qty cap</span>
          <input
            type="text"
            inputMode="numeric"
            aria-label="Group qty cap"
            value={config.groupQtyCapText}
            disabled={controlsDisabled}
            onChange={(event) =>
              onConfigChange({ groupQtyCapText: event.target.value })
            }
            placeholder={`No cap (1–${BULK_PRESET_GROUP_QTY_MAX})`}
            className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-purple/60 disabled:opacity-50"
          />
        </label>
        <div className="grid grid-cols-2 gap-1.5">
          <label className="block">
            <span className="mb-1 block text-[11px] font-medium text-text2">Sort by</span>
            <select
              aria-label="Group sort field"
              value={config.sortBy}
              disabled={controlsDisabled}
              onChange={(event) =>
                onConfigChange({ sortBy: event.target.value as BulkSortOption })
              }
              className="h-8 w-full rounded-control border border-line bg-bg/70 px-1.5 text-xs text-text outline-none focus:border-purple/60 disabled:opacity-50"
            >
              <option value="original">Original</option>
              <option value="value">Value</option>
              <option value="float">Float</option>
              <option value="rarity">Rarity</option>
              <option value="liquidity">Liquidity tier</option>
            </select>
          </label>
          <label className="block">
            <span className="mb-1 block text-[11px] font-medium text-text2">Direction</span>
            <select
              aria-label="Group sort direction"
              value={config.sortDir}
              disabled={controlsDisabled || config.sortBy === 'original'}
              onChange={(event) =>
                onConfigChange({ sortDir: event.target.value as BulkSortDir })
              }
              className="h-8 w-full rounded-control border border-line bg-bg/70 px-1.5 text-xs text-text outline-none focus:border-purple/60 disabled:opacity-50"
            >
              <option value="desc">High → low</option>
              <option value="asc">Low → high</option>
            </select>
          </label>
        </div>
      </div>

      <div className="flex flex-wrap items-end gap-2 border-t border-line/70 pt-2">
        <label className="block min-w-[180px] flex-1">
          <span className="mb-1 block text-[11px] font-medium text-text2">Saved preset</span>
          <select
            aria-label="Saved bulk presets"
            value={effectiveSelectedId}
            disabled={controlsDisabled || !usable || kindPresets.length === 0}
            onChange={(event) => setSelectedId(event.target.value)}
            className="h-8 w-full rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-purple/60 disabled:opacity-50"
          >
            <option value="">
              {kindPresets.length === 0 ? 'No saved presets' : 'Choose preset…'}
            </option>
            {kindPresets.map((preset) => (
              <option key={preset.id} value={preset.id}>
                {preset.name}
              </option>
            ))}
          </select>
        </label>
        <Button
          variant="secondary"
          size="xs"
          disabled={controlsDisabled || !usable || !selectedPreset}
          onClick={applySelected}
          aria-keyshortcuts="Alt+P"
        >
          Apply preset
        </Button>
        <Button
          variant="ghost"
          size="xs"
          disabled={controlsDisabled || !usable || !selectedPreset}
          onClick={() => void deletePreset()}
          leftIcon={<Trash2 className="size-3" aria-hidden />}
        >
          Delete preset
        </Button>
      </div>

      <div className="flex flex-wrap items-end gap-2">
        <label className="block min-w-[180px] flex-1">
          <span className="mb-1 block text-[11px] font-medium text-text2">Preset name</span>
          <input
            type="text"
            aria-label="Preset name"
            value={saveName}
            maxLength={48}
            disabled={controlsDisabled || !usable}
            onChange={(event) => setSaveName(event.target.value)}
            placeholder="e.g. Cases −2%"
            className="h-8 w-full rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-purple/60 disabled:opacity-50"
          />
        </label>
        <Button
          variant="secondary"
          size="xs"
          disabled={controlsDisabled || !usable || !saveName.trim()}
          loading={update.isPending}
          onClick={() => void savePreset()}
          leftIcon={<Save className="size-3" aria-hidden />}
        >
          Save preset
        </Button>
      </div>

      {(formError || status) && (
        <p
          role={formError ? 'alert' : 'status'}
          className={formError ? 'text-loss' : 'text-text2'}
        >
          {formError ?? status}
        </p>
      )}
      {priceOffsetEnabled && (
        <p className="text-text3">
          Offset applies to prefilled reference prices only; manual row prices win. Presets fill fields and never execute until you confirm.
        </p>
      )}
      {!priceOffsetEnabled && usable && (
        <p className="text-text3">
          Applying a Vault sell preset fills SKU filters, group quantities and sorting; server quotes and explicit confirm remain required.
        </p>
      )}
    </section>
  )
}
