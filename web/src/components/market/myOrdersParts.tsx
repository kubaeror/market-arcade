import { Link } from 'react-router-dom'
import { XCircle } from 'lucide-react'

import type { IcebergView, LadderView, OrderView } from '../../api/types'
import { shortRef } from '../../lib/actorLabels'
import { cn } from '../../lib/cn'
import { orderKindLabel, orderStatusLabel, sideLabel } from '../../lib/enumLabels'
import { formatQty, formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { TBody, TD, TH, THead, TR, Table } from '../ui/Table'

function resolvedName(
  row: { sku: string; display_name?: string | null },
  nameForSku?: (sku: string) => string | undefined,
): string {
  return itemDisplayName({
    display_name: row.display_name,
    name: nameForSku?.(row.sku),
    sku: row.sku,
  })
}

export function OrdersTable({
  orders,
  onCancel,
  cancellingId,
  nameForSku,
}: {
  orders: OrderView[]
  onCancel?: (order: OrderView) => void
  cancellingId?: string
  nameForSku?: (sku: string) => string | undefined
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
        {orders.map((order) => {
          const displayName = resolvedName(order, nameForSku)
          return (
          <TR key={order.id}>
            <TD>
              <div className="flex flex-col">
                <Link
                  to={`/market/${encodeURIComponent(order.sku)}`}
                  className="max-w-[190px] truncate font-display text-[11px] font-semibold text-text hover:text-lavender-dim"
                  title={displayName}
                  data-sku={order.sku}
                >
                  {displayName}
                </Link>
                <span className="num text-[10px] text-text3" title={order.id}>
                  Order {shortRef(order.id)}
                </span>
              </div>
            </TD>
            <TD>
              <Badge tone={order.side === 'buy' ? 'info' : 'loss'}>{sideLabel(order.side)}</Badge>
            </TD>
            <TD className="text-text2">{orderKindLabel(order.kind)}</TD>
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
                {orderStatusLabel(order.status)}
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
          )
        })}
      </TBody>
    </Table>
  )
}

export function LadderCard({
  ladder,
  onCancel,
  cancelling,
  nameForSku,
}: {
  ladder: LadderView
  onCancel: () => void
  cancelling: boolean
  nameForSku?: (sku: string) => string | undefined
}) {
  const active = ladder.status === 'open' || ladder.status === 'partial'
  const displayName = resolvedName(ladder, nameForSku)
  return (
    <div className="rounded-card border border-line bg-bg/40 p-3">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge tone={ladder.side === 'buy' ? 'info' : 'loss'}>{sideLabel(ladder.side)}</Badge>
            <Link
              to={`/market/${encodeURIComponent(ladder.sku)}`}
              className="truncate text-xs font-semibold text-text hover:text-lavender-dim"
              title={displayName}
              data-sku={ladder.sku}
            >
              {displayName}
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
              {orderStatusLabel(ladder.status)}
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
            title={`Order ID: ${child.order_id} · ${orderStatusLabel(child.status)}`}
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

export function IcebergCard({
  iceberg,
  onClose,
  nameForSku,
}: {
  iceberg: IcebergView
  onClose: () => void
  nameForSku?: (sku: string) => string | undefined
}) {
  const displayName = resolvedName(iceberg, nameForSku)
  return (
    <div className="rounded-card border border-line bg-bg/40 px-3 py-2.5 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="flex items-center gap-2">
          <Badge tone={iceberg.side === 'buy' ? 'info' : 'loss'}>
            {sideLabel(iceberg.side)}
          </Badge>
          <Link
            to={`/market/${encodeURIComponent(iceberg.sku)}`}
            onClick={onClose}
            className="font-medium text-text hover:text-lavender-dim"
            title={displayName}
            data-sku={iceberg.sku}
          >
            {displayName}
          </Link>
          <span className="num text-text2">@ {formatUsd(iceberg.price_cents)}</span>
        </span>
        <Badge tone={iceberg.status === 'open' ? 'profit' : 'neutral'}>
          {orderStatusLabel(iceberg.status)}
        </Badge>
      </div>
      <div className="num mt-2 flex flex-wrap gap-x-4 gap-y-1 text-[11px] text-text3">
        <span>Tip {formatQty(iceberg.tip_qty)}</span>
        <span>Total {formatQty(iceberg.total_qty)}</span>
        <span>Filled {formatQty(iceberg.filled_qty)}</span>
        <span>Hidden {formatQty(iceberg.hidden_qty)}</span>
        {iceberg.current_order_id && (
          <span className="text-text3" title={iceberg.current_order_id}>
            Tip order {shortRef(iceberg.current_order_id)}
          </span>
        )}
      </div>
    </div>
  )
}
