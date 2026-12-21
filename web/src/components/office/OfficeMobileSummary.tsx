import type { OfficeCatalogView, OfficeDisplayView, OfficeLayout, OfficeThemeView } from '../../api/types'
import { furnitureSlotEntries, themeSwatchStyle } from './officeSceneHelpers'

export function OfficeMobileSummary({
  layout,
  catalog,
  theme,
  displayItems,
}: {
  layout: OfficeLayout
  catalog: OfficeCatalogView
  theme: OfficeThemeView | undefined
  displayItems: OfficeDisplayView[]
}) {
  const furnitureEntries = furnitureSlotEntries(layout, catalog)
  return (
    <>
          {/* Mobile / simplified layout list */}
          <section className="panel-surface overflow-hidden xl:hidden">
            <header className="border-b border-line px-4 py-3">
              <h2 className="font-display text-sm font-semibold text-text">Room contents</h2>
              <p className="text-[11px] text-text3">
                Simplified list of your current office layout — edit with the picker below.
              </p>
            </header>
            <div className="grid gap-3 p-4 text-xs sm:grid-cols-2">
              <div>
                <p className="mb-1 text-[10px] tracking-wide text-text3 uppercase">Theme</p>
                <div className="flex items-center gap-2 rounded-lg border border-line bg-bg/40 px-2.5 py-1.5">
                  <span
                    aria-hidden
                    className="size-5 rounded-md border border-white/10"
                    style={themeSwatchStyle(theme)}
                  />
                  <span className="font-medium text-text">{theme?.name ?? layout.theme}</span>
                </div>
              </div>
              <div>
                <p className="mb-1 text-[10px] tracking-wide text-text3 uppercase">Furniture</p>
                <ul className="space-y-1">
                  {furnitureEntries.map((entry) => (
                    <li key={entry.slot} className="flex items-center gap-2 text-[11px]">
                      <span
                        aria-hidden
                        className="size-2.5 rounded-full"
                        style={{ backgroundColor: entry.color }}
                      />
                      <span className="text-text3 capitalize">{entry.label}:</span>
                      <span className="text-text2">{entry.itemName}</span>
                    </li>
                  ))}
                </ul>
              </div>
              <div>
                <p className="mb-1 text-[10px] tracking-wide text-text3 uppercase">Wall &amp; floor decor</p>
                <ul className="space-y-1 text-[11px] text-text2">
                  {layout.wall.map((id, index) => (
                    <li key={`m-wall-${index}`}>
                      Wall {index + 1}:{' '}
                      <span className="text-text3">
                        {catalog.decor.find((item) => item.id === id)?.name ?? 'Empty'}
                      </span>
                    </li>
                  ))}
                  {layout.floor.map((id, index) => (
                    <li key={`m-floor-${index}`}>
                      Floor {index + 1}:{' '}
                      <span className="text-text3">
                        {catalog.decor.find((item) => item.id === id)?.name ?? 'Empty'}
                      </span>
                    </li>
                  ))}
                </ul>
              </div>
              <div>
                <p className="mb-1 text-[10px] tracking-wide text-text3 uppercase">Trophies</p>
                <ul className="space-y-1 text-[11px] text-text2">
                  {layout.trophies.map((id, index) =>
                    id ? (
                      <li key={`m-trophy-${index}`}>
                        Trophy {index + 1}:{' '}
                        <span className="text-text3">
                          {catalog.decor.find((item) => item.id === id)?.name ?? id}
                        </span>
                      </li>
                    ) : null,
                  )}
                  {layout.trophies.every((id) => !id) && (
                    <li className="text-text3">No trophies placed yet.</li>
                  )}
                </ul>
                <p className="mt-2 mb-1 text-[10px] tracking-wide text-text3 uppercase">Showcase</p>
                <ul className="space-y-1 text-[11px] text-text2">
                  {displayItems.length === 0 ? (
                    <li className="text-text3">No items on display yet.</li>
                  ) : (
                    displayItems.map((item) => (
                      <li key={`m-display-${item.slot_index}`}>
                        Slot {item.slot_index + 1}: <span className="text-text3">{item.name}</span>
                      </li>
                    ))
                  )}
                </ul>
              </div>
            </div>
          </section>
    </>
  )
}
