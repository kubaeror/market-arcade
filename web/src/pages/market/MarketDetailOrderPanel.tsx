import { ListOrdered, ShoppingBasket } from 'lucide-react'

import { formatPercentBps, formatQty, formatUsd } from '../../lib/format'
import { Button } from '../../components/ui/Button'
import { Panel } from '../../components/ui/Card'
import { PriceFlash } from '../../components/ui/PriceFlash'
import { IndicativeBookPanel } from '../../components/market/IndicativeBookPanel'
import { MarketDepthPanel, type DepthSelection } from '../../components/market/MarketDepthPanel'
import { DetailStat } from './marketDetailParts'
import type { MarketDetailData, MarketDetailView } from './useMarketDetailPage'

export function MarketDetailOrderPanel({
  detail,
  view,
  onAddToBasket,
  onOpenOrders,
  onOpenOrderTicket,
  onDepthSelect,
}: {
  detail: MarketDetailData
  view: MarketDetailView
  onAddToBasket: () => void
  onOpenOrders: () => void
  onOpenOrderTicket: () => void
  onDepthSelect: (selection: DepthSelection) => void
}) {
  const { bestAsk, bestBid, askQty, bidQty } = view

  return (
    <Panel
      title="Order summary"
      subtitle="Instant buy or manage resting orders"
      tone="brand"
      bodyClassName="space-y-3 p-3.5"
    >
      <div className="grid grid-cols-2 gap-2">
        <DetailStat label="Best ask">
          {bestAsk != null ? (
            <>
              <PriceFlash valueCents={bestAsk}>{formatUsd(bestAsk)}</PriceFlash>
              {askQty != null && (
                <span className="block text-micro font-normal text-text3">
                  {formatQty(askQty)} available
                  {detail.best_ask_source ? ` · ${detail.best_ask_source}` : ''}
                </span>
              )}
              {(detail.ask_depth_units ?? 0) > 0 && (
                <span className="num block text-micro font-normal text-text3">
                  Depth {formatQty(detail.ask_depth_units ?? 0)} · {detail.ask_level_count ?? 0} levels
                </span>
              )}
            </>
          ) : (
            '—'
          )}
        </DetailStat>
        <DetailStat label="Best bid">
          {bestBid != null ? (
            <>
              {formatUsd(bestBid)}
              {bidQty != null && (
                <span className="block text-micro font-normal text-text3">
                  {formatQty(bidQty)} bid
                  {detail.best_bid_source ? ` · ${detail.best_bid_source}` : ''}
                </span>
              )}
              {(detail.bid_depth_units ?? 0) > 0 && (
                <span className="num block text-micro font-normal text-text3">
                  Depth {formatQty(detail.bid_depth_units ?? 0)} · {detail.bid_level_count ?? 0} levels
                </span>
              )}
            </>
          ) : (
            '—'
          )}
        </DetailStat>
        <DetailStat label="FVM">
          <PriceFlash valueCents={detail.fvm_cents}>
            {formatUsd(detail.fvm_cents)}
          </PriceFlash>
        </DetailStat>
        <DetailStat label="Spread">
          {detail.spread_bps != null
            ? formatPercentBps(detail.spread_bps, { signed: false, decimals: 1 })
            : '—'}
        </DetailStat>
      </div>
      <Button
        variant="primary"
        size="md"
        fullWidth
        onClick={onAddToBasket}
        leftIcon={<ShoppingBasket className="size-4" />}
      >
        {bestAsk != null ? `Buy · ${formatUsd(bestAsk)}` : 'Add limit buy to basket'}
      </Button>
      <div className="flex gap-2">
        <Button
          variant="secondary"
          size="sm"
          fullWidth
          onClick={onOpenOrders}
          leftIcon={<ListOrdered className="size-3.5" />}
        >
          My orders
        </Button>
        <Button
          variant="secondary"
          size="sm"
          fullWidth
          onClick={onOpenOrderTicket}
        >
          Order ticket
        </Button>
      </div>
      {detail.executable_book &&
      (detail.executable_book.executable ||
        detail.executable_book.bids.length > 0 ||
        detail.executable_book.asks.length > 0) ? (
        <MarketDepthPanel
          book={detail.executable_book}
          onSelectOffer={onDepthSelect}
        />
      ) : detail.indicative_book ? (
        <IndicativeBookPanel book={detail.indicative_book} />
      ) : null}
    </Panel>
  )
}
