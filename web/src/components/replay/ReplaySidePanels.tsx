import { Link } from 'react-router-dom'
import { CalendarClock, ChevronLeft, ChevronRight, ClipboardList, Newspaper } from 'lucide-react'

import type { NewsArticle, OrderView } from '../../api/types'
import { orderStatusLabel } from '../../lib/enumLabels'
import { formatUsd, formatWorldTime } from '../../lib/format'
import { resolveSkuName, type SkuNameSource } from '../../lib/itemNames'
import { newsCategoryLabel, newsCategoryTone } from '../../lib/news'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { SkeletonRows } from '../ui/Skeleton'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

export function ReplaySidePanels({
  activeSku,
  selectedEventKind,
  headlinesLoading,
  snapshotHeadlines,
  ordersLoading,
  snapshotOrders,
  names,
}: {
  activeSku: string | null
  selectedEventKind: string
  headlinesLoading: boolean
  snapshotHeadlines: NewsArticle[]
  ordersLoading: boolean
  snapshotOrders: OrderView[]
  names?: SkuNameSource
}) {
  const activeSkuName = activeSku ? resolveSkuName(activeSku, names) : null
  return (
    <>
                    <Panel
                      title="Headlines at or before cursor"
                      subtitle={`${snapshotHeadlines.length} stor${snapshotHeadlines.length === 1 ? 'y' : 'ies'} in scope`}
                      icon={<Newspaper className="size-4" aria-hidden />}
                      tone="lavender"
                    >
                      {headlinesLoading ? (
                        <SkeletonRows rows={4} label="Loading replay details…" />
                      ) : snapshotHeadlines.length === 0 ? (
                        <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                          No newsroom stories recorded at or before the cursor for this scope.
                        </p>
                      ) : (
                        <ul className="max-h-[360px] space-y-2 overflow-y-auto pr-1">
                          {snapshotHeadlines.map((article) => (
                            <li key={article.id} className="rounded-card border border-line bg-bg/35 px-3 py-2 text-xs">
                              <div className="flex flex-wrap items-center gap-1.5">
                                <Badge tone={newsCategoryTone(article.category)} className="text-micro">
                                  {newsCategoryLabel(article.category)}
                                </Badge>
                                {article.is_rumor && <Badge tone="warn" className="text-micro">Rumour</Badge>}
                                <span className="num text-[10px] text-text3">
                                  {formatWorldTime(article.world_time_ms)}
                                </span>
                              </div>
                              <Link
                                to={`/news?article=${encodeURIComponent(article.id)}`}
                                className="mt-1 block font-display text-[11px] leading-snug font-semibold text-text hover:text-lavender-dim"
                              >
                                {article.headline}
                              </Link>
                              <p className="mt-0.5 line-clamp-2 text-[10px] leading-relaxed text-text2">
                                {article.lead}
                              </p>
                            </li>
                          ))}
                        </ul>
                      )}
                    </Panel>
  
                    <Panel
                      title="Your orders at or before cursor"
                      subtitle="Own order history for this SKU (public replay never exposes other profiles' private orders)"
                      icon={<ClipboardList className="size-4" aria-hidden />}
                    >
                      {ordersLoading ? (
                        <SkeletonRows rows={4} label="Loading replay context…" />
                      ) : snapshotOrders.length === 0 ? (
                        <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                          No own orders created at or before the cursor{activeSku ? ` for ${activeSkuName}` : ''}.
                        </p>
                      ) : (
                        <Table>
                          <THead>
                            <TR>
                              <TH>Created</TH>
                              <TH>SKU</TH>
                              <TH>Side</TH>
                              <TH>Kind</TH>
                              <TH className="text-right">Price</TH>
                              <TH className="text-right">Filled</TH>
                              <TH>Status</TH>
                            </TR>
                          </THead>
                          <TBody>
                            {snapshotOrders.slice(0, 50).map((order) => (
                              <TR key={order.id}>
                                <TD className="num whitespace-nowrap text-[10px] text-text3">
                                  {formatWorldTime(order.created_at_ms)}
                                </TD>
                                <TD
                                  className="num max-w-[120px] truncate text-[10px]"
                                  title={order.sku}
                                >
                                  {resolveSkuName(order.sku, names)}
                                </TD>
                                <TD>
                                  <Badge tone={order.side === 'buy' ? 'info' : 'lavender'} className="text-micro uppercase">
                                    {order.side}
                                  </Badge>
                                </TD>
                                <TD className="text-[11px] capitalize">{order.kind}</TD>
                                <TD className="num text-right">
                                  {order.price_cents != null ? formatUsd(order.price_cents) : 'market'}
                                </TD>
                                <TD className="num text-right">
                                  {order.filled_qty}/{order.qty}
                                </TD>
                                <TD>
                                  <Badge
                                    tone={
                                      order.status === 'filled'
                                        ? 'profit'
                                        : order.status === 'open' || order.status === 'partially_filled'
                                          ? 'info'
                                          : 'neutral'
                                    }
                                    className="text-micro"
                                  >
                                    {orderStatusLabel(order.status)}
                                  </Badge>
                                </TD>
                              </TR>
                            ))}
                          </TBody>
                        </Table>
                      )}
                    </Panel>
  
                    {selectedEventKind === 'event' && (
                      <p className="flex items-start gap-2 rounded-card border border-line/70 bg-surface/60 px-3.5 py-2.5 text-[11px] text-text3">
                        <CalendarClock className="mt-0.5 size-3.5 shrink-0 text-lavender" aria-hidden />
                        Macro/news events have no tape prints of their own here; use linked SKU chips
                        in the Newsroom article to open a market-specific replay.
                      </p>
                    )}
                    <div className="flex items-center justify-between gap-2 px-1 text-[10px] text-text3">
                      <span className="inline-flex items-center gap-1">
                        <ChevronLeft className="size-3" aria-hidden /> Select events on the left
                      </span>
                      <span className="num">Replay is purely read-only — no world state is mutated.</span>
                      <ChevronRight className="size-3" aria-hidden />
                    </div>
    </>
  )
}
