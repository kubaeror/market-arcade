import { useRef, useState } from 'react'
import { useParams, useSearchParams } from 'react-router-dom'

import { errorMessage } from '../../api/client'
import {
  useMarketDetail,
  useToggleWatchlist,
  useWatchlist,
} from '../../hooks/queries'
import { useBasket } from '../../context/basket'
import { floatView } from '../../lib/floatView'
import { itemDisplayName } from '../../lib/skuDisplay'
import { stickerSlotsAllowed } from '../../lib/stickerSlots'
import { editionLabel } from '../../lib/catalogFacets'
import { formatUsd } from '../../lib/format'
import { marketBestAskQty, marketBestAskQtyLabel, marketBestBidQty } from '../../lib/availability'
import { useToast } from '../../components/ui/ToastContext'
import type { DepthSelection } from '../../components/market/MarketDepthPanel'
import type { TicketMode } from '../../components/market/ticket/OrderTicket'

export type DetailTab = 'ticket' | 'book' | 'trades' | 'stats'
export type MarketDetailData = NonNullable<ReturnType<typeof useMarketDetail>['data']>

function buildDetailView(detail: MarketDetailData) {
  const displayName = itemDisplayName({ name: detail.name, base_name: detail.base_name, sku: detail.sku })
  const bestAsk = detail.best_ask_cents
  const bestBid = detail.best_bid_cents
  const askQty = marketBestAskQty(detail)
  const askQtyLabel = marketBestAskQtyLabel(detail)
  const bidQty = marketBestBidQty(detail)
  const variantLine = [detail.wear_name, editionLabel(detail.edition)].filter(Boolean).join(' · ')
  const currentVariantSku = detail.variants.find((variant) => variant.sku === detail.sku)?.sku ?? detail.sku
  const reference = detail.stats?.reference_price_cents ?? detail.reference_price_cents
  const liveAsk = bestAsk ?? reference
  const previewWear = detail.preview_wear ?? detail.wear
  const previewEdition = detail.preview_edition ?? detail.edition
  const floats = floatView({
    floatless: detail.floatless,
    preview_float_micro: detail.preview_float_micro,
    preview_float_percentile_bps: detail.preview_float_percentile_bps,
    preview_float_tier: detail.preview_float_tier,
    preview_float_badges: detail.preview_float_badges,
  })
  const previewStickers = detail.preview_stickers ?? []
  const stickerSlots = stickerSlotsAllowed(detail)
  return {
    displayName,
    bestAsk,
    bestBid,
    askQty,
    askQtyLabel,
    bidQty,
    variantLine,
    currentVariantSku,
    reference,
    liveAsk,
    previewWear,
    previewEdition,
    floats,
    previewStickers,
    stickerSlots,
  }
}

export type MarketDetailView = ReturnType<typeof buildDetailView>

export function useMarketDetailPage() {
  const { sku } = useParams<{ sku: string }>()
  const [searchParams] = useSearchParams()
  const detailQuery = useMarketDetail(sku)
  const watchlist = useWatchlist(true)
  const toggleWatch = useToggleWatchlist()
  const basket = useBasket()
  const toast = useToast()
  const [ordersOpen, setOrdersOpen] = useState(false)
  const [autoBuyOpen, setAutoBuyOpen] = useState(false)
  const [tab, setTab] = useState<DetailTab>('ticket')
  const [ticketPrefill, setTicketPrefill] = useState<(DepthSelection & { nonce: number }) | null>(
    null,
  )
  const advancedSectionRef = useRef<HTMLElement | null>(null)

  const openOrderTicket = () => {
    setTab('ticket')
    window.requestAnimationFrame(() => {
      const reduced =
        typeof window !== 'undefined' &&
        window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
      advancedSectionRef.current?.scrollIntoView?.({
        behavior: reduced ? 'auto' : 'smooth',
        block: 'start',
      })
    })
  }

  const handleDepthSelect = (selection: DepthSelection) => {
    setTicketPrefill((previous) => ({
      ...selection,
      nonce: (previous?.nonce ?? 0) + 1,
    }))
    openOrderTicket()
  }

  const ticketParam = searchParams.get('ticket')
  const initialTicketMode: TicketMode | undefined =
    ticketParam === 'limit' ||
    ticketParam === 'market' ||
    ticketParam === 'ladder' ||
    ticketParam === 'iceberg' ||
    ticketParam === 'advanced'
      ? ticketParam
      : undefined
  const sideParam = searchParams.get('side')
  const initialTicketSide: 'buy' | 'sell' | undefined =
    sideParam === 'sell' ? 'sell' : sideParam === 'buy' ? 'buy' : undefined
  const detail = detailQuery.data
  const watched = (watchlist.data?.items ?? []).includes(sku ?? '')
  const view = detail ? buildDetailView(detail) : null

  const handleToggleWatch = (targetSku: string, next: boolean) => {
    if (toggleWatch.isPending) {
      return
    }
    toggleWatch.mutate(
      { sku: targetSku, watched: next },
      {
        onSuccess: (data) =>
          toast.success(
            data.toggle?.watched ?? next ? 'Added to your watchlist.' : 'Removed from your watchlist.',
            'Watchlist',
          ),
        onError: (error) => toast.error(errorMessage(error), 'Watchlist update failed'),
      },
    )
  }

  const addToBasket = () => {
    if (!detail || !view) return
    basket.addItem(
      {
        sku: detail.sku,
        name: view.displayName,
        image: detail.image,
        rarityColor: detail.rarity_color,
      },
      {
        kind: 'limit',
        side: 'buy',
        sku: detail.sku,
        price_cents: view.liveAsk,
        qty: 1,
      },
    )
    toast.success(
      `${view.displayName} added as a limit buy @ ${formatUsd(view.liveAsk)}. Open the basket to preview and execute.`,
      'Added to basket',
    )
  }

  return {
    detailQuery,
    detail,
    view,
    watchlist,
    toggleWatch,
    watched,
    ordersOpen,
    setOrdersOpen,
    autoBuyOpen,
    setAutoBuyOpen,
    tab,
    setTab,
    ticketPrefill,
    advancedSectionRef,
    initialTicketMode,
    initialTicketSide,
    openOrderTicket,
    handleDepthSelect,
    handleToggleWatch,
    addToBasket,
  }
}
