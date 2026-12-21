import { Link } from 'react-router-dom'
import { CreditCard, Gift } from 'lucide-react'

import type { MeResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { Tooltip } from '../ui/Tooltip'

/** Dual balance pills: Market cyan + Vault gold (§13.2). Funds never move directly. */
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
  const fundsTooltip = 'Funds move between platforms only through trades. Market Balance settles Market fills and fees; Vault Balance settles VAULT730, lots and house services.'
  return (
    <div className="flex items-center gap-1.5">
      <Tooltip content={fundsTooltip}>
        <div
          className={cn(
            'inline-flex items-center gap-1.5 rounded-full border border-cyan/30 bg-cyan/8 py-1.5 pr-2.5 pl-2',
            compact && 'px-2',
          )}
          aria-label={`Market Balance ${formatUsd(market)}`}
        >
          <span
            className="flex size-5 shrink-0 items-center justify-center rounded-full border border-cyan/40 bg-cyan/12 text-[10px] font-bold text-cyan"
            aria-hidden
          >
            M
          </span>
          {!compact && (
            <span className="hidden text-[10px] leading-none tracking-wide whitespace-nowrap text-cyan/80 uppercase sm:inline">
              <span className="hidden xl:inline">Market Balance</span>
              <span className="xl:hidden">Market</span>
            </span>
          )}
          <span className="num text-xs font-semibold text-cyan">{formatUsd(market)}</span>
        </div>
      </Tooltip>
      <Tooltip content={fundsTooltip}>
        <div
          className={cn(
            'inline-flex items-center gap-1.5 rounded-full border border-gold/30 bg-gold/8 py-1.5 pr-2.5 pl-2',
            compact && 'px-2',
          )}
          aria-label={`Vault Balance ${formatUsd(vault)}`}
        >
          <span
            className="flex size-5 shrink-0 items-center justify-center rounded-full border border-gold/40 bg-gold/12 text-[10px] font-bold text-gold"
            aria-hidden
          >
            V
          </span>
          {!compact && (
            <span className="hidden text-[10px] leading-none tracking-wide whitespace-nowrap text-gold/80 uppercase sm:inline">
              <span className="hidden xl:inline">Vault Balance</span>
              <span className="xl:hidden">Vault</span>
            </span>
          )}
          <span className="num text-xs font-semibold text-gold">{formatUsd(vault)}</span>
        </div>
      </Tooltip>
      <Link
        to="/credit"
        title="VAULT730 Credit / Lombard"
        aria-label="Open Credit / Lombard"
        className="hidden h-8 items-center gap-1 rounded-full border border-line px-2 text-[11px] font-medium text-text2 transition-colors hover:border-gold/40 hover:text-gold sm:inline-flex"
      >
        <CreditCard className="size-3.5" aria-hidden />
        <span className="hidden 2xl:inline">Credit</span>
      </Link>
      <button
        type="button"
        onClick={onRedeem}
        className="inline-flex h-8 items-center gap-1 rounded-full border border-line px-2 text-[11px] font-medium text-text2 transition-colors hover:border-gold/40 hover:text-gold"
        title="Redeem a VAULT730 voucher code"
      >
        <Gift className="size-3.5" aria-hidden />
        <span className="hidden 2xl:inline">Redeem code</span>
        <span className="sr-only 2xl:hidden">Redeem code</span>
      </button>
    </div>
  )
}
