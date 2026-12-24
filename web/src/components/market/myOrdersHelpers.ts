import type { OrderView } from '../../api/types'
import { orderKindLabel, sideLabel } from '../../lib/enumLabels'
import { formatQty, formatUsd } from '../../lib/format'
import { skuDisplayName } from '../../lib/skuDisplay'

export function describeOrder(order: OrderView): string {
  const price = order.price_cents != null ? ` @ ${formatUsd(order.price_cents)}` : ' (market)'
  return `${sideLabel(order.side)} ${orderKindLabel(order.kind)} · ${skuDisplayName(order.sku)} · ${formatQty(order.qty)} units${price}`
}
