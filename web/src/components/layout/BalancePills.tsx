import { Link } from 'react-router-dom'
import { CreditCard, Gift } from 'lucide-react'

import type { MeResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { Tooltip } from '../ui/Tooltip'

/** Compact dual balance pills: Market + Vault (§13.2). Funds never move directly. */
export function BalancePills({
  me,
  onRedeem,
  compact = false,
}: {
  me: MeResponse | undefined
  onRedeem: () => void
  compact?: boolean
}) {
  const market = me?.balances.market_cents ?? 0
  const vault = me?.balances.vault_cents ?? 0
  const fundsTooltip =
    'Funds move between platforms only through trades. Market Balance settles Market fills and fees; Vault Balance settles VAULT730, lots and house services.'
  return (
    <div className="flex items-center gap-1">
      <Tooltip content={fundsTooltip}>
        <div
          className={cn(
            'inline-flex h-8 items-center gap-1.5 rounded-full border border-lavender-dim/25 bg-raised/80 px-2.5',
            compact && 'px-2',
          )}
          aria-label={`Market Balance ${formatUsd(market)}`}
        >
          <span
            className="flex size-4 shrink-0 items-center justify-center rounded-full bg-lavender-dim/20 text-micro font-bold text-lavender-dim"
            aria-hidden
          >
            M
          </span>
          {!compact && (
            <span className="hidden text-[10px] font-medium tracking-wide text-text3 uppercase xl:inline">
              Market
            </span>
          )}
          <span className="num text-[11.5px] font-semibold text-text">{formatUsd(market)}</span>
        </div>
      </Tooltip>
      <Tooltip content={fundsTooltip}>
        <div
          className={cn(
            'inline-flex h-8 items-center gap-1.5 rounded-full border border-purple/30 bg-raised/80 px-2.5',
            compact && 'px-2',
          )}
          aria-label={`Vault Balance ${formatUsd(vault)}`}
        >
          <span
            className="flex size-4 shrink-0 items-center justify-center rounded-full bg-purple/25 text-micro font-bold text-lavender"
            aria-hidden
          >
            V
          </span>
          {!compact && (
            <span className="hidden text-[10px] font-medium tracking-wide text-text3 uppercase xl:inline">
              Vault
            </span>
          )}
          <span className="num text-[11.5px] font-semibold text-text">{formatUsd(vault)}</span>
        </div>
      </Tooltip>
      <Link
        to="/credit"
        title="VAULT730 Credit / Lombard"
        aria-label="Open Credit / Lombard"
        className="hidden size-8 items-center justify-center rounded-full border border-line text-text2 transition-colors hover:border-lavender-dim/45 hover:text-lavender xl:inline-flex"
      >
        <CreditCard className="size-3.5" aria-hidden />
      </Link>
      <button
        type="button"
        onClick={onRedeem}
        className="inline-flex size-8 items-center justify-center rounded-full border border-line text-text2 transition-colors hover:border-mint/40 hover:text-mint"
        title="Redeem a VAULT730 voucher code"
        aria-label="Redeem code"
      >
        <Gift className="size-3.5" aria-hidden />
      </button>
    </div>
  )
}
