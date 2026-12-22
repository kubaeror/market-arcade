import { useMemo, useState } from 'react'
import { Lock, Sparkles, X } from 'lucide-react'

import type {
  InventoryItem,
  OfficeCatalogItemView,
  OfficeCatalogView,
  OfficeLayout,
} from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { FURNITURE_SLOTS, type OfficeSlotRef } from '../../lib/office'
import { Badge } from '../ui/Badge'
import { SearchInput } from '../ui/SearchInput'
import { Tabs } from '../ui/Tabs'
import { ItemImage } from '../ui/ItemImage'
import { themeSwatchStyle } from './officeSceneHelpers'

export type OfficeSidebarTab = 'themes' | 'furniture' | 'decor' | 'showcase'

const OFFICE_SIDEBAR_TABS: Array<{ id: OfficeSidebarTab; label: string }> = [
  { id: 'themes', label: 'Themes' },
  { id: 'furniture', label: 'Furniture' },
  { id: 'decor', label: 'Decor' },
  { id: 'showcase', label: 'Trophies & Showcase' },
]

export interface OfficeSidebarProps {
  catalog: OfficeCatalogView
  layout: OfficeLayout
  tab: OfficeSidebarTab
  onTabChange: (tab: OfficeSidebarTab) => void
  selectedSlot: OfficeSlotRef | null
  onSelectSlot: (slot: OfficeSlotRef | null) => void
  selectedSlotLabel: string
  onTheme: (themeId: string) => void
  onFurniture: (item: OfficeCatalogItemView) => void
  onDecor: (item: OfficeCatalogItemView) => void
  onTrophy: (item: OfficeCatalogItemView) => void
  onShowcaseItem: (item: InventoryItem) => void
  onClearSlot: () => void
  inventoryItems: InventoryItem[]
}

function ItemCard({
  item,
  active,
  onClick,
}: {
  item: OfficeCatalogItemView
  active?: boolean
  onClick: () => void
}) {
  return (
    <button
      type="button"
      disabled={!item.unlocked}
      onClick={onClick}
      aria-pressed={active}
      title={item.unlocked ? item.description : `Locked — ${item.unlock_description}`}
      className={cn(
        'w-full rounded-card border p-2.5 text-left transition-colors',
        item.unlocked
          ? active
            ? 'border-lavender-dim/50 bg-lavender-dim/[0.07]'
            : 'border-line bg-bg/40 hover:border-line-strong hover:bg-white/[0.03]'
          : 'cursor-not-allowed border-line/60 bg-bg/20 opacity-70',
      )}
    >
      <div className="flex items-start gap-2">
        <span
          aria-hidden
          className="mt-0.5 size-5 shrink-0 rounded-md border border-white/15"
          style={{
            background: `linear-gradient(135deg, ${item.color} 0%, ${item.color}66 100%)`,
          }}
        />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-1.5">
            <p className="truncate font-display text-xs font-semibold text-text">{item.name}</p>
            {item.unlocked ? (
              <Badge tone="profit" className="px-1.5 py-0 text-[9px]">
                Owned
              </Badge>
            ) : (
              <Lock className="size-3 shrink-0 text-text3" aria-hidden />
            )}
          </div>
          <p className="mt-0.5 line-clamp-2 text-[10px] leading-snug text-text3">
            {item.unlocked ? item.description : `Unlock: ${item.unlock_description}`}
          </p>
        </div>
      </div>
    </button>
  )
}

