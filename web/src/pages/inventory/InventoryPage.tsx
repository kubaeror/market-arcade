import { useCallback, useEffect, useMemo, useState } from 'react'
import { useNavigate, useSearchParams } from 'react-router-dom'
import { Package, RotateCcw } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { useBootstrap } from '../../hooks/queries'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useInventoryActions } from '../../hooks/useInventoryActions'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import {
  applyInventoryChips,
  buildInventoryTiles,
  summarizeInventory,
} from '../../lib/inventory'
import {
  DEFAULT_INVENTORY_FILTERS,
  inventoryFiltersToApiParams,
  inventoryFiltersToSearch,
  parseInventoryFilters,
  type InventoryViewFilters,
} from '../../lib/inventoryFilters'
import { InventoryBulkBar } from '../../components/inventory/InventoryBulkBar'
import { InventoryControls } from '../../components/inventory/InventoryControls'
import { InventoryGroupedSections } from '../../components/inventory/InventoryGroupedSections'
import { InventoryPageHeader } from '../../components/inventory/InventoryPageHeader'
import { InventoryModals } from '../../components/inventory/InventoryModals'
import { InventorySummaryCards } from '../../components/inventory/InventorySummaryCards'
import { InventoryTileGrid } from '../../components/inventory/InventoryTiles'
import { LockerSidebar } from '../../components/inventory/Lockers'
import { Button } from '../../components/ui/Button'
import { SkeletonCard } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'

