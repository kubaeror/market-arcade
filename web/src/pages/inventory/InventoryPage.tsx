import { useCallback, useEffect, useMemo, useState } from 'react'
import { useNavigate, useSearchParams } from 'react-router-dom'
import { Package, RotateCcw } from 'lucide-react'

import { useBootstrap } from '../../hooks/queries'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useInventoryActions } from '../../hooks/useInventoryActions'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { applyInventoryChips } from '../../lib/inventory'
import { isAvailableForMarket, isAvailableForNonMarket } from '../../lib/locks'
import { isItemTradable } from '../../lib/tradability'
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
import { PageShell } from '../../components/layout/PageShell'
import { Button } from '../../components/ui/Button'
import { Select } from '../../components/ui/Select'
import { SkeletonGrid } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import {
  buildGroupedSections,
  buildInventorySummary,
  buildUngroupedTiles,
  hasActiveInventoryFilters,
} from './inventoryPageModel'
import { useInventorySelection } from './useInventorySelection'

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
    bulkListOpen,
    setBulkListOpen,
    bulkListEntries,
    cancelOpen,
    setCancelOpen,
    cancelEntries,
    cancelling,
    basketBusy,
    openSell,
    openMove,
    openBulkList,
    openSellFromDrawer,
    openMoveFromDrawer,
    openStickerFromDrawer,
    openCertifyFromDrawer,
    applyStickerScrape,
    sellToMarket,
    addToBasket,
    confirmCancelOrders,
    openCancelOrders,
  } = useInventoryActions()

  const {
    selectMode,
    selectedIds,
    setSelectedIds,
    selectedEntries,
    toggleEntry,
    toggleTile,
    setGroupSelection,
    selectAllFiltered,
    handleSelectMode,
  } = useInventorySelection(items, filteredEntries)

  const modalOpen =
    filtersOpen ||
    detailEntry != null ||
    sellOpen ||
    moveOpen ||
    stickerOpen ||
    certifyOpen ||
    rulesOpen ||
    bulkListOpen ||
    cancelOpen

  useEffect(() => {
    if (!selectMode) {
      return
    }
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable)
      ) {
        return
      }
      if (modalOpen) {
        return
      }
      const key = event.key.toLowerCase()
      if ((event.ctrlKey || event.metaKey) && !event.altKey && key === 'a') {
        event.preventDefault()
        selectAllFiltered()
        return
      }
      if (event.key === 'Escape') {
        event.preventDefault()
        if (selectedEntries.length > 0) {
          setSelectedIds(new Set())
        } else {
          handleSelectMode()
        }
        return
      }
      if (!event.altKey || event.ctrlKey || event.metaKey) {
        return
      }
      if (key === 'l') {
        event.preventDefault()
        if (
          selectedEntries.length > 0 &&
          selectedEntries.every(
            (entry) => isItemTradable(entry) && isAvailableForMarket(entry, worldTimeMs),
          )
        ) {
          openBulkList(selectedEntries)
        }
        return
      }
      if (key === 'm') {
        event.preventDefault()
        if (selectedEntries.length > 0) {
          openMove(selectedEntries)
        }
        return
      }
      if (key === 'v') {
        event.preventDefault()
        if (
          selectedEntries.length > 0 &&
          selectedEntries.every(
            (entry) =>
              isItemTradable(entry) && isAvailableForNonMarket(entry, worldTimeMs),
          )
        ) {
          openSell(selectedEntries)
        }
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [
    bulkListOpen,
    cancelOpen,
    certifyOpen,
    detailEntry,
    filtersOpen,
    handleSelectMode,
    modalOpen,
    moveOpen,
    openBulkList,
    openMove,
    openSell,
    rulesOpen,
    selectAllFiltered,
    selectMode,
    selectedEntries,
    sellOpen,
    setSelectedIds,
    stickerOpen,
    worldTimeMs,
  ])

  const summary = useMemo(
    () => buildInventorySummary(data, filteredEntries, filters.chips.length),
    [data, filteredEntries, filters.chips.length],
  )

  const groupedSections = useMemo(
    () => buildGroupedSections(data, filteredEntries, filters.groupBy),
    [data, filteredEntries, filters.groupBy],
  )

  const ungroupedTiles = useMemo(
    () => buildUngroupedTiles(filteredEntries, filters.groupBy),
    [filteredEntries, filters.groupBy],
  )

  const categories = bootstrap.data?.categories ?? []
  const hasActiveFilters = hasActiveInventoryFilters(filters)

  return (
    <PageShell width="wide">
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
          <div className="sticky top-[var(--shell-sticky-top)] max-h-[calc(100vh-var(--shell-sticky-top)-16px)] overflow-y-auto pr-0.5">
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
            <div className="flex flex-wrap items-center gap-2 border-t border-line pt-2 text-micro text-text3 lg:hidden">
              <span>Locker:</span>
              <Select
                aria-label="Filter by locker"
                size="sm"
                value={filters.lockerId}
                onChange={(lockerId) => updateFilters({ lockerId })}
                options={[
                  { value: '', label: 'All Items' },
                  ...(data?.lockers ?? []).map((locker) => ({
                    value: locker.id,
                    label: locker.name,
                  })),
                ]}
                containerClassName="w-44"
              />
            </div>
          </div>

          {inventoryQuery.isLoading && !data ? (
            <SkeletonGrid label="Loading inventory…" count={12} />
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
                  onSelectSubset={setGroupSelection}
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
                  onSelectSubset={setGroupSelection}
                />
              )}
            </div>
          )}

          {selectMode && (
            <InventoryBulkBar
              selectedEntries={selectedEntries}
              worldTimeMs={worldTimeMs}
              displayedCount={filteredEntries.length}
              onSelectAllFiltered={selectAllFiltered}
              onClear={() => setSelectedIds(new Set())}
              onSellToVault={openSell}
              onMove={openMove}
              onSellToMarket={sellToMarket}
              onList={openBulkList}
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
            <p className="text-micro text-text3">Preparing Market basket leg…</p>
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
        onStickerScraped={applyStickerScrape}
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
        bulkListOpen={bulkListOpen}
        onCloseBulkList={() => setBulkListOpen(false)}
        bulkListEntries={bulkListEntries}
        cancelOpen={cancelOpen}
        onCloseCancel={() => setCancelOpen(false)}
        onConfirmCancelOrders={() => void confirmCancelOrders()}
        cancelEntries={cancelEntries}
        cancelling={cancelling}
      />
    </PageShell>
  )
}
