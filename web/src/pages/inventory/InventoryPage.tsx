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
import { formatUsd } from '../../lib/format'
import {
  applyInventoryChips,
  buildInventoryTiles,
  summarizeInventory,
  uniqueEscrowOrderIds,
} from '../../lib/inventory'
import {
  DEFAULT_INVENTORY_FILTERS,
  inventoryFiltersToApiParams,
  inventoryFiltersToSearch,
  parseInventoryFilters,
  type InventoryViewFilters,
} from '../../lib/inventoryFilters'
import { AutoFileRulesPanel } from '../../components/inventory/AutoFileRulesPanel'
import { BulkMarketLinksModal } from '../../components/inventory/BulkMarketLinksModal'
import { CuratorCertifyModal } from '../../components/inventory/CuratorCertifyModal'
import { InstanceDetailDrawer } from '../../components/inventory/InstanceDetailDrawer'
import { InventoryBulkBar } from '../../components/inventory/InventoryBulkBar'
import { InventoryControls } from '../../components/inventory/InventoryControls'
import { InventoryFilterDrawer } from '../../components/inventory/InventoryFilterDrawer'
import { InventorySummaryCards } from '../../components/inventory/InventorySummaryCards'
import { InventoryTileGrid } from '../../components/inventory/InventoryTiles'
import { LockerSidebar } from '../../components/inventory/Lockers'
import { MoveToLockerModal } from '../../components/inventory/MoveToLockerModal'
import { StickerCraftModal } from '../../components/inventory/StickerCraftModal'
import { SellToVaultModal } from '../../components/vault/SellToVaultModal'
import { Button } from '../../components/ui/Button'
import { ConfirmDialog } from '../../components/ui/ConfirmDialog'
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
        filters.status ||
        filters.source ||
        filters.kind ||
        filters.hasStickers ||
        filters.minValueCents ||
        filters.maxValueCents,
    )

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6">
      <div className="flex flex-col gap-3 xl:flex-row xl:items-end xl:justify-between">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="font-display text-2xl font-bold tracking-tight text-text">Inventory</h1>
            <span className="rounded-full border border-gold/30 bg-gold/10 px-2 py-0.5 text-[10px] font-semibold tracking-wide text-gold uppercase">
              Stacks · instances · lockers
            </span>
            {inventoryQuery.isFetching && (
              <span className="text-[11px] text-text3">Syncing valuations…</span>
            )}
          </div>
          <p className="mt-1 text-xs text-text2">
            {data ? (
              <>
                <span className="num font-semibold text-text">{filteredEntries.length}</span> entr
                {filteredEntries.length === 1 ? 'y' : 'ies'} shown ·{' '}
                <span className="num">{summary.totalUnits}</span> units · FVM{' '}
                <span className="num text-gold">{formatUsd(summary.totalValueCents)}</span>
                {filters.lockerId && (
                  <>
                    {' '}
                    · locker{' '}
                    <span className="text-text2">
                      {data.lockers?.find((locker) => locker.id === filters.lockerId)?.name ??
                        filters.lockerId}
                    </span>
                  </>
                )}
              </>
            ) : (
              'Every stack, bundle and unique instance you own — grouped, sortable and ready for vault, market and crafting actions.'
            )}
          </p>
        </div>
      </div>

      <InventorySummaryCards summary={summary} />

      <div className="flex items-start gap-5">
        <div className="hidden w-64 shrink-0 lg:block">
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
            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 md:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5">
              {Array.from({ length: 10 }).map((_, index) => (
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
                groupedSections.map((section) => {
                  const tiles = buildInventoryTiles(section.entries, false)
                  const sectionUnits = section.entries.reduce((sum, entry) => sum + entry.qty, 0)
                  const sectionValue = section.entries.reduce((sum, entry) => sum + entry.value_cents, 0)
                  return (
                    <section key={section.key} className="space-y-2">
                      <header className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line bg-surface/60 px-3 py-2">
                        <h2 className="font-display text-sm font-semibold text-text">
                          {section.label}
                          <span className="num ml-2 text-[11px] font-normal text-text3">
                            {section.entries.length} entr
                            {section.entries.length === 1 ? 'y' : 'ies'} · {sectionUnits} units
                          </span>
                        </h2>
                        <span className="num text-[11px] text-gold">
                          {formatUsd(sectionValue)}
                        </span>
                      </header>
                      <InventoryTileGrid
                        tiles={tiles}
                        layout={filters.view}
                        selectMode={selectMode}
                        selectedIds={selectedIds}
                        onToggleEntry={toggleEntry}
                        onToggleTile={toggleTile}
                        onOpenEntry={setDetailEntry}
                        worldTimeMs={worldTimeMs}
                      />
                    </section>
                  )
                })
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

      <InventoryFilterDrawer
        open={filtersOpen}
        onClose={() => setFiltersOpen(false)}
        filters={filters}
        categories={categories}
        onChange={updateFilters}
      />

      <InstanceDetailDrawer
        open={detailEntry != null}
        entry={detailEntry}
        lockers={(data?.lockers ?? []).map((locker) => ({ id: locker.id, name: locker.name }))}
        worldTimeMs={worldTimeMs}
        onClose={() => setDetailEntry(null)}
        onSell={openSellFromDrawer}
        onMove={openMoveFromDrawer}
        onApplySticker={openStickerFromDrawer}
        onCertify={openCertifyFromDrawer}
      />

      <SellToVaultModal
        open={sellOpen}
        onClose={() => setSellOpen(false)}
        candidates={sellCandidates}
        initialSelection={sellInitial}
        worldTimeMs={worldTimeMs}
      />

      <MoveToLockerModal
        open={moveOpen}
        onClose={() => setMoveOpen(false)}
        sources={moveSources}
        lockers={data?.lockers ?? []}
      />

      <StickerCraftModal
        open={stickerOpen}
        onClose={() => setStickerOpen(false)}
        instance={stickerEntry}
      />

      <CuratorCertifyModal
        open={certifyOpen}
        onClose={() => setCertifyOpen(false)}
        instance={certifyEntry}
      />

      <AutoFileRulesPanel
        open={rulesOpen}
        onClose={() => setRulesOpen(false)}
        categories={categories}
        lockers={data?.lockers ?? []}
        inventoryItems={items}
      />

      <BulkMarketLinksModal
        open={bulkLinksOpen}
        onClose={() => setBulkLinksOpen(false)}
        entries={bulkLinks.entries}
        title={bulkLinks.title}
        description={bulkLinks.description}
      />

      <ConfirmDialog
        open={cancelOpen}
        onClose={() => setCancelOpen(false)}
        onConfirm={() => void confirmCancelOrders()}
        title="Cancel open orders?"
        description={`Cancel ${uniqueEscrowOrderIds(cancelEntries).length} order(s) and release their escrowed cash/items. Any remaining unfilled quantity returns to your inventory.`}
        confirmLabel="Cancel orders"
        variant="danger"
        loading={cancelling}
      />
    </div>
  )
}
