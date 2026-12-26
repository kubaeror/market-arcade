import { AlertTriangle, ArrowRight } from 'lucide-react'

import type { CheckoutPreviewResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import { checkoutReasonLabel } from '../../lib/enumLabels'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { conflictConfirmable } from './cartConflict'

/**
 * Explicit revalidation conflict dialog for VAULT730 checkout. Lists every
 * changed line with old → current price/availability and the new total; the
 * player must either confirm the new total or return to the cart.
 */
export function CartConflictModal({
  open,
  preview,
  onReturn,
  onConfirm,
  loading = false,
  nameForSku,
}: {
  open: boolean
  preview: CheckoutPreviewResponse | null
  onReturn: () => void
  onConfirm: () => void
  loading?: boolean
  nameForSku?: (sku: string) => string | undefined
}) {
  if (!preview) {
    return null
  }
  const canConfirm = conflictConfirmable(preview)
  const shortfall = preview.sufficient ? 0 : preview.shortfall_cents
  return (
    <Modal
      open={open}
      onClose={onReturn}
      title={
        <span className="flex items-center gap-2">
          <AlertTriangle className="size-4 text-warn" aria-hidden /> Prices or stock changed
        </span>
      }
      description="The VAULT730 shelf moved since you added these items. Review every change before paying — nothing has been charged."
      size="lg"
      footer={
        <>
          <Button variant="secondary" onClick={onReturn} disabled={loading}>
            Return to cart
          </Button>
          <Button
            variant="primary"
            onClick={onConfirm}
            loading={loading}
            disabled={!canConfirm || shortfall > 0}
          >
            Confirm new total · {formatUsd(preview.total_cents)}
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        {preview.changed_lines.length > 0 ? (
          <ul className="space-y-2" data-testid="conflict-lines">
            {preview.changed_lines.map((change) => {
              const displayName =
                change.sku === 'total' || !change.sku
                  ? change.sku === 'total'
                    ? 'Order total'
                    : itemDisplayName({ display_name: change.display_name })
                  : itemDisplayName({
                      display_name: change.display_name,
                      name: nameForSku?.(change.sku),
                      sku: change.sku,
                    })
              return (
              <li
                key={`${change.index}-${change.reason}-${change.sku}`}
                className="rounded-card border border-warn/25 bg-warn/[0.04] p-3 text-xs"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="font-medium text-text">{displayName}</span>
                  <Badge tone={change.reason === 'price_changed' ? 'warn' : 'loss'}>
                    {checkoutReasonLabel(change.reason)}
                  </Badge>
                </div>
                <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] text-text3">
                  <span className="num inline-flex items-center gap-1.5">
                    <span>Was</span>
                    <span className="text-text2">
                      {change.expected_unit_price_cents != null
                        ? formatUsd(change.expected_unit_price_cents)
                        : '—'}
                    </span>
                    <ArrowRight className="size-3" aria-hidden />
                    <span>Now</span>
                    <span className={cn('font-semibold', 'text-warn')}>
                      {formatUsd(change.current_unit_price_cents)}
                    </span>
                  </span>
                  <span className="num">
                    Available now: <span className="text-text2">{change.available}</span>
                  </span>
                </div>
              </li>
              )
            })}
          </ul>
        ) : (
          <p className="rounded-card border border-warn/25 bg-warn/[0.04] p-3 text-xs text-warn">
            The order total changed from{' '}
            {preview.expected_total_cents != null
              ? formatUsd(preview.expected_total_cents)
              : 'the previous snapshot'}{' '}
            to {formatUsd(preview.total_cents)}. Confirm the new total to continue.
          </p>
        )}

        {!canConfirm && (
          <p className="rounded-card border border-loss/30 bg-loss/[0.05] p-3 text-xs text-loss">
            One or more lines are no longer available in the requested quantity. Return to cart to
            reduce or remove them before checking out.
          </p>
        )}

        {shortfall > 0 && (
          <p className="rounded-card border border-loss/30 bg-loss/[0.05] p-3 text-xs text-loss">
            Vault Balance is short by {formatUsd(shortfall)}. Redeem a code or sell items to
            VAULT730 Balance before confirming.
          </p>
        )}

        <div className="rounded-card border border-line bg-bg/50 p-3">
          <div className="grid grid-cols-2 gap-3 text-xs sm:grid-cols-4">
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Previous total</p>
              <p className="num mt-0.5 text-text2">
                {preview.expected_total_cents != null
                  ? formatUsd(preview.expected_total_cents)
                  : '—'}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">New total</p>
              <p className="num mt-0.5 font-semibold text-warn">
                {formatUsd(preview.total_cents)}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Vault Balance</p>
              <p className="num mt-0.5 text-text">{formatUsd(preview.balance_cents)}</p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Remaining</p>
              <p
                className={cn(
                  'num mt-0.5 font-semibold',
                  preview.balance_cents - preview.total_cents < 0 ? 'text-loss' : 'text-profit',
                )}
              >
                {formatUsd(preview.balance_cents - preview.total_cents)}
              </p>
            </div>
          </div>
        </div>
        <p className="text-[11px] text-text3">
          Confirming executes an all-or-nothing purchase at the new prices shown above. Stock is not
          reserved while the cart is open.
        </p>
      </div>
    </Modal>
  )
}
