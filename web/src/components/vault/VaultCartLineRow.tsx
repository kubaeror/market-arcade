import { Link } from 'react-router-dom'
import { AlertTriangle, Trash2 } from 'lucide-react'

import { cn } from '../../lib/cn'
import { checkoutReasonLabel } from '../../lib/enumLabels'
import { formatQty, formatUsd } from '../../lib/format'
import {
  promoAvailabilityLabel,
  promoAvailabilityText,
} from '../../lib/availability'
import { instanceDisplayName, itemDisplayName } from '../../lib/skuDisplay'
import {
  isQuantityLineKind,
  type CartPreviewMatch,
  type VaultCartLine,
} from '../../lib/vaultCart'
import { Badge } from '../ui/Badge'
import { IconButton } from '../ui/IconButton'
import { ItemImage } from '../ui/ItemImage'
import { QuantityStepper } from '../ui/QuantityControls'

/** Single VAULT730 cart line with revalidated stock/price/promo/change state. */
export function VaultCartLineRow({
  line,
  match,
  submitting,
  onClose,
  onRemove,
  onUpdateQty,
}: {
  line: VaultCartLine
  match: CartPreviewMatch | undefined
  submitting: boolean
  onClose: () => void
  onRemove: () => void
  onUpdateQty: (qty: number) => void
}) {
  const displayName = itemDisplayName({ name: line.name, sku: line.sku })
  const previewLine = match?.line
  const changed = match?.change
  const available = previewLine?.available ?? line.stockLimit ?? line.qty
  const unitPrice = previewLine?.unit_price_cents ?? line.unitPriceCents
  const lineTotal = previewLine?.line_total_cents ?? unitPrice * line.qty
  const invalidLine = previewLine ? !previewLine.valid : false
  const promoText = previewLine?.promo_id
    ? promoAvailabilityText(
        previewLine.promo_available_units ??
          (isQuantityLineKind(previewLine.kind) ? previewLine.available : null),
        previewLine.promo_qty_limit,
      )
    : null
  const promoLabel = promoAvailabilityLabel(promoText, unitPrice)
  const promoHasUnits =
    previewLine?.promo_id != null &&
    (previewLine.promo_available_units ??
      (isQuantityLineKind(previewLine.kind) ? previewLine.available : 0)) > 0
  const quantityLine = line.kind !== 'instance'

  return (
    <div
      className={cn(
        'rounded-card border p-2.5',
        changed || invalidLine || (previewLine && available < line.qty)
          ? 'border-warn/35 bg-warn/[0.04]'
          : 'border-line bg-canvas/45',
      )}
      data-testid="vault-cart-line"
    >
      <div className="flex items-start gap-2.5">
        <Link
          to={`/vault/${encodeURIComponent(line.sku)}`}
          onClick={onClose}
          className="size-14 shrink-0 overflow-hidden rounded-lg border border-line bg-bg"
          style={{
            background: `radial-gradient(100% 100% at 50% 0%, ${line.rarityColor}2c, var(--color-hero-to) 72%)`,
          }}
        >
          <ItemImage image={line.image} alt={displayName} className="size-full p-1" />
        </Link>
        <div className="min-w-0 flex-1">
          <div className="flex items-start justify-between gap-2">
            <div className="min-w-0">
              <Link
                to={`/vault/${encodeURIComponent(line.sku)}`}
                onClick={onClose}
                className="line-clamp-1 text-xs font-semibold text-text hover:text-lavender"
                title={displayName}
              >
                {displayName}
              </Link>
              <p className="mt-0.5 truncate text-micro text-text3">
                {line.kind === 'instance'
                  ? `${line.variantLine || 'Unique instance'} · ${instanceDisplayName(line.instanceId)}`
                  : line.variantLine || (line.kind === 'bulk' ? 'Bulk' : 'Stackable')}
              </p>
            </div>
            <IconButton
              label={`Remove ${displayName} from cart`}
              size="sm"
              tone="ghost"
              disabled={submitting}
              onClick={onRemove}
            >
              <Trash2 className="size-3.5" />
            </IconButton>
          </div>

          <div className="mt-2 flex flex-wrap items-end justify-between gap-2">
            <div className="min-w-[120px]">
              {quantityLine ? (
                <QuantityStepper
                  value={Math.min(line.qty, Math.max(1, available))}
                  min={1}
                  max={Math.max(1, available)}
                  onChange={onUpdateQty}
                  label={`Quantity for ${displayName}`}
                  disabled={submitting}
                  quickMax={false}
                />
              ) : (
                <span className="inline-flex items-center rounded-control border border-line bg-bg/60 px-2.5 py-1.5 text-micro text-text2">
                  Unique · qty 1
                </span>
              )}
              {quantityLine || promoText ? (
                <p
                  className={cn(
                    'num mt-1 text-micro',
                    promoText
                      ? promoHasUnits
                        ? 'text-text3'
                        : 'text-warn'
                      : 'text-text3',
                  )}
                  title={promoLabel ?? undefined}
                  aria-label={promoLabel ?? undefined}
                >
                  {promoText ?? `${formatQty(available)} available`}
                </p>
              ) : null}
            </div>
            <div className="text-right text-micro">
              <p className="num text-text2">
                {formatUsd(unitPrice)} <span className="text-text3">× {line.qty}</span>
              </p>
              <p className="num mt-0.5 text-sm font-semibold text-text">{formatUsd(lineTotal)}</p>
              {previewLine?.promo_id && (
                <Badge tone="profit" className="mt-1">
                  Promo applied
                </Badge>
              )}
            </div>
          </div>

          {changed && (
            <p className="mt-1.5 flex items-start gap-1.5 text-micro text-warn">
              <AlertTriangle className="mt-0.5 size-3 shrink-0" aria-hidden />
              <span>
                {checkoutReasonLabel(changed.reason)}
                {changed.expected_unit_price_cents != null &&
                changed.expected_unit_price_cents !== changed.current_unit_price_cents
                  ? `: ${formatUsd(changed.expected_unit_price_cents)} → ${formatUsd(changed.current_unit_price_cents)}`
                  : changed.reason === 'out_of_stock'
                    ? ` (${changed.available} available)`
                    : ''}
              </span>
            </p>
          )}
          {previewLine && !previewLine.valid && !changed && (
            <p className="mt-1.5 text-micro text-loss">
              {previewLine.reason
                ? `Unavailable (${checkoutReasonLabel(previewLine.reason)})`
                : 'Unavailable at checkout'}
            </p>
          )}
          {previewLine && previewLine.valid && available < line.qty && (
            <p className="mt-1.5 text-micro text-loss">
              Only {available} left — reduce quantity or return to cart.
            </p>
          )}
        </div>
      </div>
    </div>
  )
}
