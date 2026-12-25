import { useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'

import { formatApiError } from '../api/client'
import { marketApi } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'
import type { InventoryItem, StickerScrapeResultResponse } from '../api/types'
import { useBasket } from '../context/basket'
import { formatUsd } from '../lib/format'
import { uniqueEscrowOrderIds } from '../lib/inventory'
import { invalidateInventoryState } from '../lib/invalidation'
import { sellCandidateFromInventory, type SellCandidate } from '../lib/sell'
import { isAvailableForMarket, isListedOrEscrowed, lockBlockedReason } from '../lib/locks'
import { NON_TRADABLE_REASON, isItemTradable } from '../lib/tradability'
import type { MoveSourceItem } from '../components/inventory/MoveToLockerModal'
import type { MarketLinkEntry } from '../components/inventory/BulkMarketLinksModal'
import { useToast } from '../components/ui/ToastContext'

function entryVariantLine(entry: InventoryItem): string {
  if (entry.kind === 'instance') {
    return [
      entry.wear_name,
      entry.edition && entry.edition !== 'normal' ? entry.edition : null,
      entry.float_micro != null ? `float ${(entry.float_micro / 1_000_000).toFixed(4)}` : null,
    ]
      .filter(Boolean)
      .join(' · ')
  }
  return `Stack of ${entry.qty}`
}

/** Action state + handlers for the Inventory workspace (sell, move, craft, bulk orders). */
export function useInventoryActions() {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const toast = useToast()
  const basket = useBasket()

  const [detailEntry, setDetailEntry] = useState<InventoryItem | null>(null)
  const [sellOpen, setSellOpen] = useState(false)
  const [sellCandidates, setSellCandidates] = useState<SellCandidate[]>([])
  const [sellInitial, setSellInitial] = useState<Array<{ key: string; qty?: number }>>([])
  const [moveOpen, setMoveOpen] = useState(false)
  const [moveSources, setMoveSources] = useState<MoveSourceItem[]>([])
  const [stickerOpen, setStickerOpen] = useState(false)
  const [stickerEntry, setStickerEntry] = useState<InventoryItem | null>(null)
  const [certifyOpen, setCertifyOpen] = useState(false)
  const [certifyEntry, setCertifyEntry] = useState<InventoryItem | null>(null)
  const [bulkLinksOpen, setBulkLinksOpen] = useState(false)
  const [bulkLinks, setBulkLinks] = useState<{
    entries: MarketLinkEntry[]
    title: string
    description?: string
  }>({ entries: [], title: 'Sell on Market' })
  const [cancelEntries, setCancelEntries] = useState<InventoryItem[]>([])
  const [cancelOpen, setCancelOpen] = useState(false)
  const [cancelling, setCancelling] = useState(false)
  const [basketBusy, setBasketBusy] = useState(false)

  const openSell = (entries: InventoryItem[]) => {
    if (entries.some((entry) => !isItemTradable(entry))) {
      toast.error(NON_TRADABLE_REASON, 'Not tradable')
      return
    }
    const candidates = entries.map(sellCandidateFromInventory)
    setSellCandidates(candidates)
    setSellInitial(
      candidates
        .filter((candidate) => !candidate.locked)
        .map((candidate) => ({ key: candidate.key, qty: candidate.available })),
    )
    setSellOpen(true)
  }

  const openMove = (entries: InventoryItem[]) => {
    setMoveSources(
      entries.map((entry) => ({
        kind: entry.kind === 'stack' ? 'stack' : 'instance',
        id: entry.id,
        sku: entry.sku,
        name: entry.name,
        variantLine: entryVariantLine(entry),
        availableQty: entry.kind === 'stack' ? Math.max(1, entry.qty) : 1,
        currentLockerId: entry.effective_locker_id ?? entry.locker_id ?? null,
      })),
    )
    setMoveOpen(true)
  }

  const openSellFromDrawer = (entry: InventoryItem) => {
    setDetailEntry(null)
    openSell([entry])
  }

  const openMoveFromDrawer = (entry: InventoryItem) => {
    setDetailEntry(null)
    openMove([entry])
  }

  const openStickerFromDrawer = (entry: InventoryItem) => {
    setDetailEntry(null)
    setStickerEntry(entry)
    setStickerOpen(true)
  }

  const openCertifyFromDrawer = (entry: InventoryItem) => {
    setDetailEntry(null)
    setCertifyEntry(entry)
    setCertifyOpen(true)
  }

  const applyStickerScrape = (result: StickerScrapeResultResponse) => {
    setDetailEntry((current) => {
      if (!current || (current.instance_id ?? current.id) !== result.instance_id) {
        return current
      }
      return {
        ...current,
        stickers: current.stickers.filter((sticker) => sticker.slot !== result.removed.slot),
        sticker_previews: current.sticker_previews?.filter(
          (preview) => preview.slot !== result.removed.slot,
        ),
        cost_basis_cents: result.cost_basis_cents,
        unit_cost_cents: result.cost_basis_cents,
        value_cents: result.value_cents,
        unit_value_cents: result.value_cents,
        pnl_cents: result.value_cents - result.cost_basis_cents,
      }
    })
  }

  const sellToMarket = (entries: InventoryItem[]) => {
    if (entries.some((entry) => !isItemTradable(entry))) {
      toast.error(NON_TRADABLE_REASON, 'Not tradable')
      return
    }
    const marketLocked = entries.find((entry) => !isAvailableForMarket(entry))
    if (marketLocked) {
      const listed = isListedOrEscrowed(marketLocked)
      toast.error(
        lockBlockedReason(marketLocked, 'market') ??
          (listed ? 'Listed in open order.' : 'Locked on Market until the lock expires.'),
        listed ? 'Listed in open order' : 'Locked on Market',
      )
      return
    }
    const skus = new Set(entries.map((entry) => entry.sku))
    if (skus.size === 1) {
      navigate(`/market/${encodeURIComponent(entries[0].sku)}?intent=sell`)
      return
    }
    setBulkLinks({
      entries: entries.map((entry) => ({ sku: entry.sku, name: entry.name })),
      title: 'Sell on Market',
      description:
        'Your selection spans multiple SKUs. Market order tickets are per SKU — open a ticket for each one to choose Limit, Market, Ladder or Iceberg.',
    })
    setBulkLinksOpen(true)
  }

  const addToBasket = async (entries: InventoryItem[]) => {
    if (entries.length === 0 || basketBusy) {
      return
    }
    if (entries.some((entry) => !isItemTradable(entry))) {
      toast.error(NON_TRADABLE_REASON, 'Not tradable')
      return
    }
    const marketLocked = entries.find((entry) => !isAvailableForMarket(entry))
    if (marketLocked) {
      const listed = isListedOrEscrowed(marketLocked)
      toast.error(
        lockBlockedReason(marketLocked, 'market') ??
          (listed ? 'Listed in open order.' : 'Locked on Market until the lock expires.'),
        listed ? 'Listed in open order' : 'Locked on Market',
      )
      return
    }
    if (basket.count >= 10) {
      toast.error('The Market basket already holds the maximum of 10 legs.', 'Basket full')
      return
    }
    const first = entries[0]
    const isInstance = first.kind === 'instance'
    setBasketBusy(true)
    try {
      const detail = await marketApi.detail(first.sku)
      const price = detail.best_bid_cents ?? detail.reference_price_cents
      const qty = isInstance ? entries.length : entries.reduce((sum, entry) => sum + entry.qty, 0)
      basket.addItem(
        {
          sku: first.sku,
          name: first.name,
          image: first.image,
          rarityColor: first.rarity_color,
        },
        {
          kind: 'limit',
          side: 'sell',
          sku: first.sku,
          price_cents: price,
          qty,
          instance_ids: isInstance
            ? entries.map((entry) => entry.instance_id ?? entry.id)
            : undefined,
        },
      )
      toast.success(
        `${first.name} ×${qty} added as a limit sell @ ${formatUsd(price)}. Open the Market basket to preview and execute.`,
        'Added to basket',
      )
    } catch (error) {
      toast.error(
        formatApiError(error),
        'Could not add to basket',
      )
    } finally {
      setBasketBusy(false)
    }
  }

  const confirmCancelOrders = async () => {
    if (cancelling || cancelEntries.length === 0) {
      return
    }
    setCancelling(true)
    try {
      const orders = uniqueEscrowOrderIds(cancelEntries)
      await Promise.all(orders.map((id) => marketApi.cancelOrder(id)))
      toast.success(
        `Cancelled ${orders.length} open order${orders.length === 1 ? '' : 's'} and released escrow.`,
        'Orders cancelled',
      )
      void queryClient.invalidateQueries({ queryKey: queryKeys.market.myOrdersPrefix })
      void queryClient.invalidateQueries({ queryKey: ['tape'] })
      void queryClient.invalidateQueries({ queryKey: ['market', 'items'] })
      invalidateInventoryState(queryClient)
      setCancelOpen(false)
      setCancelEntries([])
    } catch (error) {
      toast.error(
        formatApiError(error),
        'Could not cancel orders',
      )
    } finally {
      setCancelling(false)
    }
  }

  const openCancelOrders = (entries: InventoryItem[]) => {
    setCancelEntries(entries)
    setCancelOpen(true)
  }

  return {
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
    applyStickerScrape,
    sellToMarket,
    addToBasket,
    confirmCancelOrders,
    openCancelOrders,
  }
}
