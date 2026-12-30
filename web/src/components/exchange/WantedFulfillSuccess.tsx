import { CheckCircle2 } from 'lucide-react'

import type { WantedFulfillResult } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatSignedUsd, formatUsd, pluralWord } from '../../lib/format'
import { fulfillmentStatusLabel } from '../../lib/enumLabels'

export function WantedFulfillSuccess({ result }: { result: WantedFulfillResult }) {
  return (
    <div className="space-y-3">
      <div className="flex items-start gap-3 rounded-card border border-profit/30 bg-profit/8 p-4">
        <CheckCircle2 className="mt-0.5 size-5 shrink-0 text-profit" aria-hidden />
        <div className="space-y-1 text-xs">
          <p className="font-display text-sm font-semibold text-text">{result.message}</p>
          <p className="text-text2">
            Delivered <span className="num text-text">{result.qty}</span> {pluralWord(result.qty, 'unit')} ·
            payout <span className="num text-profit">{formatUsd(result.payout_cents)}</span> · commission{' '}
            <span className="num text-text2">{formatUsd(result.commission_cents)}</span>
          </p>
          <p className="text-text2">
            Realized P&amp;L{' '}
            <span className={cn('num', result.realized_pnl_cents >= 0 ? 'text-profit' : 'text-loss')}>
              {formatSignedUsd(result.realized_pnl_cents)}
            </span>{' '}
            · {result.tape_ids.length} public {pluralWord(result.tape_ids.length, 'print')}
          </p>
          {result.counterparty_label && result.counterparty_balance_delta_cents != null && (
            <p className="text-text2" data-testid="wanted-fulfill-counterparty">
              {result.counterparty_label}{' '}
              <span className={cn('num', result.counterparty_balance_delta_cents >= 0 ? 'text-profit' : 'text-loss')}>
                {formatSignedUsd(result.counterparty_balance_delta_cents)}
              </span>{' '}
              · Your Vault{' '}
              <span className="num text-profit">
                {formatSignedUsd(result.profile_balance_delta_cents ?? result.payout_cents)}
              </span>
            </p>
          )}
          <p className="text-text3">
            Remaining on ad: <span className="num">{result.remaining_units}</span> · status{' '}
            {fulfillmentStatusLabel(result.status)}
          </p>
        </div>
      </div>
      <div className="rounded-card border border-line bg-bg/50 p-3 text-body-lg text-text3">
        Received items are delivered to the buyer with a 30-minute Market lock
        (available on Vault/Trade immediately, blocked on Market until it expires); your
        Vault Balance payout is available immediately after settlement.
      </div>
    </div>
  )
}
