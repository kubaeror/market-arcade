import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { useSearchParams } from 'react-router-dom'

import type { PartnerInfo, ShopCatalogItem } from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useCatalogNames } from '../../hooks/useCatalogNames'
import { useShopItems } from '../../hooks/shopQueries'
import { useShopTrade } from '../../hooks/useShopTrade'
import { useWorldNow } from '../../hooks/useWorldNow'
import { formatQty, formatSignedUsd, formatUsd } from '../../lib/format'
import {
  activeShopChips,
  activeShopFilterCount,
  DEFAULT_SHOP_FILTERS,
  parseShopFilters,
  SHOP_SORTS,
  shopFiltersToApiParams,
  writeShopFiltersToParams,
  type ShopFilters,
} from '../../lib/shopFilters'
import {
  addShopName,
  cardFromShopItem,
  shopCardIssueReason,
  shopGiveLineLabel,
  shopIssueLabel,
  shopItemBulkPurchasable,
  shopReceiveLineLabel,
  type ShopInstancePick,
} from '../../lib/shop'
import { itemDisplayName } from '../../lib/skuDisplay'
import type { TradeCardData } from '../../lib/trade'
import { filterTradableItems } from '../../lib/tradability'
import { Button } from '../ui/Button'
import { FilterChips } from '../ui/Filters'
import { useToast } from '../ui/ToastContext'
import { ShopConfirmDialog } from './ShopConfirmDialog'
import { ShopFilterSidebar } from './ShopFilterSidebar'
import { ShopInstancePicker } from './ShopInstancePicker'
import { ShopOfferBar } from './ShopOfferBar'
import { ShopResults } from './ShopResults'
import { TradeInspectModal } from './TradeInspectModal'
import { TradeInventoryPanel } from './TradeInventoryPanel'
import { TradeToolbar } from './TradeToolbar'
import {
  TradeWorkspaceFrame,
  type TradeWorkspaceHeaderControls,
} from './TradeWorkspaceFrame'

export interface ShopTradeWorkspaceProps {
  profileId: string
  vaultBalanceCents: number
  partners: PartnerInfo[]
  partnersError: unknown
  onRetryPartners: () => void
  onPartnerChange: (id: string) => void
  favorites: Set<string>
  onToggleFavorite: (sku: string) => void
  renderHeader?: (controls: TradeWorkspaceHeaderControls) => ReactNode
}

