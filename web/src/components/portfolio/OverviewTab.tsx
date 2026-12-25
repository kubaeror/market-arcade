import { useMemo } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, BarChart3, Coins, PieChart as PieIcon } from 'lucide-react'

import type { MarketItemSummary } from '../../api/types'
import { usePredictionPositions } from '../../hooks/predictionsQueries'
import { useInventory, useMarketTape, useMe } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { cn } from '../../lib/cn'
import {
  formatQty,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
} from '../../lib/format'
import { VENUE_LABEL, VENUE_TONE } from '../../lib/news'
import { Badge } from '../ui/Badge'
import { buttonClasses } from '../ui/buttonClasses'
import { Panel } from '../ui/Card'
import { DonutChart } from '../ui/DonutChart'
import { ItemImage } from '../ui/ItemImage'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { Usd } from '../ui/Usd'
import { NetWorthHistoryPanel } from './overview/NetWorthHistoryPanel'
import { OverviewHero } from './overview/OverviewHero'
import { OverviewSidePanels } from './overview/OverviewSidePanels'
import { BalanceRow } from './overview/overviewParts'
import { derivedRoiBps } from './overview/derivedRoi'
import { itemDisplayName } from '../../lib/skuDisplay'
import { isListedOrEscrowed, lockShortLabel } from '../../lib/locks'

const ALLOCATION_COLORS = [
  '#ccd2ff',
  '#806cf5',
  '#b7a7ff',
  '#26ff85',
  '#fac343',
  '#f05f75',
  '#a78bfa',
  '#f472b6',
]

