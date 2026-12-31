import { Link } from 'react-router-dom'
import { AlertTriangle, ShoppingCart } from 'lucide-react'

import type { VaultItemDetail } from '../../api/types'
import { formatQty, formatUsd } from '../../lib/format'
import { NON_TRADABLE_REASON } from '../../lib/tradability'
import { Button } from '../ui/Button'
import { QuantityStepper } from '../ui/QuantityControls'

interface VaultDetailHeroPurchaseProps {
  detail: VaultItemDetail
  tradable: boolean
  bulkPurchasable: boolean
  soldOut: boolean
  orderable: number
  effectiveQty: number
  displayName: string
  onQtyChange: (qty: number) => void
  onAddStackToCart: () => void
  onBuyStackNow: () => void
}

export function VaultDetailHeroPurchase({
  detail,
  tradable,
  bulkPurchasable,
  soldOut,
  orderable,
  effectiveQty,
  displayName,
  onQtyChange,
  onAddStackToCart,
  onBuyStackNow,
}: VaultDetailHeroPurchaseProps) {
  return (
    <>
      {bulkPurchasable ? (
        <div className="mt-4 space-y-2 rounded-card border border-line bg-bg/40 p-3">
          <div className="flex flex-wrap items-end justify-between gap-3">
            <div>
              <span className="mb-1 block text-micro font-medium text-text2">
                Quantity{' '}
                <span className="font-normal text-text3">
                  (max {formatQty(orderable)} —{' '}
                  {tradable ? 'bounded by stock / promo cap' : 'bounded by stock'})
                </span>
              </span>
              <QuantityStepper
                value={effectiveQty}
                min={1}
                max={Math.max(1, orderable)}
                onChange={onQtyChange}
                label={`${displayName} quantity`}
                disabled={soldOut}
                showSlider={orderable > 5 && orderable <= 500}
                presets={[1, 5, 10].filter(
                  (preset) => preset < orderable && preset !== effectiveQty,
                )}
              />
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <Button
                variant="secondary"
                size="md"
                disabled={soldOut}
                onClick={onAddStackToCart}
                leftIcon={<ShoppingCart className="size-4" />}
              >
                Add to cart
              </Button>
              <Button variant="primary" size="md" disabled={soldOut} onClick={onBuyStackNow}>
                {soldOut ? 'Sold out' : `Buy now · ${formatUsd(detail.sale_cents * effectiveQty)}`}
              </Button>
              {tradable ? (
                <Link
                  to={`/trade?search=${encodeURIComponent(detail.base_name)}`}
                  className="inline-flex h-10 items-center rounded-control border border-line bg-raised px-3 text-xs font-semibold text-text2 transition-colors hover:border-purple/45 hover:text-lavender"
                >
                  Trade
                </Link>
              ) : (
                <span title={NON_TRADABLE_REASON}>
                  <Button variant="secondary" size="md" disabled>
                    Trade unavailable
                  </Button>
                </span>
              )}
            </div>
          </div>
        </div>
      ) : (
        <div className="mt-4 flex flex-wrap items-center gap-2 rounded-card border border-line bg-bg/40 p-3 text-xs text-text2">
          <span className="min-w-0 flex-1">
            <span className="num font-semibold text-text">
              {detail.instances.length}
            </span>{' '}
            unique instance{detail.instances.length === 1 ? '' : 's'} in retail stock —
            choose float, pattern and stickers in the list below.
          </span>
          {tradable ? (
            <Link
              to={`/trade?search=${encodeURIComponent(detail.base_name)}`}
              className="inline-flex h-9 shrink-0 items-center rounded-control border border-line bg-raised px-3 text-xs font-semibold text-text2 transition-colors hover:border-purple/45 hover:text-lavender"
            >
              Trade
            </Link>
          ) : (
            <span title={NON_TRADABLE_REASON}>
              <Button variant="secondary" size="sm" disabled>
                Trade unavailable
              </Button>
            </span>
          )}
        </div>
      )}
      {!tradable && (
        <p role="note" className="mt-2 flex items-start gap-1.5 text-micro text-text2">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-warn" aria-hidden />
          {NON_TRADABLE_REASON} Vault retail purchase remains available at normal price.
        </p>
      )}
    </>
  )
}
