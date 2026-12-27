import { useMemo, useState } from 'react'

import type { InventoryItem } from '../../api/types'

export function useInventorySelection(
  items: InventoryItem[],
  filteredEntries: InventoryItem[],
) {
  const [selectMode, setSelectMode] = useState(false)
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set())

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

  /**
   * Replaces one group's selected ids with a deterministic subset from the
   * shared grouping helpers, leaving other groups untouched. Selection lives
   * outside filter/group/sort signatures so it persists across view changes.
   */
  const setGroupSelection = (
    groupEntries: InventoryItem[],
    subsetEntries: InventoryItem[],
  ) => {
    setSelectedIds((current) => {
      const next = new Set(current)
      for (const entry of groupEntries) {
        next.delete(entry.id)
      }
      for (const entry of subsetEntries) {
        next.add(entry.id)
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
    setGroupSelection,
    selectAllFiltered,
    handleSelectMode,
  }
}
