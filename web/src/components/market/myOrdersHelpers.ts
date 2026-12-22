import type { OrderView } from '../../api/types'
import { formatQty, formatUsd } from '../../lib/format'

export function describeOrder(order: OrderView): string {
  const price = order.price_cents != null ? ` @ ${formatUsd(order.price_cents)}` : ' (market)'
  return `${order.side.toUpperCase()} ${order.kind} · ${order.sku} · ${formatQty(order.qty)} units${price}`
}

