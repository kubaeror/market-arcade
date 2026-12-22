import { useMemo, useState } from 'react'

import type { InventoryItem } from '../../api/types'
import { useResetOnChange } from '../../hooks/useResetOnChange'

export function useInventorySelection(
  filterSignature: string,
  items: InventoryItem[],
  filteredEntries: InventoryItem[],
) {
  const [selectMode, setSelectMode] = useState(false)
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set())

  useResetOnChange(filterSignature, () => {
    setSelectedIds(new Set())
  })

  const selectedEntries = useMemo(
    () => items.filter((item) => selectedIds.has(item.id)),
    [items, selectedIds],
  )

  const toggleEntry = (entry: InventoryItem) => {
    setSelectedIds((current) => {
      const next = new Set(current)
      if (next.has(entry.id)) {
        next.delete(entry.id)
      } else {
        next.add(entry.id)
      }
      return next
    })
  }

  const toggleTile = (tile: { entries: InventoryItem[] }) => {
    setSelectedIds((current) => {
      const next = new Set(current)
      const allSelected = tile.entries.every((entry) => next.has(entry.id))
      for (const entry of tile.entries) {
        if (allSelected) {
          next.delete(entry.id)
        } else {
          next.add(entry.id)
        }
      }
      return next
    })
  }

  const selectAllFiltered = () => {
    setSelectedIds(new Set(filteredEntries.map((entry) => entry.id)))
  }

  const handleSelectMode = () => {
    if (selectMode) {
      setSelectedIds(new Set())
    }
    setSelectMode(!selectMode)
  }

  return {
    selectMode,
    selectedIds,
    setSelectedIds,
    selectedEntries,
    toggleEntry,
    toggleTile,
    selectAllFiltered,
    handleSelectMode,
  }
}
