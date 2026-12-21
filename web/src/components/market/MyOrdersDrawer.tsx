import { useState } from 'react'
import { Link } from 'react-router-dom'
import { Layers, ListOrdered, RefreshCw, Snowflake, XCircle } from 'lucide-react'
import { useMutation, useQueryClient } from '@tanstack/react-query'

import { errorMessage, isApiError } from '../../api/client'
import { marketApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import type { LadderView, OrderView } from '../../api/types'
import { useMyOrders } from '../../hooks/queries'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd, humanizeKey } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Drawer } from '../ui/Drawer'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { TBody, TD, TH, THead, TR, Table } from '../ui/Table'
import { Tabs } from '../ui/Tabs'
import { useToast } from '../ui/ToastContext'

type OrdersTab = 'open' | 'history' | 'ladders'
type CancelTarget = { type: 'order'; id: string; label: string } | { type: 'ladder'; id: string; label: string }

const isOpenStatus = (status: string) => status === 'open' || status === 'partially_filled'

export function MyOrdersDrawer({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [tab, setTab] = useState<OrdersTab>('open')
  const [cancelTarget, setCancelTarget] = useState<CancelTarget | null>(null)
  const query = useMyOrders('all', open)
  const queryClient = useQueryClient()
  const toast = useToast()

  const refresh = () => {
    void queryClient.invalidateQueries({ queryKey: queryKeys.market.myOrdersPrefix })
    void queryClient.invalidateQueries({ queryKey: ['market', 'items'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'book'] })
    void queryClient.invalidateQueries({ queryKey: queryKeys.me })
    void queryClient.invalidateQueries({ queryKey: queryKeys.status })
  }

  const cancelOrder = useMutation({
    mutationFn: (id: string) => marketApi.cancelOrder(id),
    onSuccess: (data) => {
      toast.success(
        `Order cancelled — released ${formatUsd(data.released_cents)} and ${formatQty(data.released_units)} unit(s).`,
        'Order cancelled',
      )
      setCancelTarget(null)
      refresh()
    },
    onError: (error) => {
      toast.error(
        isApiError(error) ? `${error.code}: ${error.message}` : errorMessage(error),
        'Could not cancel order',
      )
      setCancelTarget(null)
      refresh()
    },
  })

  const cancelLadder = useMutation({
    mutationFn: (id: string) => marketApi.cancelLadder(id),
    onSuccess: (data) => {
      toast.success(
        `Ladder cancelled (${data.cancelled_orders} open child order(s)); released ${formatUsd(data.released_cents)}.`,
        'Ladder cancelled',
      )
      setCancelTarget(null)
      refresh()
    },
    onError: (error) => {
      toast.error(
        isApiError(error) ? `${error.code}: ${error.message}` : errorMessage(error),
        'Could not cancel ladder',
      )
      setCancelTarget(null)
      refresh()
    },
  })

  const data = query.data
  const openOrders = (data?.items ?? []).filter((order) => isOpenStatus(order.status))
  const historyOrders = (data?.items ?? []).filter((order) => !isOpenStatus(order.status))
  const ladders = data?.ladders ?? []
  const icebergs = data?.icebergs ?? []
  const activeLadders = ladders.filter((ladder) => ladder.status === 'open' || ladder.status === 'partial')

  const confirming = cancelOrder.isPending || cancelLadder.isPending

  return (
    <>
      <Drawer
        open={open}
        onClose={onClose}
        width="lg"
        title="My orders"
        subtitle="Open quotes, terminal history, ladders and iceberg groups"
        footer={
          <div className="flex items-center justify-between gap-2">
            <Button
              variant="secondary"
              size="sm"
              leftIcon={<RefreshCw className={cn('size-3.5', query.isFetching && 'animate-spin')} />}
              onClick={() => void query.refetch()}
            >
              Refresh
            </Button>
            <Button variant="ghost" size="sm" onClick={onClose}>
              Close
            </Button>
          </div>
        }
      >
        <Tabs
          ariaLabel="My orders sections"
          variant="pills"
          value={tab}
          onChange={setTab}
          items={[
            { id: 'open', label: 'Open orders', count: openOrders.length },
            { id: 'history', label: 'History', count: historyOrders.length },
            { id: 'ladders', label: 'Ladders & icebergs', count: ladders.length + icebergs.length },
          ]}
          className="mb-4"
        />

        {query.isLoading ? (
          <SkeletonRows rows={6} />
        ) : query.isError ? (
          <ErrorState error={query.error} onRetry={() => void query.refetch()} compact />
        ) : tab === 'open' ? (
          openOrders.length === 0 ? (
            <EmptyState
              icon={<ListOrdered className="size-5" />}
              title="No open orders"
              description="Resting bids and asks appear here. Place a limit order or ladder from any item detail page."
              action={
                <Link to="/market" onClick={onClose} className="text-xs font-semibold text-lavender-dim hover:underline">
                  Browse the Market
                </Link>
              }
            />
          ) : (
            <OrdersTable
              orders={openOrders}
              onCancel={(order) => setCancelTarget({ type: 'order', id: order.id, label: describeOrder(order) })}
              cancellingId={cancelOrder.isPending ? cancelOrder.variables : undefined}
            />
          )
        ) : tab === 'history' ? (
          historyOrders.length === 0 ? (
            <EmptyState
              icon={<ListOrdered className="size-5" />}
              title="No order history yet"
              description="Filled and cancelled orders will be listed here."
            />
          ) : (
            <OrdersTable orders={historyOrders} />
          )
        ) : (
          <div className="space-y-4">
            {activeLadders.length === 0 && icebergs.length === 0 && ladders.length === 0 ? (
              <EmptyState
                icon={<Layers className="size-5" />}
                title="No ladders or icebergs"
                description="Ladders split quantity across 2–10 price steps. Icebergs show only a visible tip on the book."
              />
            ) : (
              <>
                {ladders.length > 0 && (
                  <div className="space-y-2">
                    <h3 className="micro-label text-text3">Ladders</h3>
                    {ladders.map((ladder) => (
                      <LadderCard
                        key={ladder.id}
                        ladder={ladder}
                        onCancel={() =>
                          setCancelTarget({
                            type: 'ladder',
                            id: ladder.id,
                            label: `${ladder.side.toUpperCase()} ladder · ${ladder.sku} · ${ladder.steps} steps`,
                          })
                        }
                        cancelling={cancelLadder.isPending && cancelLadder.variables === ladder.id}
                      />
                    ))}
                  </div>
                )}
                {icebergs.length > 0 && (
                  <div className="space-y-2">
                    <h3 className="micro-label flex items-center gap-1.5 text-text3">
                      <Snowflake className="size-3" aria-hidden /> Iceberg groups
                    </h3>
                    <div className="space-y-2">
                      {icebergs.map((iceberg) => (
                        <div
                          key={iceberg.id}
                          className="rounded-card border border-line bg-bg/40 px-3 py-2.5 text-xs"
                        >
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <span className="flex items-center gap-2">
                              <Badge tone={iceberg.side === 'buy' ? 'lavender-dim' : 'loss'}>
                                {iceberg.side.toUpperCase()}
                              </Badge>
                              <Link
                                to={`/market/${encodeURIComponent(iceberg.sku)}`}
                                onClick={onClose}
                                className="font-medium text-text hover:text-lavender-dim"
                              >
                                {iceberg.sku}
                              </Link>
                              <span className="num text-text2">@ {formatUsd(iceberg.price_cents)}</span>
                            </span>
                            <Badge tone={iceberg.status === 'open' ? 'profit' : 'neutral'}>
                              {humanizeKey(iceberg.status)}
                            </Badge>
                          </div>
                          <div className="num mt-2 flex flex-wrap gap-x-4 gap-y-1 text-[11px] text-text3">
                            <span>Tip {formatQty(iceberg.tip_qty)}</span>
                            <span>Total {formatQty(iceberg.total_qty)}</span>
                            <span>Filled {formatQty(iceberg.filled_qty)}</span>
                            <span>Hidden {formatQty(iceberg.hidden_qty)}</span>
                            {iceberg.current_order_id && (
                              <span className="text-text3">Tip order {iceberg.current_order_id}</span>
                            )}
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                )}
              </>
            )}
          </div>
        )}
      </Drawer>

      <ConfirmDialog
        open={cancelTarget != null}
        onClose={() => setCancelTarget(null)}
        onConfirm={() => {
          if (!cancelTarget) {
            return
          }
          if (cancelTarget.type === 'order') {
            cancelOrder.mutate(cancelTarget.id)
          } else {
            cancelLadder.mutate(cancelTarget.id)
          }
        }}
        title={cancelTarget?.type === 'ladder' ? 'Cancel ladder?' : 'Cancel order?'}
        description={cancelTarget?.label}
        confirmLabel={cancelTarget?.type === 'ladder' ? 'Cancel ladder' : 'Cancel order'}
        cancelLabel="Keep order"
        variant="danger"
        loading={confirming}
      >
        <p className="text-xs leading-relaxed text-text2">
          Remaining cash escrow or escrowed items are released back to your profile immediately. Any
          immediate fills already settled stay final.
        </p>
      </ConfirmDialog>
    </>
  )
}

function describeOrder(order: OrderView): string {
  const price = order.price_cents != null ? ` @ ${formatUsd(order.price_cents)}` : ' (market)'
  return `${order.side.toUpperCase()} ${order.kind} · ${order.sku} · ${formatQty(order.qty)} units${price}`
}

function OrdersTable({
  orders,
  onCancel,
  cancellingId,
}: {
  orders: OrderView[]
  onCancel?: (order: OrderView) => void
  cancellingId?: string
}) {
  return (
    <Table>
      <THead>
        <tr>
          <TH>Order</TH>
          <TH>Side</TH>
          <TH>Kind</TH>
          <TH className="text-right">Price</TH>
          <TH className="text-right">Filled / Qty</TH>
          <TH>Status</TH>
          <TH>Escrow</TH>
          {onCancel && <TH className="text-right">Action</TH>}
        </tr>
      </THead>
      <TBody>
        {orders.map((order) => (
          <TR key={order.id}>
            <TD>
              <div className="flex flex-col">
                <span className="font-display text-[11px] font-semibold text-text">{order.id}</span>
                <Link
                  to={`/market/${encodeURIComponent(order.sku)}`}
                  className="max-w-[170px] truncate text-[10px] text-text3 hover:text-lavender-dim"
                  title={order.sku}
                >
                  {order.sku}
                </Link>
              </div>
            </TD>
            <TD>
              <Badge tone={order.side === 'buy' ? 'lavender-dim' : 'loss'}>{order.side.toUpperCase()}</Badge>
            </TD>
            <TD className="text-text2 capitalize">{order.kind}</TD>
            <TD className="num text-right text-text">
              {order.price_cents != null ? formatUsd(order.price_cents) : 'MKT'}
            </TD>
            <TD className="num text-right text-text2">
              {formatQty(order.filled_qty)} / {formatQty(order.qty)}
              {order.average_fill_price_cents != null && (
                <span className="block text-[10px] text-text3">
                  avg {formatUsd(order.average_fill_price_cents)}
                </span>
              )}
            </TD>
            <TD>
              <Badge
                tone={
                  order.status === 'open'
                    ? 'info'
                    : order.status === 'partially_filled'
                      ? 'warn'
                      : order.status === 'filled'
                        ? 'profit'
                        : 'neutral'
                }
              >
                {humanizeKey(order.status)}
              </Badge>
            </TD>
            <TD className="num text-[11px] text-text3">
              {order.escrow_cash_cents > 0 && <span className="block">{formatUsd(order.escrow_cash_cents)}</span>}
              {order.escrow_units > 0 && <span className="block">{formatQty(order.escrow_units)} units</span>}
              {order.escrow_cash_cents === 0 && order.escrow_units === 0 && '—'}
            </TD>
            {onCancel && (
              <TD className="text-right">
                <Button
                  variant="ghost"
                  size="xs"
                  className="text-loss hover:bg-loss/10 hover:text-loss"
                  loading={cancellingId === order.id}
                  onClick={() => onCancel(order)}
                  leftIcon={<XCircle className="size-3.5" />}
                >
                  Cancel
                </Button>
              </TD>
            )}
          </TR>
        ))}
      </TBody>
    </Table>
  )
}

function LadderCard({
  ladder,
  onCancel,
  cancelling,
}: {
  ladder: LadderView
  onCancel: () => void
  cancelling: boolean
}) {
  const active = ladder.status === 'open' || ladder.status === 'partial'
  return (
    <div className="rounded-card border border-line bg-bg/40 p-3">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge tone={ladder.side === 'buy' ? 'lavender-dim' : 'loss'}>{ladder.side.toUpperCase()}</Badge>
            <Link
              to={`/market/${encodeURIComponent(ladder.sku)}`}
              className="truncate text-xs font-semibold text-text hover:text-lavender-dim"
            >
              {ladder.sku}
            </Link>
            <Badge
              tone={
                ladder.status === 'open'
                  ? 'info'
                  : ladder.status === 'partial'
                    ? 'warn'
                    : ladder.status === 'filled'
                      ? 'profit'
                      : 'neutral'
              }
            >
              {humanizeKey(ladder.status)}
            </Badge>
          </div>
          <p className="num mt-1.5 text-[11px] text-text2">
            {formatQty(ladder.total_qty)} units · {ladder.steps} steps · {ladder.distribution} ·{' '}
            {formatUsd(ladder.start_price_cents)} → {formatUsd(ladder.end_price_cents)}
          </p>
          <p className="num mt-0.5 text-[10px] text-text3">
            Filled {formatQty(ladder.filled_qty)} / {formatQty(ladder.total_qty)}
            {ladder.remaining_escrow_cents > 0 && ` · escrow ${formatUsd(ladder.remaining_escrow_cents)}`}
            {ladder.remaining_escrow_units > 0 && ` · escrow ${formatQty(ladder.remaining_escrow_units)} units`}
          </p>
        </div>
        {active && (
          <Button
            variant="ghost"
            size="xs"
            className="text-loss hover:bg-loss/10 hover:text-loss"
            loading={cancelling}
            onClick={onCancel}
            leftIcon={<XCircle className="size-3.5" />}
          >
            Cancel ladder
          </Button>
        )}
      </div>
      <div className="mt-2 flex flex-wrap gap-1.5">
        {ladder.children.map((child) => (
          <span
            key={child.order_id}
            className={cn(
              'num inline-flex items-center gap-1 rounded-md border px-1.5 py-0.5 text-[10px]',
              child.status === 'open' || child.status === 'partially_filled'
                ? 'border-purple/25 bg-purple/6 text-text2'
                : 'border-line bg-white/4 text-text3',
            )}
            title={`${child.order_id} · ${child.status}`}
          >
            {formatUsd(child.price_cents)} ×{formatQty(child.qty)}
            <span className="text-text3">
              ({formatQty(child.filled_qty)} filled)
            </span>
          </span>
        ))}
      </div>
    </div>
  )
}
