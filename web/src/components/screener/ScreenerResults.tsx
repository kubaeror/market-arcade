import {
  ChevronLeft,
  ChevronRight,
  Layers,
  ListPlus,
  RefreshCw,
  Search,
  ShoppingBasket,
} from 'lucide-react'

import { ScreenerAlertsBanner } from './ScreenerAlertsBanner'
import type {
  ScreenerColumnDef,
  ScreenerColumnId,
  ScreenerRow,
} from '../../lib/screener'
import { cn } from '../../lib/cn'
import {
  formatPercentBps,
  formatQty,
  formatUsd,
  humanizeKey,
} from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ItemImage } from '../ui/ItemImage'
import { SearchInput } from '../ui/SearchInput'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { ChangeBadge } from '../ui/Usd'
import { itemDisplayName } from '../../lib/skuDisplay'

export function ScreenerResults({
  newScreenAlerts,
  onDismissAlert,
  onSelectAlertSku,
  filtered,
  rowsCount,
  currentPage,
  totalPages,
  pageSize,
  pageRows,
  activeColumns,
  selectedSkus,
  selectedSet,
  pageAllSelected,
  loading,
  error,
  hasData,
  isFetching,
  onRefresh,
  search,
  onSearchChange,
  onAddToBasket,
  onCreateLadder,
  onClearSelection,
  onResetConfig,
  onToggleRow,
  onTogglePage,
  onPrevPage,
  onNextPage,
  basketCount,
}: {
  newScreenAlerts: Array<{ screenId: string; screenName: string; newSkus: string[] }>
  onDismissAlert: (screenId: string) => void
  onSelectAlertSku: (sku: string) => void
  filtered: ScreenerRow[]
  rowsCount: number
  currentPage: number
  totalPages: number
  pageSize: number
  pageRows: ScreenerRow[]
  activeColumns: ScreenerColumnDef[]
  selectedSkus: string[]
  selectedSet: Set<string>
  pageAllSelected: boolean
  loading: boolean
  error: unknown
  hasData: boolean
  isFetching: boolean
  onRefresh: () => void
  search: string
  onSearchChange: (value: string) => void
  onAddToBasket: () => void
  onCreateLadder: () => void
  onClearSelection: () => void
  onResetConfig: () => void
  onToggleRow: (sku: string) => void
  onTogglePage: () => void
  onPrevPage: () => void
  onNextPage: () => void
  basketCount: number
}) {
  return (
    <div className="min-w-0 space-y-3">
      <ScreenerAlertsBanner
        alerts={newScreenAlerts}
        onDismiss={onDismissAlert}
        onSelectSku={onSelectAlertSku}
      />

            <section className="panel-surface overflow-hidden">
              <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
                <div>
                  <h2 className="font-display text-sm font-semibold text-text">Results</h2>
                  <p className="text-[11px] text-text3">
                    {filtered.length} matching SKUs · page {currentPage} of {totalPages}
                    {isFetching ? ' · refreshing…' : ''}
                  </p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                  <SearchInput
                    value={search}
                    onChange={onSearchChange}
                    placeholder="Filter results by name or SKU…"
                    inputSize="sm"
                    containerClassName="w-56"
                  />
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={onRefresh}
                    loading={isFetching}
                    leftIcon={<RefreshCw className="size-3.5" />}
                  >
                    Refresh
                  </Button>
                </div>
              </header>

              {loading && !hasData ? (
                <div className="p-4">
                  <SkeletonRows rows={10} />
                </div>
              ) : error != null && !hasData ? (
                <div className="p-4">
                  <ErrorState
                    error={error}
                    title="Screener data unavailable"
                    onRetry={onRefresh}
                    compact
                  />
                </div>
              ) : (
                <>
                  <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line bg-bg/35 px-4 py-2.5 text-[11px]">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <Badge
                        tone={selectedSkus.length > 0 ? 'lavender-dim' : 'neutral'}
                        mono
                      >
                        {selectedSkus.length} selected
                      </Badge>
                      {selectedSkus.length > 0 && (
                        <>
                          <Button
                            variant="market"
                            size="xs"
                            onClick={onAddToBasket}
                            leftIcon={<ShoppingBasket className="size-3.5" />}
                          >
                            Add to basket
                          </Button>
                          <Button
                            variant="secondary"
                            size="xs"
                            onClick={onCreateLadder}
                            leftIcon={<Layers className="size-3.5" />}
                          >
                            Create ladder
                          </Button>
                          <Button
                            variant="ghost"
                            size="xs"
                            onClick={onClearSelection}
                          >
                            Clear
                          </Button>
                        </>
                      )}
                    </div>
                    <span className="flex items-center gap-1.5 text-[10px] text-text3">
                      <ListPlus className="size-3.5" aria-hidden /> Basket has {basketCount}/
                      10 legs · ladder opens the Market ticket
                    </span>
                  </div>

                  {filtered.length === 0 ? (
                    <div className="p-4">
                      <EmptyState
                        icon={<Search className="size-5" />}
                        title="No SKUs match these conditions"
                        description="Loosen a threshold, switch AND to OR, clear the text filter, or load a different saved screen."
                        action={
                          <Button variant="secondary" size="sm" onClick={onResetConfig}>
                            Reset conditions
                          </Button>
                        }
                      />
                    </div>
                  ) : (
                    <>
                      <Table>
                        <THead>
                          <TR>
                            <TH className="w-8">
                              <input
                                type="checkbox"
                                checked={pageAllSelected}
                                onChange={onTogglePage}
                                aria-label="Select all rows on this page"
                                className="size-3.5 accent-lavender-dim"
                              />
                            </TH>
                            <TH>Item</TH>
                            {activeColumns.map((column) => (
                              <TH
                                key={column.id}
                                className={cn(
                                  column.numeric ? 'text-right' : '',
                                  'whitespace-nowrap',
                                )}
                                title={column.hint}
                              >
                                {column.label}
                              </TH>
                            ))}
                          </TR>
                        </THead>
                        <TBody>
                          {pageRows.map((row) => {
                            const displayName = itemDisplayName({ name: row.name, sku: row.sku })
                            return (
                            <TR
                              key={row.sku}
                              className={cn(selectedSet.has(row.sku) && 'bg-lavender-dim/[0.045]')}
                            >
                              <TD>
                                <input
                                  type="checkbox"
                                  checked={selectedSet.has(row.sku)}
                                  onChange={() => onToggleRow(row.sku)}
                                  aria-label={`Select ${displayName}`}
                                  className="size-3.5 accent-lavender-dim"
                                />
                              </TD>
                              <TD>
                                <div className="flex items-center gap-2.5">
                                  <ItemImage
                                    image={row.image}
                                    alt={displayName}
                                    className="size-9 shrink-0 rounded-lg border border-line/60 bg-bg/50"
                                  />
                                  <div className="min-w-0">
                                    <p
                                      className="max-w-[220px] truncate text-xs font-medium text-text"
                                      title={`${displayName} · ${row.sku}`}
                                    >
                                      {displayName}
                                    </p>
                                    <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-[10px] text-text3">
                                      <span
                                        className="rounded-full px-1.5 py-0.5"
                                        style={{
                                          color: row.rarity_color,
                                          backgroundColor: `${row.rarity_color}18`,
                                        }}
                                      >
                                        {row.rarity_name}
                                      </span>
                                      <span>{row.category_name}</span>
                                    </div>
                                    <span
                                      className="num block max-w-[200px] truncate text-[9px] text-text3"
                                      title={row.sku}
                                    >
                                      {row.sku}
                                    </span>
                                  </div>
                                </div>
                              </TD>
                              {activeColumns.map((column) => (
                                <TD
                                  key={column.id}
                                  className={cn(
                                    column.numeric ? 'num text-right whitespace-nowrap' : 'whitespace-nowrap',
                                  )}
                                >
                                  <ScreenerCell column={column.id} row={row} />
                                </TD>
                              ))}
                            </TR>
                            )
                          })}
                        </TBody>
                      </Table>
                      <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line px-4 py-3">
                        <p className="text-[11px] text-text3">
                          Showing {(currentPage - 1) * pageSize + 1}–
                          {Math.min(currentPage * pageSize, filtered.length)} of {filtered.length} ·{' '}
                          {formatQty(rowsCount)} SKUs scanned · saved screens &amp; alerts stay on
                          this profile in this browser
                        </p>
                        <div className="flex items-center gap-2">
                          <Button
                            variant="secondary"
                            size="sm"
                            onClick={onPrevPage}
                            disabled={currentPage <= 1}
                            leftIcon={<ChevronLeft className="size-3.5" />}
                          >
                            Prev
                          </Button>
                          <span className="num text-xs text-text2">
                            {currentPage} / {totalPages}
                          </span>
                          <Button
                            variant="secondary"
                            size="sm"
                            onClick={onNextPage}
                            disabled={currentPage >= totalPages}
                            rightIcon={<ChevronRight className="size-3.5" />}
                          >
                            Next
                          </Button>
                        </div>
                      </div>
                    </>
                  )}
                </>
              )}
            </section>
    </div>
  )
}