/** Shared CS.MONEY workspace in VAULT730 Shop mode (inventory ↔ Vault retail). */
export function ShopTradeWorkspace({
  profileId,
  vaultBalanceCents,
  partners,
  partnersError,
  onRetryPartners,
  onPartnerChange,
  favorites,
  onToggleFavorite,
  renderHeader,
}: ShopTradeWorkspaceProps) {
  const toast = useToast()
  const liveNow = useWorldNow()
  const [searchParams, setSearchParams] = useSearchParams()
  const latestParamsRef = useRef<URLSearchParams>(new URLSearchParams(searchParams))
  useEffect(() => {
    latestParamsRef.current = searchParams
  }, [searchParams])
  const applyParams = useCallback(
    (mutate: (prev: URLSearchParams) => URLSearchParams) => {
      const next = mutate(new URLSearchParams(latestParamsRef.current))
      latestParamsRef.current = next
      setSearchParams(next, { replace: true })
    },
    [setSearchParams],
  )

  const filters = useMemo(() => parseShopFilters(searchParams), [searchParams])
  const updateFilters = useCallback(
    (patch: Partial<ShopFilters>) => {
      applyParams((prev) => {
        const current = parseShopFilters(prev)
        return writeShopFiltersToParams(prev, { ...current, ...patch })
      })
    },
    [applyParams],
  )
  const resetFilters = useCallback(() => {
    applyParams((prev) => writeShopFiltersToParams(prev, DEFAULT_SHOP_FILTERS))
  }, [applyParams])

  const apiParams = useMemo(() => shopFiltersToApiParams(filters), [filters])
  const shopQuery = useShopItems(profileId, apiParams)
  const inventoryQuery = useInventoryList({ group_by: 'none' })
  const shop = useShopTrade()
  const [inspect, setInspect] = useState<{ cards: TradeCardData[]; index: number } | null>(null)
  const [pickerItem, setPickerItem] = useState<ShopCatalogItem | null>(null)

  const items = useMemo(() => shopQuery.data?.items ?? [], [shopQuery.data?.items])
  const inventoryItems = useMemo(
    () => inventoryQuery.data?.items ?? [],
    [inventoryQuery.data?.items],
  )
  const tradableInventoryCount = useMemo(
    () => filterTradableItems(inventoryItems).length,
    [inventoryItems],
  )
  const worldTimeMs =
    (liveNow > 0 ? liveNow : shopQuery.data?.world_time_ms) ?? shopQuery.data?.world_time_ms ?? 0
  const chips = activeShopChips(filters)
  const activeCount = activeShopFilterCount(filters)
  const total = shopQuery.data?.total ?? 0
  const page = shopQuery.data?.page ?? filters.page
  const totalPages = shopQuery.data?.total_pages ?? 1
  const hasTerms = shop.giveCount + shop.receiveCount > 0

  const previewSkus = useMemo(() => {
    const preview = shop.preview
    if (!preview) {
      return []
    }
    return [
      ...preview.give_lines.map((line) => line.sku),
      ...preview.receive_lines.map((line) => line.sku),
      ...preview.changed_lines
        .map((line) => line.sku)
        .filter((sku) => sku !== 'total' && sku !== 'give_value' && sku !== 'topup'),
      ...preview.issues.flatMap((issue) => (issue.sku ? [issue.sku] : [])),
    ]
  }, [shop.preview])
  const catalogNames = useCatalogNames(previewSkus, undefined, Boolean(shop.preview))

  const nameMap = useMemo(() => {
    const map = new Map<string, string>()
    for (const item of items) {
      addShopName(map, { sku: item.sku, name: item.name })
    }
    for (const item of inventoryItems) {
      addShopName(map, {
        sku: item.sku,
        instance_id: item.instance_id,
        name: item.name,
      })
    }
    for (const pick of shop.receiveInstances) {
      addShopName(map, {
        sku: pick.sku,
        instance_id: pick.instance_id,
        name: pick.name ?? itemDisplayName({ sku: pick.sku }),
      })
    }
    for (const [sku, name] of catalogNames) {
      if (!map.has(sku)) {
        map.set(sku, name)
      }
    }
    return map
  }, [catalogNames, items, inventoryItems, shop.receiveInstances])

  const nameForSku = (sku: string) => nameMap.get(sku)
  const nameForLine = (line: { sku: string; instance_id?: string | null }) =>
    shopGiveLineLabel(line, nameMap)

  const handleToggleItem = (item: ShopCatalogItem) => {
    const bulkPurchasable = shopItemBulkPurchasable(item)
    const selected = bulkPurchasable
      ? shop.stackQty(item.sku) > 0
      : Boolean(shop.selectedInstance(item.sku))
    const unavailable = !item.in_stock || item.effective_available_units <= 0
    if (unavailable && !selected) {
      return
    }
    if (!bulkPurchasable) {
      setPickerItem(item)
      return
    }
    const currentQty = shop.stackQty(item.sku)
    shop.setStackQty(
      item.sku,
      currentQty > 0 ? 0 : item.effective_available_units,
      item.effective_available_units,
      item.sale_cents,
    )
  }

  const { receiveStacks, setStackQty } = shop
  useEffect(() => {
    for (const line of receiveStacks) {
      const item = items.find((entry) => entry.sku === line.sku)
      if (!item) {
        continue
      }
      const maxQty = Math.max(0, item.effective_available_units)
      if (maxQty > 0 && line.qty > maxQty) {
        setStackQty(line.sku, maxQty, maxQty, item.sale_cents)
      }
    }
  }, [items, receiveStacks, setStackQty])

  const handleQtyChange = (item: ShopCatalogItem, qty: number) => {
    shop.setStackQty(item.sku, qty, item.effective_available_units, item.sale_cents)
  }

  const selectedInstance = (sku: string): ShopInstancePick | undefined =>
    shop.selectedInstance(sku)

  const issueForItem = (item: ShopCatalogItem): string | null => {
    const preview = shop.preview
    if (!preview) {
      return null
    }
    const bulkPurchasable = shopItemBulkPurchasable(item)
    const selected = shop.selectedInstance(item.sku)
    const receiveLine = preview.receive_lines.find((line) =>
      bulkPurchasable
        ? (line.kind === 'stack' || line.kind === 'bulk') && line.sku === item.sku
        : line.kind === 'instance' &&
          (!selected || !line.instance_id || line.instance_id === selected.instance_id),
    )
    if (receiveLine && !receiveLine.valid) {
      return shopCardIssueReason(receiveLine.reason) || null
    }
    const issue = preview.issues.find(
      (entry) =>
        entry.sku === item.sku &&
        (bulkPurchasable ||
          !entry.instance_id ||
          !selected ||
          entry.instance_id === selected.instance_id),
    )
    if (issue) {
      return shopIssueLabel(issue, nameForSku)
    }
    const lineIndex = receiveLine?.index
    const change = preview.changed_lines.find(
      (entry) =>
        (lineIndex != null && entry.index === lineIndex && entry.sku === item.sku) ||
        (entry.reason === 'price_changed' && entry.sku === item.sku),
    )
    if (change) {
      return change.reason === 'price_changed'
        ? 'Price changed — accept updated prices'
        : shopCardIssueReason(change.reason) || null
    }
    return null
  }

  const copyLink = async () => {
    try {
      await navigator.clipboard.writeText(window.location.href)
      toast.success('Shop link copied.', 'Share')
    } catch {
      toast.info('Copy the URL from the address bar to share this view.', 'Share')
    }
  }

  const inspectFromResults = (index: number) => {
    setInspect({ cards: items.map(cardFromShopItem), index })
  }

  const inspectFromInventory = (cards: TradeCardData[], index: number) => {
    setInspect({ cards, index })
  }

  const inventoryPanel = (
    <TradeInventoryPanel
      items={inventoryItems}
      selection={shop.give}
      onChange={shop.setGive}
      worldTimeMs={worldTimeMs}
      loading={inventoryQuery.isLoading}
      error={inventoryQuery.isError ? inventoryQuery.error : undefined}
      onRetry={() => void inventoryQuery.refetch()}
      favorites={favorites}
      onToggleFavorite={onToggleFavorite}
      onInspect={inspectFromInventory}
    />
  )

  const filterPanel = (
    <ShopFilterSidebar
      filters={filters}
      facets={shopQuery.data?.facets}
      onChange={updateFilters}
      onReset={resetFilters}
    />
  )

  return (
    <TradeWorkspaceFrame
      inventoryCount={tradableInventoryCount}
      activeFilterCount={activeCount}
      renderHeader={renderHeader}
      onResetFilters={resetFilters}
      filterDrawerTitle="Shop filters"
      filterDrawerSubtitle="Live VAULT730 Shop filters synced with the URL"
      filterDrawerTotal={total}
      offerBar={(barRef) => (
        <ShopOfferBar
          barRef={barRef}
          vaultBalanceCents={vaultBalanceCents}
          hasTerms={hasTerms}
          hasGive={shop.giveCount > 0}
          hasReceive={shop.receiveCount > 0}
          giveCount={shop.giveCount}
          receiveCount={shop.receiveCount}
          preview={shop.preview}
          previewLoading={shop.previewLoading}
          previewError={shop.previewError}
          onRetryPreview={shop.retryPreview}
          onRevalidate={shop.revalidatePreview}
          onClear={shop.clearTrade}
          canSubmit={shop.canSubmit}
          isPending={shop.mutation.isPending}
          onSubmit={() => {
            if (!shop.canSubmit) {
              return
            }
            shop.setSubmitError(null)
            shop.setConfirmOpen(true)
          }}
          worldTimeMs={worldTimeMs}
          nameForLine={nameForLine}
          nameForSku={nameForSku}
        />
      )}
      banner={
        shop.lastResult && (
          <section
            role="status"
            data-testid="shop-trade-result"
            className="space-y-1.5 rounded-panel border border-mint/30 bg-mint/8 px-3 py-2 text-xs text-text"
          >
            <div className="flex flex-wrap items-start justify-between gap-2">
              <div className="min-w-0">
                <p className="font-semibold">Shop trade complete</p>
                <p className="num text-text2">
                  Received {formatQty(shop.lastResult.receive_item_count)} item
                  {shop.lastResult.receive_item_count === 1 ? '' : 's'} · Gave{' '}
                  {formatQty(shop.lastResult.give_item_count)} · Required top-up{' '}
                  {formatUsd(shop.lastResult.required_topup_cents)} · Vault Balance after{' '}
                  {formatUsd(shop.lastResult.balance_after_cents)}
                  {shop.lastResult.promo_savings_cents > 0
                    ? ` · Promo savings ${formatUsd(shop.lastResult.promo_savings_cents)}`
                    : ''}
                  {shop.lastResult.counterparty_label && shop.lastResult.counterparty_balance_delta_cents != null
                    ? ` · ${shop.lastResult.counterparty_label} ${formatSignedUsd(shop.lastResult.counterparty_balance_delta_cents)}`
                    : ''}
                </p>
              </div>
              <Button variant="ghost" size="xs" onClick={shop.clearResult}>
                Dismiss
              </Button>
            </div>
            {shop.lastResult.receive_lines.length > 0 && (
              <ul className="space-y-0.5 text-micro" data-testid="shop-result-receive-lines">
                {shop.lastResult.receive_lines.map((line) => (
                  <li
                    key={`${line.index}:${line.kind}:${line.instance_id ?? line.stack_id ?? line.sku}`}
                    data-kind={line.kind}
                  >
                    {shopReceiveLineLabel(line, nameMap)} ×{formatQty(line.qty)} ·{' '}
                    {formatUsd(line.unit_price_cents)} each · {formatUsd(line.line_total_cents)}
                    {line.promo_savings_cents > 0
                      ? ` · promo saved ${formatUsd(line.promo_savings_cents)}`
                      : ''}
                  </li>
                ))}
              </ul>
            )}
            {shop.lastResult.purchased_instances.length > 0 && (
              <p className="num text-micro text-text3" data-testid="shop-result-purchased-instances">
                Added {formatQty(shop.lastResult.purchased_instances.length)} new item
                {shop.lastResult.purchased_instances.length === 1 ? '' : 's'} to your inventory.
              </p>
            )}
          </section>
        )
      }
      inventoryPanel={inventoryPanel}
      filterPanel={filterPanel}
      toolbar={
        <TradeToolbar
          partners={partners}
          partnerId="shop"
          selectedPartner={null}
          total={total}
          partnersError={partnersError}
          onRetryPartners={onRetryPartners}
          onPartnerChange={onPartnerChange}
          onCopyLink={() => void copyLink()}
          sortOptions={SHOP_SORTS}
          sortValue={filters.sort}
          onSortChange={(value) =>
            updateFilters({ sort: value as ShopFilters['sort'], page: 1 })
          }
          sortAriaLabel="Sort shop items"
          showOnlyBelowSteam={false}
          shopMode
        />
      }
      chips={
        chips.length > 0 ? (
          <div aria-label="Active filters">
            <FilterChips
              label={`${activeCount} active`}
              chips={chips.map((chip) => ({
                key: chip.key,
                label: chip.label,
                onRemove: () => updateFilters({ ...chip.clear, page: 1 }),
              }))}
              onClearAll={resetFilters}
            />
          </div>
        ) : null
      }
      results={
        <ShopResults
          items={items}
          onToggleItem={handleToggleItem}
          stackQty={shop.stackQty}
          selectedInstance={selectedInstance}
          onQtyChange={handleQtyChange}
          issueForItem={issueForItem}
          worldTimeMs={worldTimeMs}
          loading={shopQuery.isLoading}
          error={shopQuery.isError ? shopQuery.error : null}
          hasData={Boolean(shopQuery.data)}
          isFetching={shopQuery.isFetching}
          onRetry={() => void shopQuery.refetch()}
          total={total}
          page={page}
          totalPages={totalPages}
          onPage={(next) => updateFilters({ page: next })}
          onResetFilters={resetFilters}
          favorites={favorites}
          onToggleFavorite={onToggleFavorite}
          onInspect={inspectFromResults}
        />
      }
      overlays={
        <>
          <TradeInspectModal
            open={Boolean(inspect)}
            item={inspect ? (inspect.cards[inspect.index] ?? null) : null}
            items={inspect?.cards ?? []}
            index={inspect?.index ?? 0}
            worldTimeMs={worldTimeMs}
            onIndexChange={(nextIndex) =>
              setInspect((current) =>
                current
                  ? {
                      ...current,
                      index: Math.max(0, Math.min(current.cards.length - 1, nextIndex)),
                    }
                  : current,
              )
            }
            onClose={() => setInspect(null)}
          />
          <ShopInstancePicker
            open={Boolean(pickerItem)}
            item={pickerItem}
            selectedInstanceId={
              pickerItem ? shop.selectedInstance(pickerItem.sku)?.instance_id : undefined
            }
            onSelect={(item, instance) => shop.selectInstance(item, instance)}
            onRemove={() => {
              if (pickerItem) {
                shop.removeInstance(pickerItem.sku)
              }
            }}
            onClose={() => setPickerItem(null)}
          />
          <ShopConfirmDialog
            open={shop.confirmOpen}
            preview={shop.preview}
            previewLoading={shop.previewLoading}
            submitError={shop.submitError}
            loading={shop.mutation.isPending}
            canSubmit={shop.canSubmit}
            worldTimeMs={worldTimeMs}
            onClose={() => shop.setConfirmOpen(false)}
            onConfirm={shop.execute}
            onRevalidate={shop.revalidatePreview}
            nameForLine={nameForLine}
            nameForSku={nameForSku}
          />
        </>
      }
    />
  )
}
