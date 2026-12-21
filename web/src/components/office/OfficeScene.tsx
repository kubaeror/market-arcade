import type { CSSProperties, KeyboardEvent, ReactNode } from 'react'
import {
  Award,
  Boxes,
  Flag,
  Flower2,
  Frame,
  Globe2,
  Image as ImageIcon,
  Lamp,
  Newspaper,
  Plus,
  Sparkles,
  Trophy,
  type LucideIcon,
} from 'lucide-react'

import type {
  OfficeCatalogItemView,
  OfficeCatalogView,
  OfficeDisplayView,
  OfficeLayout,
  OfficeSlots,
  OfficeThemeView,
} from '../../api/types'
import { cn } from '../../lib/cn'
import {
  FURNITURE_SLOTS,
  themeFloorStyle,
  themeWallStyle,
  type FurnitureSlot,
  type OfficeSlotRef,
} from '../../lib/office'
import { ItemImage } from '../ui/ItemImage'

export interface OfficeSceneProps {
  layout: OfficeLayout
  catalog: OfficeCatalogView
  displayItems: OfficeDisplayView[]
  resolveDisplayImage?: (view: OfficeDisplayView) => string | undefined
  editable?: boolean
  selectedSlot?: OfficeSlotRef | null
  onSelectSlot?: (slot: OfficeSlotRef) => void
  className?: string
}

