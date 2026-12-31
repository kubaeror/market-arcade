import { Link } from 'react-router-dom'
import { CheckCircle2 } from 'lucide-react'

import type { BuybackResultResponse } from '../../api/types'
import { formatQty, formatSignedUsd, formatUsd } from '../../lib/format'
import type { SellReceiptLine } from '../../lib/sellReceipt'

export type { SellReceiptLine } from '../../lib/sellReceipt'

export function SellSuccessView({
  result,
  receiptLines = [],
  onClose,
}: {
  result: BuybackResultResponse
  receiptLines?: SellReceiptLine[]
  onClose: () => void
}) {
  const success = result
  return (
        <div className="space-y-4 text-center" data-testid="sell-success">
          <div className="mx-auto flex size-12 items-center justify-center rounded-full border border-profit/35 bg-profit/10 text-profit">
            <CheckCircle2 className="size-6" aria-hidden />
          </div>
          <div>
            <p className="font-display text-lg font-bold text-text">
              +{formatUsd(success.total_cents)} credited to Vault Balance
            </p>
            <p className="mt-1 text-xs text-text2">{success.message}</p>
          </div>
          {receiptLines.length > 0 && (
            <ul
              data-testid="sell-receipt-lines"
              className="space-y-1 rounded-card border border-line bg-bg/50 p-3 text-left text-xs"
            >
              {receiptLines.map((line, index) => (
                <li
                  key={`${line.name}-${index}`}
                  className="flex items-center justify-between gap-2"
                >
                  <span className="min-w-0 truncate text-text2" title={line.name}>
                    {line.name} <span className="num text-text3">×{formatQty(line.qty)}</span>
                  </span>
                  <span className="num shrink-0 font-semibold text-text">
                    {line.totalCents != null ? formatUsd(line.totalCents) : '—'}
                  </span>
                </li>
              ))}
            </ul>
          )}
          <div className="grid grid-cols-2 gap-2 rounded-card border border-line bg-bg/50 p-3 text-left text-xs sm:grid-cols-3">
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Total credited</p>
              <p className="num mt-0.5 font-semibold text-profit">
                {formatUsd(success.total_cents)}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Vault Balance after</p>
              <p className="num mt-0.5 font-semibold text-lavender">
                {formatUsd(success.balance_after_cents)}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">House reserve after</p>
              <p className="num mt-0.5 text-text2">{formatUsd(success.reserve_after_cents)}</p>
            </div>
            {success.counterparty_label && success.counterparty_balance_delta_cents != null && (
              <div data-testid="buyback-counterparty-receipt">
                <p className="text-[10px] tracking-wide text-text3 uppercase">Counterparty</p>
                <p className="mt-0.5 text-text2">
                  {success.counterparty_label}{' '}
                  <span className="num">{formatSignedUsd(success.counterparty_balance_delta_cents)}</span>
                </p>
              </div>
            )}
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Units sold</p>
              <p className="num mt-0.5 text-text2">
                {success.sold_instances.length + success.sold_stacks.reduce((sum, stack) => sum + stack.qty, 0)}
              </p>
            </div>
            <div className="col-span-2 sm:col-span-1">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Quota used</p>
              <p className="num mt-0.5 text-text2">
                {success.quota.used_units} / {success.quota.limit_units} units
              </p>
            </div>
          </div>
          <Link
            to="/inventory"
            onClick={onClose}
            className="inline-flex text-xs font-semibold text-lavender hover:underline"
          >
            Back to inventory
          </Link>
        </div>
  )
}
