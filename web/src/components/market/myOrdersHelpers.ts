import type { OrderView } from '../../api/types'
import { orderKindLabel, sideLabel } from '../../lib/enumLabels'
import { formatQty, formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'

export function describeOrder(
  order: OrderView,
  nameForSku?: (sku: string) => string | undefined,
): string {
  const price = order.price_cents != null ? ` @ ${formatUsd(order.price_cents)}` : ' (market)'
  const name = itemDisplayName({
    display_name: order.display_name,
    name: nameForSku?.(order.sku),
    sku: order.sku,
  })
  return `${sideLabel(order.side)} ${orderKindLabel(order.kind)} · ${name} · ${formatQty(order.qty)} units${price}`
}