function decorIcon(id: string): LucideIcon {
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

function wallSlotLabel(itemId: string | null, lookup: Map<string, OfficeCatalogItemView>): string {
  if (!itemId) return 'empty'
  return lookup.get(itemId)?.name ?? itemId
}

export function OfficeScene({
  layout,
  catalog,
  displayItems,
  resolveDisplayImage,
  editable = false,
  selectedSlot = null,
  onSelectSlot,
  className,
}: OfficeSceneProps) {
  const theme = catalog.themes.find((entry) => entry.id === layout.theme) ?? catalog.themes[0]
  const wallStyle = themeWallStyle(theme)
  const floorStyle = themeFloorStyle(theme)
  const furnitureById = new Map(catalog.furniture.map((item) => [item.id, item]))
  const decorById = new Map(catalog.decor.map((item) => [item.id, item]))
  const displayBySlot = new Map(displayItems.map((item) => [item.slot_index, item]))
  const slots: OfficeSlots = catalog.slots
  const wallSlots = Array.from({ length: Math.max(slots.wall, layout.wall.length) }, (_, index) => layout.wall[index] ?? null)
  const floorSlots = Array.from(
    { length: Math.max(slots.desk_floor, layout.floor.length) },
    (_, index) => layout.floor[index] ?? null,
  )
  const trophySlots = Array.from(
    { length: Math.max(slots.display, layout.trophies.length) },
    (_, index) => layout.trophies[index] ?? null,
  )
  const showcaseSlots = Array.from(
    { length: Math.max(slots.display, layout.display.length) },
    (_, index) => layout.display[index] ?? null,
  )

  const furnitureItem = (slot: FurnitureSlot): OfficeCatalogItemView | undefined => {
    const id = layout.furniture[slot]
    return id ? furnitureById.get(id) : undefined
  }
  const furnitureColor = (slot: FurnitureSlot, fallback: string): string =>
    furnitureItem(slot)?.color ?? fallback
  const furnitureName = (slot: FurnitureSlot): string =>
    furnitureItem(slot)?.name ?? 'Default'

  const isSelected = (slot: OfficeSlotRef): boolean => {
    if (!selectedSlot || selectedSlot.kind !== slot.kind) return false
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

  const slotClass = (ref: OfficeSlotRef, extra?: string) =>
    cn(
      'relative rounded-[9px] transition-all duration-150',
      editable &&
        'cursor-pointer hover:ring-2 hover:ring-cyan/50 focus-visible:z-30 focus-visible:ring-2 focus-visible:ring-cyan',
      isSelected(ref) && 'z-30 ring-2 ring-cyan ring-offset-1 ring-offset-[#0b0e12]',
      extra,
    )

  const slotA11y = (ref: OfficeSlotRef, label: string) =>
    editable
      ? {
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
          'aria-pressed': isSelected(ref),
          title: label,
        }
      : { title: label, 'aria-label': label, role: 'img' as const }

  return (
    <div
      className={cn(
        'relative isolate overflow-hidden rounded-panel border border-line bg-bg shadow-card select-none',
        className,
      )}
      style={{ aspectRatio: '16 / 9' }}
    >
      {/* Left room */}
      <div className="absolute inset-y-0 left-0 right-[32%] overflow-hidden sm:right-[27%]">
        <div className="absolute inset-0" style={{ background: wallStyle.background }} />
        {wallStyle.pattern === 'brick' && (
          <div
            aria-hidden
            className="pointer-events-none absolute inset-0 opacity-25"
            style={{
              backgroundImage:
                'repeating-linear-gradient(0deg, rgba(0,0,0,0.35) 0 1px, transparent 1px 22px), repeating-linear-gradient(90deg, rgba(0,0,0,0.28) 0 1px, transparent 1px 46px)',
            }}
          />
        )}
        {wallStyle.pattern === 'marble' && (
          <div
            aria-hidden
            className="pointer-events-none absolute inset-0 opacity-30"
            style={{
              backgroundImage:
                'repeating-linear-gradient(115deg, transparent 0 26px, rgba(255,255,255,0.55) 28px, transparent 32px 70px)',
            }}
          />
        )}
        {wallStyle.pattern === 'gallery' && (
          <div
            aria-hidden
            className="pointer-events-none absolute inset-0 opacity-40"
            style={{
              backgroundImage:
                'repeating-linear-gradient(90deg, rgba(255,255,255,0.25) 0 1px, transparent 1px 42px)',
            }}
          />
        )}
        {wallStyle.pattern === 'panel' && (
          <div
            aria-hidden
            className="pointer-events-none absolute inset-0 opacity-30"
            style={{
              backgroundImage:
                'repeating-linear-gradient(0deg, rgba(0,0,0,0.35) 0 1px, transparent 1px 26px)',
            }}
          />
        )}

        {/* Lighting glow */}
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0 opacity-70"
          style={{
            background: `radial-gradient(60% 45% at 54% 0%, ${furnitureColor('lighting', '#f5c451')}55, transparent 70%)`,
          }}
        />
        <button
          type={editable ? 'button' : undefined}
          onClick={editable ? () => onSelectSlot?.({ kind: 'furniture', slot: 'lighting' }) : undefined}
          aria-label={`Lighting: ${furnitureName('lighting')}`}
          aria-pressed={editable ? isSelected({ kind: 'furniture', slot: 'lighting' }) : undefined}
          title={`Lighting: ${furnitureName('lighting')}`}
          tabIndex={editable ? 0 : -1}
          className={slotClass(
            { kind: 'furniture', slot: 'lighting' },
            'absolute top-[3%] right-[3%] z-20 flex size-8 items-center justify-center rounded-full border border-white/15 bg-black/30 backdrop-blur-sm',
          )}
          style={{ color: furnitureColor('lighting', '#f5c451') }}
        >
          <Lamp className="size-4" aria-hidden />
        </button>

        {/* Window */}
        <div
          {...slotA11y(
            { kind: 'furniture', slot: 'window' },
            `Window: ${furnitureName('window')}`,
          )}
          className={slotClass(
            { kind: 'furniture', slot: 'window' },
            'absolute top-[8%] left-[5%] flex h-[28%] w-[21%] overflow-hidden rounded-t-[10px] border-2 border-black/30 bg-[#0f1b2d] shadow-inner',
          )}
          style={{
            background: `linear-gradient(180deg, ${furnitureColor('window', '#2e5d8f')} 0%, #0d1626 68%, #1c2b3d 100%)`,
          }}
        >
          <svg viewBox="0 0 120 80" className="absolute inset-0 h-full w-full" aria-hidden>
            <circle cx="86" cy="18" r="9" fill="#f8e7a1" opacity="0.55" />
            <path d="M0 62 L14 46 L26 58 L40 36 L56 60 L70 44 L86 58 L102 40 L120 60 L120 80 L0 80 Z" fill="#050a12" opacity="0.82" />
            <path d="M10 68 L22 52 L34 64 L48 46 L60 66 L78 52 L94 66 L110 50 L120 66 L120 80 L0 80 Z" fill="#020509" opacity="0.85" />
            <g fill="#ffd77a" opacity="0.65">
              <rect x="16" y="60" width="3" height="3" />
              <rect x="44" y="54" width="3" height="3" />
              <rect x="72" y="58" width="3" height="3" />
              <rect x="98" y="56" width="3" height="3" />
            </g>
          </svg>
          {layout.furniture.window === 'window_blinds' && (
            <div
              aria-hidden
              className="absolute inset-0"
              style={{
                background:
                  'repeating-linear-gradient(180deg, rgba(36,31,28,0.92) 0 7px, rgba(120,105,92,0.55) 7px 9px)',
              }}
            />
          )}
          <span className="absolute inset-x-0 top-1/2 h-[2px] bg-black/40" aria-hidden />
          <span className="absolute inset-y-0 left-1/2 w-[2px] bg-black/40" aria-hidden />
        </div>

        {/* Wall decor slots (4) */}
        {wallSlots.map((itemId, index) => {
          const item = itemId ? decorById.get(itemId) : undefined
          const Icon = item ? decorIcon(item.id) : ImageIcon
          const ref: OfficeSlotRef = { kind: 'wall', index }
          const label = `Wall slot ${index + 1}: ${wallSlotLabel(itemId, decorById)}`
          const left = 30 + index * 15.5
          return (
            <div
              key={`wall-${index}`}
              {...slotA11y(ref, label)}
              className={slotClass(
                ref,
                cn(
                  'absolute top-[9%] z-10 flex w-[13%] -translate-x-1/2 flex-col items-center justify-center gap-0.5 overflow-hidden border bg-black/25 p-1',
                  item
                    ? 'border-white/25 shadow-card'
                    : 'border-dashed border-white/20 opacity-70',
                ),
              )}
              style={{ left: `${left}%`, height: '23%' }}
            >
              {item ? (
                <>
                  <span
                    aria-hidden
                    className="absolute inset-0 opacity-25"
                    style={{
                      background: `radial-gradient(80% 80% at 50% 30%, ${item.color}, transparent 72%)`,
                    }}
                  />
                  <Icon className="relative size-4 sm:size-5" style={{ color: item.color }} aria-hidden />
                  <span className="relative line-clamp-2 text-center text-[7px] leading-tight font-semibold text-white/85 sm:text-[8px]">
                    {item.name}
                  </span>
                </>
              ) : (
                <Plus className="size-3.5 text-white/40" aria-hidden />
              )}
            </div>
          )
        })}

        {/* Floor */}
        <div
          className="absolute inset-x-0 bottom-0 h-[27%]"
          style={{ background: floorStyle.background }}
        >
          <div
            aria-hidden
            className="absolute inset-x-0 top-0 h-px bg-white/15"
          />
        </div>

        {/* Shelf furniture piece */}
        <div
          {...slotA11y(
            { kind: 'furniture', slot: 'shelf' },
            `Shelf: ${furnitureName('shelf')}`,
          )}
          className={slotClass(
            { kind: 'furniture', slot: 'shelf' },
            'absolute bottom-[23%] left-[2%] z-10 h-[31%] w-[12%] rounded-t-md border border-black/30 shadow-card',
          )}
          style={{
            background: `linear-gradient(180deg, ${furnitureColor('shelf', '#5a4432')} 0%, #1a130e 100%)`,
          }}
        >
          <span aria-hidden className="absolute inset-x-1 top-1/3 h-px bg-black/45" />
          <span aria-hidden className="absolute inset-x-1 top-2/3 h-px bg-black/45" />
          <span aria-hidden className="absolute top-[12%] left-1/2 size-1.5 -translate-x-1/2 rounded-full bg-gold/60" />
          <span aria-hidden className="absolute top-[45%] left-1/2 size-1.5 -translate-x-1/2 rounded-full bg-cyan/60" />
        </div>

        {/* Rug */}
        <div
          {...slotA11y({ kind: 'furniture', slot: 'rug' }, `Rug: ${furnitureName('rug')}`)}
          className={slotClass(
            { kind: 'furniture', slot: 'rug' },
            'absolute bottom-[3%] left-[16%] z-[5] h-[13%] w-[54%] rounded-[50%] border border-white/10 opacity-90',
          )}
          style={{
            background: `radial-gradient(ellipse at center, ${furnitureColor('rug', '#3b3b40')} 0%, ${furnitureColor('rug', '#3b3b40')}bb 55%, #0b0e12 100%)`,
          }}
        />

        {/* Desk */}
        <div
          {...slotA11y({ kind: 'furniture', slot: 'desk' }, `Desk: ${furnitureName('desk')}`)}
          className={slotClass(
            { kind: 'furniture', slot: 'desk' },
            'absolute bottom-[22%] left-[25%] z-10 h-[15%] w-[42%] rounded-md border border-black/35 shadow-card',
          )}
          style={{
            background: `linear-gradient(180deg, ${furnitureColor('desk', '#6c7480')} 0%, #15110d 100%)`,
          }}
        >
          <span
            aria-hidden
            className="absolute inset-x-[4%] -top-[14%] h-[22%] rounded-sm bg-white/20"
            style={{ backgroundColor: `${furnitureColor('desk', '#6c7480')}cc` }}
          />
          <span
            aria-hidden
            className="absolute top-[8%] right-[6%] h-[70%] w-[3%] rounded-sm bg-black/40"
          />
        </div>

        {/* Chair */}
        <div
          {...slotA11y({ kind: 'furniture', slot: 'chair' }, `Chair: ${furnitureName('chair')}`)}
          className={slotClass(
            { kind: 'furniture', slot: 'chair' },
            'absolute bottom-[7%] left-[33%] z-[12] h-[20%] w-[15%] rounded-t-2xl border border-black/35 shadow-card',
          )}
          style={{
            background: `linear-gradient(180deg, ${furnitureColor('chair', '#3d3229')} 0%, #120e0a 100%)`,
          }}
        >
          <span aria-hidden className="absolute inset-x-[12%] top-[30%] h-px bg-white/15" />
          <span aria-hidden className="absolute -bottom-[8%] left-[12%] h-[18%] w-[12%] rounded-b bg-black/60" />
          <span aria-hidden className="absolute -bottom-[8%] right-[12%] h-[18%] w-[12%] rounded-b bg-black/60" />
        </div>

        {/* Floor decor slots */}
        {floorSlots.map((itemId, index) => {
          const item = itemId ? decorById.get(itemId) : undefined
          const Icon = item ? decorIcon(item.id) : ImageIcon
          const ref: OfficeSlotRef = { kind: 'floor', index }
          const label = `Floor slot ${index + 1}: ${wallSlotLabel(itemId, decorById)}`
          const left = [5, 29, 67, 88][index] ?? 5
          return (
            <div
              key={`floor-${index}`}
              {...slotA11y(ref, label)}
              className={slotClass(
                ref,
                cn(
                  'absolute bottom-[2%] z-20 flex aspect-square w-[9%] -translate-x-1/2 items-center justify-center gap-0.5 rounded-lg border',
                  item
                    ? 'border-white/25 bg-black/35 shadow-card'
                    : 'border-dashed border-white/25 bg-black/20',
                ),
              )}
              style={{ left: `${left}%` }}
            >
              {item ? (
                <>
                  <span
                    aria-hidden
                    className="absolute inset-0 rounded-lg opacity-30"
                    style={{
                      background: `radial-gradient(circle at 50% 40%, ${item.color}, transparent 75%)`,
                    }}
                  />
                  <Icon className="relative size-3.5 sm:size-4" style={{ color: item.color }} aria-hidden />
                  <span className="sr-only">{item.name}</span>
                </>
              ) : (
                <Plus className="size-3 text-white/35" aria-hidden />
              )}
            </div>
          )
        })}

        {/* Theme label */}
        <div className="pointer-events-none absolute bottom-[2%] left-[2%] z-30 rounded-full border border-white/10 bg-black/45 px-2 py-0.5 text-[9px] text-white/70 backdrop-blur-sm">
          {theme?.name ?? layout.theme}
        </div>
      </div>

      {/* Right cabinet: Trophies + Showcase */}
      <div className="absolute inset-y-2 right-2 z-20 flex w-[30%] flex-col gap-1.5 overflow-y-auto rounded-card border border-line-strong bg-[#0d1117]/88 p-1.5 backdrop-blur-md sm:w-[25%]">
        <CabinetSection title="Trophies" count={trophySlots.length}>
          {trophySlots.map((itemId, index) => {
            const item = itemId ? decorById.get(itemId) : undefined
            const Icon = item ? decorIcon(item.id) : Trophy
            const ref: OfficeSlotRef = { kind: 'trophy', index }
            const label = `Trophy slot ${index + 1}: ${wallSlotLabel(itemId, decorById)}`
            return (
              <div
                key={`trophy-${index}`}
                {...slotA11y(ref, label)}
                className={slotClass(
                  ref,
                  cn(
                    'flex aspect-square items-center justify-center overflow-hidden rounded-md border',
                    item
                      ? 'border-white/20 bg-white/[0.04]'
                      : 'border-dashed border-white/15 bg-white/[0.02]',
                  ),
                )}
              >
                {item ? (
                  <span
                    className="flex size-full items-center justify-center"
                    style={{ background: `radial-gradient(circle, ${item.color}33, transparent 75%)` }}
                  >
                    <Icon className="size-3.5 sm:size-4" style={{ color: item.color }} aria-hidden />
                  </span>
                ) : (
                  editable && <Plus className="size-3 text-white/25" aria-hidden />
                )}
              </div>
            )
          })}
        </CabinetSection>

        <CabinetSection title="Showcase" count={showcaseSlots.length}>
          {showcaseSlots.map((item, index) => {
            const resolved = displayBySlot.get(index)
            const ref: OfficeSlotRef = { kind: 'display', index }
            const label = resolved
              ? `Display slot ${index + 1}: ${resolved.name}${resolved.stickers > 0 ? ` with ${resolved.stickers} stickers` : ''}`
              : `Display slot ${index + 1}: empty`
            const image = resolved ? resolveDisplayImage?.(resolved) : undefined
            return (
              <div
                key={`display-${index}`}
                {...slotA11y(ref, label)}
                className={slotClass(
                  ref,
                  cn(
                    'relative flex aspect-square items-center justify-center overflow-hidden rounded-md border',
                    resolved
                      ? 'border-cyan/25 bg-gradient-to-b from-white/[0.07] to-black/30'
                      : 'border-dashed border-white/15 bg-white/[0.02]',
                  ),
                )}
              >
                {resolved ? (
                  image ? (
                    <ItemImage
                      image={image}
                      alt={resolved.name}
                      className="size-full p-0.5"
                      imgClassName="max-h-full max-w-full"
                    />
                  ) : (
                    <span className="px-0.5 text-center text-[7px] leading-tight font-semibold text-white/80 sm:text-[8px]">
                      {resolved.name.slice(0, 18)}
                    </span>
                  )
                ) : (
                  editable && <Plus className="size-3 text-white/25" aria-hidden />
                )}
                {resolved && resolved.stickers > 0 && (
                  <span className="num absolute top-0.5 right-0.5 rounded bg-cyan/80 px-0.5 text-[7px] font-bold text-[#04211f]">
                    +{resolved.stickers}
                  </span>
                )}
                {resolved && item && (
                  <span className="sr-only">{resolved.sku}</span>
                )}
              </div>
            )
          })}
        </CabinetSection>
      </div>
    </div>
  )
}

function CabinetSection({
  title,
  count,
  children,
}: {
  title: string
  count: number
  children: ReactNode
}) {
  return (
    <section>
      <div className="mb-1 flex items-center justify-between gap-1 px-0.5">
        <h3 className="font-display text-[9px] font-semibold tracking-[0.12em] text-text2 uppercase">
          {title}
        </h3>
        <span className="num text-[8px] text-text3">{count}</span>
      </div>
      <div className="grid grid-cols-4 gap-1">{children}</div>
    </section>
  )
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
      color: item?.color ?? '#667085',
    }
  })
}

/** Styling helpers shared by theme cards in the sidebar. */
export function themeSwatchStyle(theme: OfficeThemeView | undefined): CSSProperties {
  const wall = themeWallStyle(theme)
  return { background: wall.background }
}