export function InventoryPage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const navigate = useNavigate()
  const bootstrap = useBootstrap()
  const worldTimeMs = useWorldNow()

  const filters = useMemo(() => parseInventoryFilters(searchParams), [searchParams])
  const updateFilters = useCallback(
    (patch: Partial<InventoryViewFilters>) => {
      setSearchParams(inventoryFiltersToSearch({ ...filters, ...patch }), { replace: true })
    },
    [filters, setSearchParams],
  )
  const resetFilters = () => {
    setSearchParams(
      inventoryFiltersToSearch({
        ...DEFAULT_INVENTORY_FILTERS,
        groupBy: filters.groupBy,
        sort: filters.sort,
        sortDir: filters.sortDir,
        view: filters.view,
      }),
      { replace: true },
    )
  }

  const apiParams = useMemo(() => inventoryFiltersToApiParams(filters), [filters])
  const debouncedParams = useDebouncedValue(apiParams, 220)
  const inventoryQuery = useInventoryList(debouncedParams)
  const data = inventoryQuery.data
  const items = useMemo(() => data?.items ?? [], [data?.items])
  const filteredEntries = useMemo(
    () => applyInventoryChips(items, filters.chips),
    [items, filters.chips],
  )

  const [filtersOpen, setFiltersOpen] = useState(false)
  const [rulesOpen, setRulesOpen] = useState(false)
  const [selectMode, setSelectMode] = useState(false)
  const [selectedIds, setSelectedIds] = useState<Set<string>>(new Set())
  const {
    detailEntry,
    setDetailEntry,
    sellOpen,
    setSellOpen,
    sellCandidates,
    sellInitial,
    moveOpen,
    setMoveOpen,
    moveSources,
    stickerOpen,
    setStickerOpen,
    stickerEntry,
    certifyOpen,
    setCertifyOpen,
    certifyEntry,
    bulkLinksOpen,
    setBulkLinksOpen,
    bulkLinks,
    cancelOpen,
    setCancelOpen,
    cancelEntries,
    cancelling,
    basketBusy,
    openSell,
    openMove,
    openSellFromDrawer,
    openMoveFromDrawer,
    openStickerFromDrawer,
    openCertifyFromDrawer,
    sellToMarket,
    addToBasket,
    confirmCancelOrders,
    openCancelOrders,
  } = useInventoryActions()

  const filterSignature = searchParams.toString()
  useEffect(() => {
    setSelectedIds(new Set())
  }, [filterSignature])

  const selectedEntries = useMemo(
    () => items.filter((item) => selectedIds.has(item.id)),
    [items, selectedIds],
  )

  const summary = useMemo(() => {
    const computed = summarizeInventory(filteredEntries)
    if (filters.chips.length === 0 && data) {
      return {
        totalValueCents: data.total_value_cents ?? computed.totalValueCents,
        totalPnlCents: data.total_pnl_cents ?? computed.totalPnlCents,
        totalCostCents: data.total_cost_basis_cents ?? computed.totalValueCents - computed.totalPnlCents,
        totalUnits: data.total_units ?? computed.totalUnits,
        instanceCount: data.instance_count ?? computed.instanceCount,
        stackCount: data.stack_count ?? computed.stackCount,
        lockedCount: computed.lockedCount,
        listedCount: computed.listedCount,
      }
    }
    return {
      totalValueCents: computed.totalValueCents,
      totalPnlCents: computed.totalPnlCents,
      totalCostCents: computed.totalValueCents - computed.totalPnlCents,
      totalUnits: computed.totalUnits,
      instanceCount: computed.instanceCount,
      stackCount: computed.stackCount,
      lockedCount: computed.lockedCount,
      listedCount: computed.listedCount,
    }
  }, [data, filteredEntries, filters.chips.length])

  const groupedSections = useMemo(() => {
    if (filters.groupBy === 'stack' || filters.groupBy === 'none') {
      return []
    }
    const visibleIds = new Set(filteredEntries.map((entry) => entry.id))
    return (data?.groups ?? [])
      .map((group) => ({
        key: group.key,
        label: group.label,
        entries: group.items.filter((item) => visibleIds.has(item.id)),
      }))
      .filter((group) => group.entries.length > 0)
  }, [data?.groups, filteredEntries, filters.groupBy])

  const ungroupedTiles = useMemo(() => {
    if (filters.groupBy === 'stack') {
      return buildInventoryTiles(filteredEntries, false)
    }
    if (filters.groupBy === 'none') {
      return buildInventoryTiles(filteredEntries, true)
    }
    return []
  }, [filteredEntries, filters.groupBy])

  const toggleEntry = (entry: InventoryItem) => {
    setSelectedIds((current) => {
      const next = new Set(current)
      if (next.has(entry.id)) {
        next.delete(entry.id)
      } else {
        next.add(entry.id)
      }
      return next
    })
  }

  const toggleTile = (tile: { entries: InventoryItem[] }) => {
    setSelectedIds((current) => {
      const next = new Set(current)
      const allSelected = tile.entries.every((entry) => next.has(entry.id))
      for (const entry of tile.entries) {
        if (allSelected) {
          next.delete(entry.id)
        } else {
          next.add(entry.id)
        }
      }
      return next
    })
  }

  const selectAllFiltered = () => {
    setSelectedIds(new Set(filteredEntries.map((entry) => entry.id)))
  }

  const handleSelectMode = () => {
    setSelectMode((current) => {
      if (current) {
        setSelectedIds(new Set())
      }
      return !current
    })
  }

  const categories = bootstrap.data?.categories ?? []
  const hasActiveFilters =
    filters.chips.length > 0 ||
    Boolean(
      filters.search ||
        filters.category ||
        filters.rarity ||
        filters.collection ||
        filters.wear ||
        filters.edition ||
        filters.floatMinMicro ||
        filters.floatMaxMicro ||
        filters.status ||
        filters.source ||
        filters.kind ||
        filters.hasStickers ||
        filters.minValueCents ||
        filters.maxValueCents,
    )

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6">
      <InventoryPageHeader
        data={data}
        filters={filters}
        filteredCount={filteredEntries.length}
        summary={summary}
        fetching={inventoryQuery.isFetching}
      />

      <InventorySummaryCards summary={summary} />

      <div className="flex items-start gap-5">
        <div className="hidden w-[250px] shrink-0 lg:block">
          <div className="sticky top-[120px] max-h-[calc(100vh-136px)] overflow-y-auto pr-0.5">
            <LockerSidebar
              lockers={data?.lockers ?? []}
              activeLockerId={filters.lockerId}
              onSelect={(lockerId) => updateFilters({ lockerId })}
            />
          </div>
        </div>

        <div className="min-w-0 flex-1 space-y-4">
          <div className="panel-surface space-y-3 p-3">
            <InventoryControls
              filters={filters}
              onChange={updateFilters}
              onOpenFilters={() => setFiltersOpen(true)}
              selectMode={selectMode}
              onToggleSelectMode={handleSelectMode}
              onOpenRules={() => setRulesOpen(true)}
              selectedCount={selectedEntries.length}
            />
            <div className="flex flex-wrap items-center gap-2 border-t border-line pt-2 text-[11px] text-text3 lg:hidden">
              <span>Locker:</span>
              <select
                aria-label="Filter by locker"
                value={filters.lockerId}
                onChange={(event) => updateFilters({ lockerId: event.target.value })}
                className="h-8 rounded-control border border-line bg-bg/70 px-2 text-xs text-text"
              >
                <option value="">All Items</option>
                {(data?.lockers ?? []).map((locker) => (
                  <option key={locker.id} value={locker.id}>
                    {locker.name}
                  </option>
                ))}
              </select>
            </div>
          </div>

          {inventoryQuery.isLoading && !data ? (
            <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3 md:grid-cols-4 xl:grid-cols-5 2xl:grid-cols-6">
              {Array.from({ length: 12 }).map((_, index) => (
                <SkeletonCard key={index} />
              ))}
            </div>
          ) : inventoryQuery.isError && !data ? (
            <ErrorState
              error={inventoryQuery.error}
              title="Could not load your inventory"
              onRetry={() => void inventoryQuery.refetch()}
            />
          ) : inventoryQuery.isError ? (
            <ErrorState
              error={inventoryQuery.error}
              title="Valuation refresh failed — showing the last loaded inventory"
              onRetry={() => void inventoryQuery.refetch()}
              compact
            />
          ) : filteredEntries.length === 0 ? (
            <EmptyState
              icon={<Package className="size-5" />}
              title={hasActiveFilters ? 'No inventory items match these filters' : 'Your inventory is empty'}
              description={
                hasActiveFilters
                  ? 'Clear smart chips, search or locker selection to see the rest of your items.'
                  : 'Buy skins from VAULT730 or Market, open containers in Container Bay, or claim quest rewards to start building your collection.'
              }
              action={
                hasActiveFilters ? (
                  <Button
                    variant="secondary"
                    size="sm"
                    onClick={resetFilters}
                    leftIcon={<RotateCcw className="size-3.5" />}
                  >
                    Reset filters
                  </Button>
                ) : (
                  <Button variant="primary" size="sm" onClick={() => navigate('/vault')}>
                    Browse VAULT730
                  </Button>
                )
              }
            />
          ) : (
            <div className={cn('space-y-4', inventoryQuery.isFetching && 'opacity-80')}>
              {filters.groupBy === 'stack' || filters.groupBy === 'none' ? (
                <InventoryTileGrid
                  tiles={ungroupedTiles}
                  layout={filters.view}
                  selectMode={selectMode}
                  selectedIds={selectedIds}
                  onToggleEntry={toggleEntry}
                  onToggleTile={toggleTile}
                  onOpenEntry={setDetailEntry}
                  worldTimeMs={worldTimeMs}
                />
              ) : (
                <InventoryGroupedSections
                  sections={groupedSections}
                  view={filters.view}
                  selectMode={selectMode}
                  selectedIds={selectedIds}
                  onToggleEntry={toggleEntry}
                  onToggleTile={toggleTile}
                  onOpenEntry={setDetailEntry}
                  worldTimeMs={worldTimeMs}
                />
              )}
            </div>
          )}

          {selectMode && (
            <InventoryBulkBar
              selectedEntries={selectedEntries}
              displayedCount={filteredEntries.length}
              onSelectAllFiltered={selectAllFiltered}
              onClear={() => setSelectedIds(new Set())}
              onSellToVault={openSell}
              onMove={openMove}
              onSellToMarket={sellToMarket}
              onList={sellToMarket}
              onOpenContainers={(entries) => {
                const skus = new Set(entries.map((entry) => entry.sku))
                navigate(
                  skus.size === 1
                    ? `/inventory/containers?sku=${encodeURIComponent(entries[0].sku)}`
                    : '/inventory/containers',
                )
              }}
              onExchange={(entries) =>
                navigate(
                  `/exchange?give=${entries
                    .map(
                      (entry) =>
                        `${entry.kind === 'stack' ? 'stack' : 'instance'}:${entry.id}`,
                    )
                    .join(',')}`,
                )
              }
              onUseInTradeUp={(entries) =>
                navigate(
                  `/trade-up?pick=${entries
                    .map((entry) => encodeURIComponent(entry.instance_id ?? entry.id))
                    .join(',')}`,
                )
              }
              onCancelOrders={openCancelOrders}
              onAddToBasket={(entries) => void addToBasket(entries)}
            />
          )}
          {basketBusy && (
            <p className="text-[11px] text-text3">Preparing Market basket leg…</p>
          )}
        </div>
      </div>

      <InventoryModals
        filtersOpen={filtersOpen}
        onCloseFilters={() => setFiltersOpen(false)}
        filters={filters}
        categories={categories}
        onFiltersChange={updateFilters}
        detailEntry={detailEntry}
        onCloseDetail={() => setDetailEntry(null)}
        lockers={data?.lockers ?? []}
        worldTimeMs={worldTimeMs}
        onSellFromDrawer={openSellFromDrawer}
        onMoveFromDrawer={openMoveFromDrawer}
        onStickerFromDrawer={openStickerFromDrawer}
        onCertifyFromDrawer={openCertifyFromDrawer}
        sellOpen={sellOpen}
        onCloseSell={() => setSellOpen(false)}
        sellCandidates={sellCandidates}
        sellInitial={sellInitial}
        moveOpen={moveOpen}
        onCloseMove={() => setMoveOpen(false)}
        moveSources={moveSources}
        stickerOpen={stickerOpen}
        onCloseSticker={() => setStickerOpen(false)}
        stickerEntry={stickerEntry}
        certifyOpen={certifyOpen}
        onCloseCertify={() => setCertifyOpen(false)}
        certifyEntry={certifyEntry}
        rulesOpen={rulesOpen}
        onCloseRules={() => setRulesOpen(false)}
        items={items}
        bulkLinksOpen={bulkLinksOpen}
        onCloseBulkLinks={() => setBulkLinksOpen(false)}
        bulkLinks={bulkLinks}
        cancelOpen={cancelOpen}
        onCloseCancel={() => setCancelOpen(false)}
        onConfirmCancelOrders={() => void confirmCancelOrders()}
        cancelEntries={cancelEntries}
        cancelling={cancelling}
      />
    </div>
  )
}
