import { Columns3 } from 'lucide-react'

import type { ScreenerColumnId, ScreenerConfig } from '../../lib/screener'
import { SCREENER_COLUMNS } from '../../lib/screener'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'

export function ScreenerColumnsPanel({
  config,
  showColumns,
  setShowColumns,
  toggleColumn,
}: {
  config: ScreenerConfig
  showColumns: boolean
  setShowColumns: (updater: (value: boolean) => boolean) => void
  toggleColumn: (columnId: ScreenerColumnId) => void
}) {
  const activeColumns = SCREENER_COLUMNS.filter((column) => config.columns.includes(column.id))
  return (
            <section className="panel-surface overflow-hidden">
              <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
                <div>
                  <h2 className="font-display text-sm font-semibold text-text">Columns</h2>
                  <p className="text-[11px] text-text3">Choose table columns</p>
                </div>
                <Button
                  variant="ghost"
                  size="xs"
                  onClick={() => setShowColumns((value) => !value)}
                  leftIcon={<Columns3 className="size-3.5" />}
                >
                  {showColumns ? 'Hide' : 'Show'}
                </Button>
              </header>
              {showColumns && (
                <div className="grid gap-1.5 p-3.5 sm:grid-cols-2">
                  {SCREENER_COLUMNS.map((column) => {
                    const checked = config.columns.includes(column.id)
                    return (
                      <label
                        key={column.id}
                        className="flex cursor-pointer items-start gap-2 rounded-lg border border-line bg-bg/35 px-2.5 py-1.5 text-[11px] text-text2"
                        title={column.hint}
                      >
                        <input
                          type="checkbox"
                          checked={checked}
                          onChange={() => toggleColumn(column.id)}
                          className="mt-0.5 size-3.5 accent-lavender-dim"
                        />
                        <span>{column.label}</span>
                      </label>
                    )
                  })}
                </div>
              )}
              {!showColumns && (
                <div className="flex flex-wrap gap-1.5 p-3.5">
                  {activeColumns.length === 0 ? (
                    <span className="text-[11px] text-text3">No extra columns selected.</span>
                  ) : (
                    activeColumns.map((column) => (
                      <Badge key={column.id} tone="outline" className="text-[10px]">
                        {column.label}
                      </Badge>
                    ))
                  )}
                </div>
              )}
            </section>
  )
}
