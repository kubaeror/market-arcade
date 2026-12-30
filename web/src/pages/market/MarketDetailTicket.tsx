import type { RefObject } from 'react'

import { Tabs } from '../../components/ui/Tabs'
import { AutoBuyRulesDrawer } from '../../components/market/AutoBuyRulesDrawer'
import { MyOrdersDrawer } from '../../components/market/MyOrdersDrawer'
import { OrderBookPanel } from '../../components/market/OrderBookPanel'
import { RecentTradesPanel } from '../../components/market/RecentTradesPanel'
import { OrderTicket, type TicketMode } from '../../components/market/ticket/OrderTicket'
import type { DepthSelection } from '../../components/market/MarketDepthPanel'
import {
  ConsensusWidget,
  DemandWidget,
  PriceStatsPanel,
} from '../../components/market/MarketWidgets'
import type { DetailTab, MarketDetailData, MarketDetailView } from './useMarketDetailPage'

export function AdvancedMarketSection({
  detail,
  view,
  tab,
  onTabChange,
  advancedSectionRef,
  ticketPrefill,
  initialTicketMode,
  initialTicketSide,
  onDepthSelect,
}: {
  detail: MarketDetailData
  view: MarketDetailView
  tab: DetailTab
  onTabChange: (tab: DetailTab) => void
  advancedSectionRef: RefObject<HTMLElement | null>
  ticketPrefill: (DepthSelection & { nonce: number }) | null
  initialTicketMode: TicketMode | undefined
  initialTicketSide: 'buy' | 'sell' | undefined
  onDepthSelect: (selection: DepthSelection) => void
}) {
  const { bestBid, bestAsk } = view

  return (
    <section
      ref={advancedSectionRef}
      id="market-advanced"
      aria-label="Advanced market data"
      className="scroll-mt-24 rounded-panel border border-line bg-surface/70 p-3 shadow-card md:p-4"
    >
      <Tabs
        ariaLabel="Advanced order book and ticket"
        variant="pills"
        value={tab}
        onChange={(value) => onTabChange(value as DetailTab)}
        items={[
          { id: 'ticket', label: 'Order ticket' },
          { id: 'book', label: 'Order book' },
          { id: 'trades', label: 'Recent trades' },
          { id: 'stats', label: 'Stats & demand' },
        ]}
      />
      <div className="mt-3 min-w-0" role="tabpanel">
        {tab === 'ticket' && (
          <div className="max-w-xl">
            <OrderTicket
              key={`${detail.sku}:${ticketPrefill?.nonce ?? 0}`}
              initialMode={initialTicketMode}
              initialSide={initialTicketSide}
              item={detail}
              bestBidCents={bestBid}
              bestAskCents={bestAsk}
              lastCents={detail.last_price_cents}
              worldTimeMs={detail.world_time_ms}
              prefill={ticketPrefill}
            />
          </div>
        )}
        {tab === 'book' && (
          <OrderBookPanel sku={detail.sku} onSelectOffer={onDepthSelect} />
        )}
        {tab === 'trades' && (
          <RecentTradesPanel sku={detail.sku} trades={detail.recent_trades} />
        )}
        {tab === 'stats' && (
          <div className="space-y-4">
            <PriceStatsPanel item={detail} />
            {(detail.demand != null || detail.consensus != null) && (
              <div className="grid gap-4 md:grid-cols-2">
                {detail.demand != null && <DemandWidget demand={detail.demand} />}
                {detail.consensus != null && <ConsensusWidget consensus={detail.consensus} />}
              </div>
            )}
          </div>
        )}
      </div>
    </section>
  )
}

export function MarketDetailDrawers({
  ordersOpen,
  autoBuyOpen,
  onCloseOrders,
  onCloseAutoBuy,
  detail,
  displayName,
}: {
  ordersOpen: boolean
  autoBuyOpen: boolean
  onCloseOrders: () => void
  onCloseAutoBuy: () => void
  detail: MarketDetailData
  displayName: string
}) {
  return (
    <>
      <MyOrdersDrawer open={ordersOpen} onClose={onCloseOrders} />
      <AutoBuyRulesDrawer
        open={autoBuyOpen}
        onClose={onCloseAutoBuy}
        presetSku={detail.sku}
        presetName={displayName}
      />
    </>
  )
}