function ScreenerCell({ column, row }: { column: ScreenerColumnId; row: ScreenerRow }) {
  switch (column) {
    case 'price':
      return <span>{row.price_cents != null ? formatUsd(row.price_cents) : '—'}</span>
    case 'vs_reference':
      return row.discount_vs_reference_bps != null ? (
        <span className={row.discount_vs_reference_bps > 0 ? 'text-profit' : 'text-loss'}>
          {formatPercentBps(row.discount_vs_reference_bps)}
        </span>
      ) : (
        <span className="text-text3">—</span>
      )
    case 'spread':
      return row.spread_bps != null ? (
        <span className="text-text2">{formatPercentBps(row.spread_bps, { signed: false })}</span>
      ) : (
        <span className="text-text3">—</span>
      )
    case 'fvm':
      return <span>{formatUsd(row.fvm_cents)}</span>
    case 'change_24h':
      return row.change_24h_bps != null ? (
        <ChangeBadge bps={row.change_24h_bps} compact />
      ) : (
        <span className="text-text3">—</span>
      )
    case 'change_7d':
      return row.change_7d_bps != null ? (
        <ChangeBadge bps={row.change_7d_bps} compact />
      ) : (
        <span className="text-text3">—</span>
      )
    case 'volume':
      return <span>{formatUsd(row.volume_24h_gross_cents)}</span>
    case 'demand':
      return (
        <Badge
          tone={
            row.demand_label === 'heating'
              ? 'warn'
              : row.demand_label === 'cooling'
                ? 'info'
                : 'neutral'
          }
        >
          {humanizeKey(row.demand_label)}
        </Badge>
      )
    case 'intake':
      return (
        <Badge
          tone={
            row.intake_state === 'open'
              ? 'profit'
              : row.intake_state === 'limited'
                ? 'warn'
                : row.intake_state === 'full'
                  ? 'loss'
                  : row.intake_state === 'reopening'
                    ? 'lavender-dim'
                    : 'neutral'
          }
        >
          {humanizeKey(row.intake_state)}
        </Badge>
      )
    case 'consensus_target':
      return row.consensus_median_target_cents != null ? (
        <span>{formatUsd(row.consensus_median_target_cents)}</span>
      ) : (
        <span className="text-text3">—</span>
      )
    case 'consensus_expected':
      return row.consensus_expected_change_bps != null ? (
        <ChangeBadge bps={row.consensus_expected_change_bps} compact />
      ) : (
        <span className="text-text3">—</span>
      )
    case 'consensus_bullish':
      return row.consensus_bullish_bps != null ? (
        <span className="text-profit">
          {formatPercentBps(row.consensus_bullish_bps, { signed: false, decimals: 0 })}
        </span>
      ) : (
        <span className="text-text3">—</span>
      )
    case 'consensus_confidence':
      return row.consensus_confidence_bps != null ? (
        <span>{formatPercentBps(row.consensus_confidence_bps, { signed: false, decimals: 0 })}</span>
      ) : (
        <span className="text-text3">—</span>
      )
    case 'confidence':
      return <span>{formatPercentBps(row.confidence_bps, { signed: false, decimals: 0 })}</span>
    default:
      return null
  }
}
