import type { ReactNode } from 'react'
import { Plus, Trophy } from 'lucide-react'

import type {
  OfficeCatalogView,
  OfficeDisplayView,
  OfficeLayout,
} from '../../api/types'
import type { OfficeSlotRef } from '../../lib/office'
import { cn } from '../../lib/cn'
import { itemDisplayName } from '../../lib/skuDisplay'
import { ItemImage } from '../ui/ItemImage'
import {
  decorIcon,
  officeSlotA11y,
  officeSlotClass,
  slotMatches,
  wallSlotLabel,
} from './officeSceneHelpers'

export interface OfficeCabinetProps {
  layout: OfficeLayout
  catalog: OfficeCatalogView
  displayItems: OfficeDisplayView[]
  resolveDisplayImage?: (view: OfficeDisplayView) => string | undefined
  editable: boolean
  selectedSlot: OfficeSlotRef | null
  onSelectSlot?: (slot: OfficeSlotRef) => void
}

export function OfficeCabinet({
  layout,
  catalog,
  displayItems,
  resolveDisplayImage,
  editable,
  selectedSlot,
  onSelectSlot,
}: OfficeCabinetProps) {
  const decorById = new Map(catalog.decor.map((item) => [item.id, item]))
  const displayBySlot = new Map(displayItems.map((item) => [item.slot_index, item]))
  const trophySlots = Array.from(
    { length: Math.max(catalog.slots.display, layout.trophies.length) },
    (_, index) => layout.trophies[index] ?? null,
  )
  const showcaseSlots = Array.from(
    { length: Math.max(catalog.slots.display, layout.display.length) },
    (_, index) => layout.display[index] ?? null,
  )

  return (
    <div className="absolute inset-y-2 right-2 z-20 flex w-[30%] flex-col gap-1.5 overflow-y-auto rounded-card border border-line-strong bg-hero-to/90 p-1.5 backdrop-blur-md sm:w-[25%]">
      <CabinetSection title="Trophies" count={trophySlots.length}>
        {trophySlots.map((itemId, index) => {
          const item = itemId ? decorById.get(itemId) : undefined
          const Icon = item ? decorIcon(item.id) : Trophy
          const ref: OfficeSlotRef = { kind: 'trophy', index }
          const label = `Trophy slot ${index + 1}: ${wallSlotLabel(itemId, decorById)}`
          const selected = slotMatches(selectedSlot, ref)
          return (
            <div
              key={`trophy-${index}`}
              {...officeSlotA11y(ref, label, editable, selected, onSelectSlot)}
              className={officeSlotClass(
                editable,
                selected,
                cn(
                  'flex aspect-square items-center justify-center overflow-hidden rounded-chip border',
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
          const resolvedName = resolved
            ? itemDisplayName({ name: resolved.name, sku: resolved.sku })
            : null
          const ref: OfficeSlotRef = { kind: 'display', index }
          const label = resolved
            ? `Display slot ${index + 1}: ${resolvedName}${resolved.stickers > 0 ? ` with ${resolved.stickers} stickers` : ''}`
            : `Display slot ${index + 1}: empty`
          const image = resolved ? resolveDisplayImage?.(resolved) : undefined
          const selected = slotMatches(selectedSlot, ref)
          return (
            <div
              key={`display-${index}`}
              {...officeSlotA11y(ref, label, editable, selected, onSelectSlot)}
              className={officeSlotClass(
                editable,
                selected,
                cn(
                  'relative flex aspect-square items-center justify-center overflow-hidden rounded-chip border',
                  resolved
                    ? 'border-lavender-dim/25 bg-gradient-to-b from-white/[0.07] to-black/30'
                    : 'border-dashed border-white/15 bg-white/[0.02]',
                ),
              )}
            >
              {resolved ? (
                image ? (
                  <ItemImage
                    image={image}
                    alt={resolvedName ?? ''}
                    className="size-full p-0.5"
                    imgClassName="max-h-full max-w-full"
                  />
                ) : (
                  <span className="px-0.5 text-center text-micro leading-tight font-semibold text-white/80 sm:text-micro">
                    {resolvedName?.slice(0, 18) ?? ''}
                  </span>
                )
              ) : (
                editable && <Plus className="size-3 text-white/25" aria-hidden />
              )}
              {resolved && resolved.stickers > 0 && (
                <span className="num absolute top-0.5 right-0.5 rounded bg-lavender-dim/80 px-0.5 text-micro font-bold text-on-accent">
                  +{resolved.stickers}
                </span>
              )}
              {resolved && item && <span className="sr-only">{resolvedName}</span>}
            </div>
          )
        })}
      </CabinetSection>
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
        <h3 className="font-display text-micro font-semibold tracking-[0.12em] text-text2 uppercase">
          {title}
        </h3>
        <span className="num text-micro text-text3">{count}</span>
      </div>
      <div className="grid grid-cols-4 gap-1">{children}</div>
    </section>
  )
}