export function OfficeSidebar({
  catalog,
  layout,
  tab,
  onTabChange,
  selectedSlot,
  onSelectSlot,
  selectedSlotLabel,
  onTheme,
  onFurniture,
  onDecor,
  onTrophy,
  onShowcaseItem,
  onClearSlot,
  inventoryItems,
}: OfficeSidebarProps) {
  const [inventorySearch, setInventorySearch] = useState('')
  const decorWalls = useMemo(
    () => catalog.decor.filter((item) => item.slot === 'wall'),
    [catalog.decor],
  )
  const decorFloors = useMemo(
    () => catalog.decor.filter((item) => item.slot === 'floor'),
    [catalog.decor],
  )
  const trophies = useMemo(
    () => catalog.decor.filter((item) => item.slot === 'display'),
    [catalog.decor],
  )
  const filteredInventory = useMemo(() => {
    const needle = inventorySearch.trim().toLowerCase()
    return [...inventoryItems]
      .filter((item) => {
        if (!needle) return true
        return `${item.name} ${item.sku} ${item.category_name}`.toLowerCase().includes(needle)
      })
      .sort((a, b) => b.value_cents - a.value_cents)
  }, [inventoryItems, inventorySearch])

  const activeWallSlot =
    selectedSlot?.kind === 'wall' ? selectedSlot.index : undefined
  const activeFloorSlot =
    selectedSlot?.kind === 'floor' ? selectedSlot.index : undefined
  const activeTrophySlot =
    selectedSlot?.kind === 'trophy' ? selectedSlot.index : undefined
  const activeDisplaySlot =
    selectedSlot?.kind === 'display' ? selectedSlot.index : undefined

  return (
    <section className="panel-surface flex min-h-0 flex-col overflow-hidden lg:max-h-[720px]">
      <header className="border-b border-line px-4 py-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="font-display text-sm font-semibold text-text">Edit office</h2>
            <p className="text-[11px] text-text3">
              Select a slot in the scene, then pick an item. No drag required.
            </p>
          </div>
          <div className="flex items-center gap-1.5">
            <Badge tone={selectedSlot ? 'lavender-dim' : 'neutral'} mono>
              {selectedSlotLabel}
            </Badge>
            <button
              type="button"
              onClick={onClearSlot}
              disabled={!selectedSlot || selectedSlot.kind === 'theme'}
              className="inline-flex h-7 items-center gap-1 rounded-lg border border-line px-2 text-[10px] font-medium text-text2 transition-colors hover:border-loss/40 hover:text-loss disabled:pointer-events-none disabled:opacity-35"
              title="Clear the selected slot"
            >
              <X className="size-3" aria-hidden /> Clear slot
            </button>
            {selectedSlot && (
              <button
                type="button"
                onClick={() => onSelectSlot(null)}
                className="text-[10px] text-text3 hover:text-text"
              >
                Deselect
              </button>
            )}
          </div>
        </div>
        <Tabs
          ariaLabel="Office catalog categories"
          className="mt-3"
          size="sm"
          value={tab}
          onChange={onTabChange}
          items={OFFICE_SIDEBAR_TABS.map((entry) => ({ id: entry.id, label: entry.label }))}
        />
      </header>

      <div className="min-h-0 flex-1 overflow-y-auto p-3">
        {tab === 'themes' && (
          <div className="grid gap-2 sm:grid-cols-2">
            {catalog.themes.map((theme) => {
              const active = layout.theme === theme.id
              return (
                <button
                  key={theme.id}
                  type="button"
                  disabled={!theme.unlocked}
                  onClick={() => onTheme(theme.id)}
                  aria-pressed={active}
                  title={theme.unlocked ? theme.description : `Locked — ${theme.unlock_description}`}
                  className={cn(
                    'rounded-card border p-2.5 text-left transition-colors',
                    theme.unlocked
                      ? active
                        ? 'border-lavender/50 bg-lavender/[0.06]'
                        : 'border-line bg-bg/40 hover:border-line-strong'
                      : 'cursor-not-allowed border-line/60 bg-bg/20 opacity-70',
                  )}
                >
                  <div
                    aria-hidden
                    className="mb-2 h-12 w-full rounded-lg border border-white/10"
                    style={themeSwatchStyle(theme)}
                  />
                  <div className="flex items-center justify-between gap-1.5">
                    <p className="truncate font-display text-xs font-semibold text-text">
                      {theme.name}
                    </p>
                    {theme.unlocked ? (
                      active ? (
                        <Badge tone="lavender" className="px-1.5 py-0 text-[9px]">
                          Active
                        </Badge>
                      ) : (
                        <Badge tone="profit" className="px-1.5 py-0 text-[9px]">
                          Owned
                        </Badge>
                      )
                    ) : (
                      <Lock className="size-3 shrink-0 text-text3" aria-hidden />
                    )}
                  </div>
                  <p className="mt-0.5 line-clamp-2 text-[10px] leading-snug text-text3">
                    {theme.unlocked ? theme.description : `Unlock: ${theme.unlock_description}`}
                  </p>
                </button>
              )
            })}
          </div>
        )}

        {tab === 'furniture' &&
          FURNITURE_SLOTS.map((slot) => {
            const items = catalog.furniture
              .filter((item) => item.slot === slot)
              .sort((a, b) => Number(b.unlocked) - Number(a.unlocked))
            if (items.length === 0) {
              return null
            }
            return (
              <div key={slot} className="mb-4 last:mb-0">
                <div className="mb-1.5 flex items-center justify-between gap-2">
                  <h3 className="text-[10px] font-semibold tracking-[0.12em] text-text3 uppercase">
                    {slot}
                  </h3>
                </div>
                <div className="grid gap-2 sm:grid-cols-2">
                  {items.map((item) => (
                    <ItemCard
                      key={item.id}
                      item={item}
                      active={layout.furniture[slot] === item.id}
                      onClick={() => onFurniture(item)}
                    />
                  ))}
                </div>
              </div>
            )
          })}

        {tab === 'decor' && (
          <>
            <div className="mb-4">
              <h3 className="mb-1.5 text-[10px] font-semibold tracking-[0.12em] text-text3 uppercase">
                Wall pieces {activeWallSlot != null ? `· placing into wall slot ${activeWallSlot + 1}` : ''}
              </h3>
              <div className="grid gap-2 sm:grid-cols-2">
                {decorWalls.map((item) => (
                  <ItemCard
                    key={item.id}
                    item={item}
                    active={layout.wall.includes(item.id)}
                    onClick={() => onDecor(item)}
                  />
                ))}
              </div>
            </div>
            <div>
              <h3 className="mb-1.5 text-[10px] font-semibold tracking-[0.12em] text-text3 uppercase">
                Floor pieces {activeFloorSlot != null ? `· placing into floor slot ${activeFloorSlot + 1}` : ''}
              </h3>
              <div className="grid gap-2 sm:grid-cols-2">
                {decorFloors.map((item) => (
                  <ItemCard
                    key={item.id}
                    item={item}
                    active={layout.floor.includes(item.id)}
                    onClick={() => onDecor(item)}
                  />
                ))}
              </div>
            </div>
          </>
        )}

        {tab === 'showcase' && (
          <div className="space-y-4">
            <div>
              <h3 className="mb-1.5 text-[10px] font-semibold tracking-[0.12em] text-text3 uppercase">
                Trophies {activeTrophySlot != null ? `· placing into trophy slot ${activeTrophySlot + 1}` : ''}
              </h3>
              <div className="grid gap-2 sm:grid-cols-2">
                {trophies.map((item) => (
                  <ItemCard
                    key={item.id}
                    item={item}
                    active={layout.trophies.includes(item.id)}
                    onClick={() => onTrophy(item)}
                  />
                ))}
              </div>
            </div>
            <div>
              <div className="mb-1.5 flex flex-wrap items-center justify-between gap-2">
                <h3 className="text-[10px] font-semibold tracking-[0.12em] text-text3 uppercase">
                  Showcase inventory {activeDisplaySlot != null ? `· placing into display slot ${activeDisplaySlot + 1}` : ''}
                </h3>
                <Badge tone="lavender-dim" className="gap-1">
                  <Sparkles className="size-2.5" aria-hidden /> {inventoryItems.length} owned
                </Badge>
              </div>
              <SearchInput
                value={inventorySearch}
                onChange={setInventorySearch}
                placeholder="Search owned items…"
                inputSize="sm"
                containerClassName="mb-2"
              />
              {filteredInventory.length === 0 ? (
                <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                  {inventoryItems.length === 0
                    ? 'Your inventory is empty. Buy items on the Market or VAULT730 to display them here.'
                    : 'No owned items match that search.'}
                </p>
              ) : (
                <ul className="max-h-[340px] space-y-1.5 overflow-y-auto pr-1">
                  {filteredInventory.map((item) => {
                    const active = layout.display.some((slot) => slot?.id === (item.instance_id ?? item.stack_id ?? item.id))
                    const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku, base_id: item.base_id })
                    return (
                      <li key={`${item.kind}:${item.id}`}>
                        <button
                          type="button"
                          onClick={() => onShowcaseItem(item)}
                          aria-pressed={active}
                          className={cn(
                            'flex w-full items-center gap-2.5 rounded-card border p-2 text-left transition-colors',
                            active
                              ? 'border-lavender-dim/45 bg-lavender-dim/[0.06]'
                              : 'border-line bg-bg/40 hover:border-line-strong',
                          )}
                        >
                          <ItemImage
                            image={item.image}
                            alt={displayName}
                            className="size-9 shrink-0 rounded-lg border border-line/70 bg-bg/50"
                          />
                          <div className="min-w-0 flex-1">
                            <p className="truncate font-display text-[11px] font-semibold text-text" title={displayName}>
                              {displayName}
                              {item.qty > 1 ? ` ×${item.qty}` : ''}
                            </p>
                            <p className="truncate text-[10px] text-text3">
                              {item.rarity_name} · {item.category_name}
                              {item.stickers.length > 0 ? ` · ${item.stickers.length} stickers` : ''}
                            </p>
                          </div>
                          <span className="num shrink-0 text-[11px] font-semibold text-text">
                            {formatUsd(item.value_cents)}
                          </span>
                        </button>
                      </li>
                    )
                  })}
                </ul>
              )}
              <p className="mt-1.5 text-[10px] leading-relaxed text-text3">
                Displaying items never locks them — you can still sell or trade them. If an item
                leaves your inventory it is removed from its slot automatically.
              </p>
            </div>
          </div>
        )}
      </div>
    </section>
  )
}
