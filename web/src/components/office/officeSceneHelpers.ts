import type { CSSProperties, KeyboardEvent } from 'react'
import {
  Award,
  Boxes,
  Flag,
  Flower2,
  Frame,
  Globe2,
  Newspaper,
  Sparkles,
  Trophy,
  type LucideIcon,
} from 'lucide-react'

import type {
  OfficeCatalogItemView,
  OfficeCatalogView,
  OfficeLayout,
  OfficeThemeView,
} from '../../api/types'
import { cn } from '../../lib/cn'
import {
  FURNITURE_SLOTS,
  themeWallStyle,
  type FurnitureSlot,
  type OfficeSlotRef,
} from '../../lib/office'

export function decorIcon(id: string): LucideIcon {
  if (id.includes('gazette')) return Newspaper
  if (id.includes('banner')) return Flag
  if (id.includes('league') || id.includes('badge')) return Award
  if (id.includes('plant')) return Flower2
  if (id.includes('globe')) return Globe2
  if (id.includes('case')) return Boxes
  if (id.includes('cup') || id.includes('champion') || id.includes('trophy')) return Trophy
  if (id.includes('knife') || id.includes('stand')) return Sparkles
  if (id.includes('plaque') || id.includes('medal')) return Award
  if (id.includes('craft') || id.includes('pedestal')) return Sparkles
  return Frame
}

export function wallSlotLabel(
  itemId: string | null,
  lookup: Map<string, OfficeCatalogItemView>,
): string {
  if (!itemId) return 'empty'
  return lookup.get(itemId)?.name ?? itemId
}

export function slotMatches(selectedSlot: OfficeSlotRef | null, slot: OfficeSlotRef): boolean {
  if (!selectedSlot || selectedSlot.kind !== slot.kind) {
    return false
  }
  switch (slot.kind) {
    case 'furniture':
      return selectedSlot.kind === 'furniture' && selectedSlot.slot === slot.slot
    case 'wall':
      return selectedSlot.kind === 'wall' && selectedSlot.index === slot.index
    case 'floor':
      return selectedSlot.kind === 'floor' && selectedSlot.index === slot.index
    case 'trophy':
      return selectedSlot.kind === 'trophy' && selectedSlot.index === slot.index
    case 'display':
      return selectedSlot.kind === 'display' && selectedSlot.index === slot.index
    default:
      return false
  }
}

export function officeSlotClass(
  editable: boolean,
  selected: boolean,
  extra?: string,
): string {
  return cn(
    'relative rounded-[9px] transition-all duration-150',
    editable &&
      'cursor-pointer hover:ring-2 hover:ring-lavender-dim/50 focus-visible:z-30 focus-visible:ring-2 focus-visible:ring-lavender-dim',
    selected && 'z-30 ring-2 ring-lavender-dim ring-offset-1 ring-offset-[#100f14]',
    extra,
  )
}

export function officeSlotA11y(
  ref: OfficeSlotRef,
  label: string,
  editable: boolean,
  selected: boolean,
  onSelectSlot?: (slot: OfficeSlotRef) => void,
) {
  if (!editable) {
    return { title: label, 'aria-label': label, role: 'img' as const }
  }
  return {
    role: 'button' as const,
    tabIndex: 0,
    onClick: () => onSelectSlot?.(ref),
    onKeyDown: (event: KeyboardEvent<HTMLDivElement>) => {
      if (event.key === 'Enter' || event.key === ' ') {
        event.preventDefault()
        onSelectSlot?.(ref)
      }
    },
    'aria-label': label,
    'aria-pressed': selected,
    title: label,
  }
}

/** Helper used by desktop/mobile list views to name furniture slots. */
export function furnitureSlotEntries(
  layout: OfficeLayout,
  catalog: OfficeCatalogView,
): Array<{ slot: FurnitureSlot; label: string; itemName: string; color: string }> {
  const byId = new Map(catalog.furniture.map((item) => [item.id, item]))
  return FURNITURE_SLOTS.map((slot) => {
    const id = layout.furniture[slot]
    const item = id ? byId.get(id) : undefined
    return {
      slot,
      label: slot.charAt(0).toUpperCase() + slot.slice(1),
      itemName: item?.name ?? 'Default',
      color: item?.color ?? '#adaabb',
    }
  })
}

/** Styling helpers shared by theme cards in the sidebar. */
export function themeSwatchStyle(theme: OfficeThemeView | undefined): CSSProperties {
  const wall = themeWallStyle(theme)
  return { background: wall.background }
}
