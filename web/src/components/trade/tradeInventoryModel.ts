import type { InventoryItem } from '../../api/types'
import type { ItemSelection } from '../../lib/items'
import { isAvailableForNonMarket } from '../../lib/locks'

export function isInventoryCardAvailable(item: InventoryItem, worldTimeMs: number): boolean {
  return isAvailableForNonMarket(item, worldTimeMs)
}

export function replaceGroupInstances(
  selection: ItemSelection,
  groupItemIds: string[],
  nextIds: string[],
): ItemSelection {
  const removed = new Set(groupItemIds)
  const kept = selection.instances.filter((id) => !removed.has(id))
  const merged = [...kept]
  for (const id of nextIds) {
    if (!merged.includes(id)) {
      merged.push(id)
    }
  }
  return { ...selection, instances: merged }
}
