import { useMemo, useState } from 'react'
import { Bookmark } from 'lucide-react'

import {
  DEFAULT_SAVED_TRADE_FILTERS,
  readSavedTradeFilters,
  writeSavedTradeFilters,
  type SavedTradeFilter,
  type TradeFilters,
} from '../../lib/tradeFilters'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { Select } from '../ui/Select'

export interface TradeSavedFiltersProps {
  filters: TradeFilters
  profileId: string
  onChange: (patch: Partial<TradeFilters>) => void
}

export function TradeSavedFilters({ filters, profileId, onChange }: TradeSavedFiltersProps) {
  const [saved, setSaved] = useState<SavedTradeFilter[]>(() => readSavedTradeFilters(profileId))
  const [selectedSavedId, setSelectedSavedId] = useState('')
  const [saveName, setSaveName] = useState('')

  useResetOnChange(profileId, () => {
    setSaved(readSavedTradeFilters(profileId))
    setSelectedSavedId('')
  })

  const allSaved = useMemo(() => [...DEFAULT_SAVED_TRADE_FILTERS, ...saved], [saved])
  const selectedSaved = allSaved.find((entry) => entry.id === selectedSavedId)

  const applySaved = () => {
    if (selectedSaved) {
      onChange({ ...selectedSaved.filters, page: 1 })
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

  return (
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
  )
}
