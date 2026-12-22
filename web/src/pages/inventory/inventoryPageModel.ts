import type { InventoryItem, InventoryResponse } from '../../api/types'
import {
  buildInventoryTiles,
  summarizeInventory,
  type InventoryTile,
} from '../../lib/inventory'
import type { InventoryViewFilters } from '../../lib/inventoryFilters'

export interface InventorySummaryModel {
  totalValueCents: number
  totalPnlCents: number
  totalCostCents: number
  totalUnits: number
  instanceCount: number
  stackCount: number
  lockedCount: number
  listedCount: number
}

export function buildInventorySummary(
  data: InventoryResponse | undefined,
  filteredEntries: InventoryItem[],
  chipCount: number,
): InventorySummaryModel {
  const computed = summarizeInventory(filteredEntries)
  if (chipCount === 0 && data) {
    return {
      totalValueCents: data.total_value_cents ?? computed.totalValueCents,
      totalPnlCents: data.total_pnl_cents ?? computed.totalPnlCents,
      totalCostCents: data.total_cost_basis_cents ?? computed.totalValueCents - computed.totalPnlCents,
      totalUnits: data.total_units ?? computed.totalUnits,
      instanceCount: data.instance_count ?? computed.instanceCount,
      stackCount: data.stack_count ?? computed.stackCount,
      lockedCount: computed.lockedCount,
      listedCount: computed.listedCount,
    }
  }
  return {
    totalValueCents: computed.totalValueCents,
    totalPnlCents: computed.totalPnlCents,
    totalCostCents: computed.totalValueCents - computed.totalPnlCents,
    totalUnits: computed.totalUnits,
    instanceCount: computed.instanceCount,
    stackCount: computed.stackCount,
    lockedCount: computed.lockedCount,
    listedCount: computed.listedCount,
  }
}

export function buildGroupedSections(
  data: InventoryResponse | undefined,
  filteredEntries: InventoryItem[],
  groupBy: string,
): Array<{ key: string; label: string; entries: InventoryItem[] }> {
  if (groupBy === 'stack' || groupBy === 'none') {
    return []
  }
  const visibleIds = new Set(filteredEntries.map((entry) => entry.id))
  return (data?.groups ?? [])
    .map((group) => ({
      key: group.key,
      label: group.label,
      entries: group.items.filter((item) => visibleIds.has(item.id)),
    }))
    .filter((group) => group.entries.length > 0)
}

export function buildUngroupedTiles(
  filteredEntries: InventoryItem[],
  groupBy: string,
): InventoryTile[] {
  if (groupBy === 'stack') {
    return buildInventoryTiles(filteredEntries, false)
  }
  if (groupBy === 'none') {
    return buildInventoryTiles(filteredEntries, true)
  }
  return []
}

export function hasActiveInventoryFilters(filters: InventoryViewFilters): boolean {
  return (
    filters.chips.length > 0 ||
    Boolean(
      filters.search ||
        filters.category ||
        filters.rarity ||
        filters.collection ||
        filters.wear ||
        filters.edition ||
        filters.floatMinMicro ||
        filters.floatMaxMicro ||
        filters.status ||
        filters.source ||
        filters.kind ||
        filters.hasStickers ||
        filters.minValueCents ||
        filters.maxValueCents,
    )
  )
}
