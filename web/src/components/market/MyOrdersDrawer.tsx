import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { Layers, ListOrdered, RefreshCw, Snowflake } from 'lucide-react'
import { useMutation, useQueryClient } from '@tanstack/react-query'

import { formatApiError } from '../../api/client'
import { marketApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import { useMyOrders } from '../../hooks/queries'
import { useCatalogNames } from '../../hooks/useCatalogNames'
import { cn } from '../../lib/cn'
import { itemDisplayName } from '../../lib/skuDisplay'
import { sideLabel } from '../../lib/enumLabels'
import { formatUsd, pluralize } from '../../lib/format'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Drawer } from '../ui/Drawer'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'

import { Tabs } from '../ui/Tabs'
import { describeOrder } from './myOrdersHelpers'
import { IcebergCard, LadderCard, OrdersTable } from './myOrdersParts'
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
        `Order cancelled — released ${formatUsd(data.released_cents)} and ${pluralize(data.released_units, 'unit')}.`,
        'Order cancelled',
      )
      setCancelTarget(null)
      refresh()
    },
    onError: (error) => {
      toast.error(
        formatApiError(error),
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
        `Ladder cancelled (${pluralize(data.cancelled_orders, 'open child order')}); released ${formatUsd(data.released_cents)}.`,
        'Ladder cancelled',
      )
      setCancelTarget(null)
      refresh()
    },
    onError: (error) => {
      toast.error(
        formatApiError(error),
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
  const orderSkus = useMemo(
    () => [
      ...(data?.items ?? []).map((item) => item.sku),
      ...(data?.ladders ?? []).map((ladder) => ladder.sku),
      ...(data?.icebergs ?? []).map((iceberg) => iceberg.sku),
    ],
    [data],
  )
  const catalogNames = useCatalogNames(orderSkus, undefined, open)
  const nameForSku = (sku: string) => catalogNames.get(sku)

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
          <SkeletonRows rows={6} label="Loading your orders…" />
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
              nameForSku={nameForSku}
              onCancel={(order) =>
                setCancelTarget({
                  type: 'order',
                  id: order.id,
                  label: describeOrder(order, nameForSku),
                })
              }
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
            <OrdersTable orders={historyOrders} nameForSku={nameForSku} />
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
                        nameForSku={nameForSku}
                        onCancel={() =>
                          setCancelTarget({
                            type: 'ladder',
                            id: ladder.id,
                            label: `${sideLabel(ladder.side)} ladder · ${itemDisplayName({
                              display_name: ladder.display_name,
                              name: nameForSku(ladder.sku),
                              sku: ladder.sku,
                            })} · ${ladder.steps} steps`,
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
                        <IcebergCard
                          key={iceberg.id}
                          iceberg={iceberg}
                          nameForSku={nameForSku}
                          onClose={onClose}
                        />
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