export function OverviewTab({ worldTimeMs }: { worldTimeMs: number }) {
  const meQuery = useMe(true)
  const inventoryQuery = useInventory(true)
  const positionsQuery = usePredictionPositions(true)
  const me = meQuery.data
  const profileId = me?.id ?? ''
  const tapeQuery = useMarketTape({ actor: profileId || undefined, limit: 12 }, Boolean(profileId))
  const tapeItems = useMemo(
    () => (tapeQuery.data?.items ?? []).slice(0, 10),
    [tapeQuery.data?.items],
  )
  const tapeSkus = useMemo(() => {
    const unique = [...new Set(tapeItems.map((entry) => entry.sku))]
    return unique.slice(0, 12)
  }, [tapeItems])
  const tapeLookup = useSkuLookup(tapeSkus)

  const inventory = inventoryQuery.data
  const items = useMemo(() => inventory?.items ?? [], [inventory?.items])
  const inventoryValue = me?.inventory_fvm_cents ?? inventory?.total_value_cents ?? 0
  const predictionValue = positionsQuery.data?.total_value_cents ?? 0
  const allocation = useMemo(() => {
    const groups = new Map<string, number>()
    for (const item of items) {
      const label = item.category_name || item.category || 'Other'
      groups.set(label, (groups.get(label) ?? 0) + item.value_cents)
    }
    return [...groups.entries()]
      .map(([label, value]) => ({ label, value }))
      .sort((a, b) => b.value - a.value)
      .slice(0, 8)
      .map((entry, index) => ({
        ...entry,
        color: ALLOCATION_COLORS[index % ALLOCATION_COLORS.length],
      }))
  }, [items])
  const topPositions = useMemo(
    () => [...items].sort((a, b) => b.value_cents - a.value_cents).slice(0, 6),
    [items],
  )
  const externalInflows = me?.external_inflow_cents ?? 0
  const roiBps = me ? derivedRoiBps(me.net_worth_cents, externalInflows) : null

  if (meQuery.isLoading && !me) {
    return (
      <div className="panel-surface p-4">
        <SkeletonRows rows={8} label="Loading portfolio…" />
      </div>
    )
  }
  if (meQuery.isError && !me) {
    return (
      <ErrorState
        error={meQuery.error}
        title="Portfolio unavailable"
        onRetry={() => void meQuery.refetch()}
      />
    )
  }
  if (!me) {
    return null
  }

  return (
    <div className="space-y-4">
      <OverviewHero
        me={me}
        inventory={inventory}
        items={items}
        predictionValue={predictionValue}
        openPositions={positionsQuery.data?.total ?? 0}
        roiBps={roiBps}
        externalInflows={externalInflows}
      />

      <div className="grid grid-cols-1 gap-4 xl:grid-cols-[minmax(0,1.1fr)_minmax(0,0.9fr)] xl:items-start">
        <div className="min-w-0 space-y-4">
          <NetWorthHistoryPanel />

          <Panel
            title="Allocation by category"
            subtitle="Current inventory FVM distribution by category"
            icon={<PieIcon className="size-4" aria-hidden />}
            tone="lavender-dim"
          >
            {inventoryQuery.isLoading && !inventory ? (
              <SkeletonRows rows={4} label="Loading allocation…" />
            ) : allocation.length === 0 ? (
              <EmptyState
                title="No inventory to allocate yet"
                description="Buy your first skins on the Market or VAULT730 — allocation by category will appear here."
                action={
                  <Link to="/market" className={buttonClasses('market', 'sm')}>
                    Browse Market
                  </Link>
                }
              />
            ) : (
              <DonutChart
                segments={allocation}
                centerLabel="Inventory FVM"
                centerValue={formatUsd(inventoryValue)}
                size={170}
              />
            )}
            <div className="mt-3 grid gap-2 rounded-card border border-line bg-bg/40 p-3 text-[11px] sm:grid-cols-2">
              <BalanceRow label="Market Balance (available)" value={formatUsd(me.balances.market_cents)} />
              <BalanceRow label="Vault Balance (available)" value={formatUsd(me.balances.vault_cents)} />
              <BalanceRow label="Escrow — Market" value={formatUsd(me.escrow.market_cents)} />
              <BalanceRow label="Escrow — Vault" value={formatUsd(me.escrow.vault_cents)} />
              <BalanceRow label="Inventory FVM" value={formatUsd(inventoryValue || me.inventory_fvm_cents)} />
              <BalanceRow label="Prediction marks" value={formatUsd(predictionValue)} />
              <BalanceRow label="Liabilities (credit debt)" value={formatUsd(me.debt_cents)} tone="loss" />
              <BalanceRow label="Net worth" value={formatUsd(me.net_worth_cents)} bold />
            </div>
          </Panel>

          <Panel
            title="Top positions"
            subtitle="Largest inventory holdings by FVM"
            icon={<BarChart3 className="size-4" aria-hidden />}
            action={
              <Link to="/inventory" className="text-[11px] text-lavender-dim hover:underline">
                Full inventory
              </Link>
            }
          >
            {topPositions.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                No inventory positions yet.
              </p>
            ) : (
              <Table>
                <THead>
                  <TR>
                    <TH>Item</TH>
                    <TH className="text-right">Qty</TH>
                    <TH className="text-right">FVM value</TH>
                    <TH className="text-right">Unrealized P/L</TH>
                    <TH>Status</TH>
                  </TR>
                </THead>
                <TBody>
                  {topPositions.map((item) => {
                    const displayName = itemDisplayName({
                      name: item.name,
                      base_name: item.base_name,
                      sku: item.sku,
                      base_id: item.base_id,
                    })
                    return (
                      <TR key={`${item.kind}:${item.id}`}>
                        <TD>
                          <div className="flex items-center gap-2">
                            <ItemImage
                              image={item.image}
                              alt={displayName}
                              className="size-8 shrink-0 rounded-lg border border-line/60 bg-bg/50"
                            />
                            <div className="min-w-0">
                              <Link
                                to={`/market/${encodeURIComponent(item.sku)}`}
                                className="block max-w-[200px] truncate text-xs font-medium text-text hover:text-lavender-dim"
                                title={displayName}
                              >
                                {displayName}
                              </Link>
                              <span className="text-[10px] text-text3">{item.category_name}</span>
                            </div>
                          </div>
                        </TD>
                      <TD className="num text-right">{formatQty(item.qty)}</TD>
                      <TD className="num text-right font-medium"><Usd cents={item.value_cents} /></TD>
                      <TD
                        className={cn(
                          'num text-right',
                          item.pnl_cents >= 0 ? 'text-profit' : 'text-loss',
                        )}
                      >
                        {formatSignedUsd(item.pnl_cents)}
                      </TD>
                      <TD>
                        {(() => {
                          const listed = isListedOrEscrowed(item)
                          const lock = lockShortLabel(item, worldTimeMs)
                          const label = listed ? 'Listed' : lock ?? 'Available'
                          return (
                            <Badge
                              tone={
                                listed ? 'warn' : lock ? 'neutral' : 'profit'
                              }
                            >
                              {label}
                            </Badge>
                          )
                        })()}
                      </TD>
                    </TR>
                    )
                  })}
                </TBody>
              </Table>
            )}
          </Panel>

          <Panel
            title="Recent transactions"
            subtitle="Public fills involving your profile"
            icon={<Coins className="size-4" aria-hidden />}
            action={
              <Link to="/news?tab=tape" className="inline-flex items-center gap-1 text-[11px] text-lavender-dim hover:underline">
                Global Tape <ArrowRight className="size-3" aria-hidden />
              </Link>
            }
          >
            {tapeQuery.isLoading && !tapeQuery.data ? (
              <SkeletonRows rows={4} label="Loading transactions…" />
            ) : tapeItems.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                No public fills involving your profile yet. Market, VAULT730, Exchange and Lot House
                trades will appear here.
              </p>
            ) : (
              <ul className="space-y-1.5">
                {tapeItems.map((entry) => {
                  const isBuy = entry.buyer_id === me.id
                  const detail: MarketItemSummary | undefined = tapeLookup.get(entry.sku)
                  return (
                    <li key={entry.id}>
                      <Link
                        to={`/replay?sku=${encodeURIComponent(entry.sku)}&at=${entry.world_time_ms}`}
                        className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-line bg-bg/35 px-2.5 py-2 text-[11px] transition-colors hover:border-line-strong"
                      >
                        <div className="flex min-w-0 items-center gap-2">
                          <Badge tone={VENUE_TONE[entry.venue] ?? 'neutral'} className="text-micro">
                            {VENUE_LABEL[entry.venue] ?? entry.venue.toUpperCase()}
                          </Badge>
                          <span
                            className={cn(
                              'text-micro font-semibold uppercase',
                              isBuy ? 'text-lavender-dim' : 'text-lavender',
                            )}
                          >
                            {isBuy ? 'Buy' : 'Sell'}
                          </span>
                          <span
                            className="max-w-[190px] truncate text-text2"
                            title={itemDisplayName({ name: detail?.name, sku: entry.sku })}
                          >
                            {itemDisplayName({ name: detail?.name, sku: entry.sku })}
                          </span>
                        </div>
                        <div className="num flex items-center gap-2.5 text-[10px] text-text3">
                          <span>
                            {entry.qty} × {formatUsd(entry.unit_price_cents)}
                          </span>
                          <span className="text-text">{formatUsd(entry.gross_cents)}</span>
                          <span>{formatWorldTime(entry.world_time_ms)}</span>
                        </div>
                      </Link>
                    </li>
                  )
                })}
              </ul>
            )}
          </Panel>
        </div>

        <OverviewSidePanels items={items} worldTimeMs={worldTimeMs} />
      </div>
    </div>
  )
}
