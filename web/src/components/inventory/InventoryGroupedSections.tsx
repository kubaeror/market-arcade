import type { InventoryItem } from '../../api/types'
import { buildInventoryTiles } from '../../lib/inventory'
import { formatUsd } from '../../lib/format'
import { InventoryTileGrid } from './InventoryTiles'

interface GroupedSection {
  key: string
  label: string
  entries: InventoryItem[]
}

/** Grouped inventory sections (by collection / rarity / category…). */
export function InventoryGroupedSections({
  sections,
  view,
  selectMode,
  selectedIds,
  onToggleEntry,
  onToggleTile,
  onOpenEntry,
  worldTimeMs,
  onSelectSubset,
}: {
  sections: GroupedSection[]
  view: 'grid' | 'list'
  selectMode: boolean
  selectedIds: Set<string>
  onToggleEntry: (entry: InventoryItem) => void
  onToggleTile: (tile: { entries: InventoryItem[] }) => void
  onOpenEntry: (entry: InventoryItem) => void
  worldTimeMs: number
  onSelectSubset?: (groupEntries: InventoryItem[], subset: InventoryItem[]) => void
}) {
  return (
    <>
      {sections.map((section) => {
        const tiles = buildInventoryTiles(section.entries, false)
        const sectionUnits = section.entries.reduce((sum, entry) => sum + entry.qty, 0)
        const sectionValue = section.entries.reduce((sum, entry) => sum + entry.value_cents, 0)
        return (
          <section key={section.key} className="space-y-2">
            <header className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line bg-surface/60 px-3 py-2">
              <h2 className="font-display text-sm font-semibold text-text">
                {section.label}
                <span className="num ml-2 text-micro font-normal text-text3">
                  {section.entries.length} entr
                  {section.entries.length === 1 ? 'y' : 'ies'} · {sectionUnits} units
                </span>
              </h2>
              <span className="num text-micro text-lavender">{formatUsd(sectionValue)}</span>
            </header>
            <InventoryTileGrid
              tiles={tiles}
              layout={view}
              selectMode={selectMode}
              selectedIds={selectedIds}
              onToggleEntry={onToggleEntry}
              onToggleTile={onToggleTile}
              onOpenEntry={onOpenEntry}
              worldTimeMs={worldTimeMs}
              onSelectSubset={onSelectSubset}
            />
          </section>
        )
      })}
    </>
  )
}
