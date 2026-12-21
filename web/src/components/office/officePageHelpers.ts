import { errorMessage, isApiError } from '../../api/client'
import type { OfficeCatalogView, OfficeLayout, OfficeSlots } from '../../api/types'
import type { OfficeSlotRef } from '../../lib/office'

export function layoutCounts(slots: OfficeSlots): { wall: number; floor: number; display: number } {
  return { wall: slots.wall, floor: slots.desk_floor, display: slots.display }
}

export function firstEmptySlot<T>(slots: Array<T | null>): number {
  const index = slots.findIndex((slot) => slot == null)
  return index >= 0 ? index : 0
}

export function officeErrorInfo(error: unknown): { title: string; guidance: string } | null {
  if (!isApiError(error)) {
    return null
  }
  switch (error.code) {
    case 'office_item_locked':
      return {
        title: 'Office item locked',
        guidance: `That catalog item is not unlocked for this profile${typeof error.details.item_id === 'string' ? ` (${error.details.item_id})` : ''}. Unlock it through paths, achievements, contacts, campaign chapters or league divisions first.`,
      }
    case 'office_item_not_owned':
      return {
        title: 'Displayed item not owned',
        guidance:
          'One showcase slot references an inventory item you no longer own (it may have been sold). Clear that showcase slot and save again.',
      }
    case 'invalid_office_layout':
      return {
        title: 'Invalid office layout',
        guidance:
          'A slot references an unknown theme, furniture piece or decor item for its slot. Reset changes or reselect the item.',
      }
    default:
      return {
        title: 'Could not save layout',
        guidance: errorMessage(error),
      }
  }
}

export function describeSlot(
  slot: OfficeSlotRef | null,
  catalog: OfficeCatalogView | undefined,
  layout: OfficeLayout | null,
): string {
  if (!slot) {
    return 'No slot selected'
  }
  switch (slot.kind) {
    case 'theme':
      return 'Theme'
    case 'furniture': {
      const itemId = layout?.furniture[slot.slot]
      const name = catalog?.furniture.find((item) => item.id === itemId)?.name
      return `${slot.slot[0].toUpperCase()}${slot.slot.slice(1)} · ${name ?? 'default'}`
    }
    case 'wall': {
      const id = layout?.wall[slot.index] ?? null
      const name = catalog?.decor.find((item) => item.id === id)?.name ?? 'empty'
      return `Wall ${slot.index + 1} · ${name}`
    }
    case 'floor': {
      const id = layout?.floor[slot.index] ?? null
      const name = catalog?.decor.find((item) => item.id === id)?.name ?? 'empty'
      return `Floor ${slot.index + 1} · ${name}`
    }
    case 'trophy': {
      const id = layout?.trophies[slot.index] ?? null
      const name = catalog?.decor.find((item) => item.id === id)?.name ?? 'empty'
      return `Trophy ${slot.index + 1} · ${name}`
    }
    case 'display': {
      const id = layout?.display[slot.index] ?? null
      return `Showcase ${slot.index + 1} · ${id ? 'item' : 'empty'}`
    }
    default:
      return 'Slot'
  }
}
