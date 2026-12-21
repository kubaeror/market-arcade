/** Office edit-mode draft helpers (layout placement/clearing, no economic
 * logic). Layout validation and unlock enforcement stay server-side. */

import type {
  OfficeCatalogItemView,
  OfficeDisplayItem,
  OfficeLayout,
  OfficeThemeView,
  OfficeView,
} from '../api/types'

export const FURNITURE_SLOTS = [
  'desk',
  'chair',
  'shelf',
  'rug',
  'window',
  'lighting',
] as const

export type FurnitureSlot = (typeof FURNITURE_SLOTS)[number]

export type OfficeSlotRef =
  | { kind: 'theme' }
  | { kind: 'furniture'; slot: FurnitureSlot }
  | { kind: 'wall'; index: number }
  | { kind: 'floor'; index: number }
  | { kind: 'trophy'; index: number }
  | { kind: 'display'; index: number }

export function emptyOfficeLayout(): OfficeLayout {
  return {
    theme: 'theme_default',
    furniture: {},
    wall: [null, null, null, null],
    floor: [null, null, null, null],
    trophies: [null, null, null, null, null, null, null, null, null, null, null, null],
    display: [null, null, null, null, null, null, null, null, null, null, null, null],
  }
}

export function officeLayoutFromView(office: OfficeView): OfficeLayout {
  return {
    theme: office.theme,
    furniture: { ...office.furniture },
    wall: [...office.wall],
    floor: [...office.floor],
    trophies: [...office.trophies],
    display: [...office.display],
  }
}

function resizeSlots<T>(slots: Array<T | null>, size: number): Array<T | null> {
  const next: Array<T | null> = Array.from({ length: size }, (_, index) => slots[index] ?? null)
  return next
}

export function normalizeOfficeLayout(
  layout: OfficeLayout,
  counts: { wall: number; floor: number; display: number },
): OfficeLayout {
  return {
    theme: layout.theme,
    furniture: { ...layout.furniture },
    wall: resizeSlots(layout.wall, counts.wall),
    floor: resizeSlots(layout.floor, counts.floor),
    trophies: resizeSlots(layout.trophies, counts.display),
    display: resizeSlots(layout.display, counts.display),
  }
}

export function applyThemeToLayout(layout: OfficeLayout, themeId: string): OfficeLayout {
  return { ...layout, theme: themeId }
}

export function placeFurniture(
  layout: OfficeLayout,
  item: Pick<OfficeCatalogItemView, 'id' | 'slot'>,
): OfficeLayout {
  return {
    ...layout,
    furniture: { ...layout.furniture, [item.slot]: item.id },
  }
}

export function placeDecorAt(
  layout: OfficeLayout,
  kind: 'wall' | 'floor',
  index: number,
  itemId: string | null,
): OfficeLayout {
  const slots = [...layout[kind]]
  if (index < 0 || index >= slots.length) {
    return layout
  }
  slots[index] = itemId
  return { ...layout, [kind]: slots }
}

export function placeTrophyAt(
  layout: OfficeLayout,
  index: number,
  itemId: string | null,
): OfficeLayout {
  if (index < 0 || index >= layout.trophies.length) {
    return layout
  }
  const trophies = [...layout.trophies]
  trophies[index] = itemId
  return { ...layout, trophies }
}

export function placeDisplayAt(
  layout: OfficeLayout,
  index: number,
  item: OfficeDisplayItem | null,
): OfficeLayout {
  if (index < 0 || index >= layout.display.length) {
    return layout
  }
  const display = [...layout.display]
  display[index] = item
  return { ...layout, display }
}

export function clearSlot(layout: OfficeLayout, slot: OfficeSlotRef): OfficeLayout {
  switch (slot.kind) {
    case 'theme':
      return layout
    case 'furniture': {
      const furniture = { ...layout.furniture }
      delete furniture[slot.slot]
      return { ...layout, furniture }
    }
    case 'wall':
      return placeDecorAt(layout, 'wall', slot.index, null)
    case 'floor':
      return placeDecorAt(layout, 'floor', slot.index, null)
    case 'trophy':
      return placeTrophyAt(layout, slot.index, null)
    case 'display':
      return placeDisplayAt(layout, slot.index, null)
    default:
      return layout
  }
}

export function layoutsEqual(a: OfficeLayout, b: OfficeLayout): boolean {
  return JSON.stringify(normalizeComparable(a)) === JSON.stringify(normalizeComparable(b))
}

function normalizeComparable(layout: OfficeLayout) {
  const furnitureKeys = Object.keys(layout.furniture).sort()
  return {
    theme: layout.theme,
    furniture: furnitureKeys.map((key) => [key, layout.furniture[key]]),
    wall: layout.wall,
    floor: layout.floor,
    trophies: layout.trophies,
    display: layout.display,
  }
}

export function themeWallStyle(theme: OfficeThemeView | undefined): {
  background: string
  pattern: string
} {
  const wall = (theme?.wall ?? {}) as Record<string, unknown>
  const primary = typeof wall.primary === 'string' ? wall.primary : '#3d3229'
  const accent = typeof wall.accent === 'string' ? wall.accent : '#c9a227'
  const style = typeof wall.style === 'string' ? wall.style : 'brick'
  if (style === 'marble') {
    return {
      background: `linear-gradient(135deg, ${primary} 0%, #d8dde4 38%, ${primary} 62%, ${accent}22 100%)`,
      pattern: 'marble',
    }
  }
  if (style === 'gallery') {
    return {
      background: `linear-gradient(180deg, ${primary} 0%, #17151d 70%, ${accent}22 100%)`,
      pattern: 'gallery',
    }
  }
  if (style === 'panel') {
    return {
      background: `repeating-linear-gradient(90deg, ${primary} 0 42px, ${accent}12 42px 44px)`,
      pattern: 'panel',
    }
  }
  return {
    background: `linear-gradient(180deg, ${primary} 0%, #1c1612 75%, ${accent}18 100%)`,
    pattern: 'brick',
  }
}

export function themeFloorStyle(theme: OfficeThemeView | undefined): {
  background: string
  color: string
  style: string
} {
  const floor = (theme?.floor ?? {}) as Record<string, unknown>
  const color = typeof floor.color === 'string' ? floor.color : '#5a4432'
  const style = typeof floor.style === 'string' ? floor.style : 'oak_planks'
  if (style === 'marble' || style === 'concrete') {
    return {
      background: `linear-gradient(180deg, ${color} 0%, #15171c 100%)`,
      color,
      style,
    }
  }
  return {
    background:
      style === 'oak_planks'
        ? `repeating-linear-gradient(90deg, ${color} 0 46px, #00000033 46px 48px), linear-gradient(180deg, ${color} 0%, #1d1510 100%)`
        : `linear-gradient(180deg, ${color} 0%, #15171c 100%)`,
    color,
    style,
  }
}
