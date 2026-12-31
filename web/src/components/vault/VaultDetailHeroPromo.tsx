import { Timer } from 'lucide-react'

import type { PromoView, VaultItemDetail } from '../../api/types'
import { cn } from '../../lib/cn'
import {
  formatQty,
  formatRateBps,
} from '../../lib/format'
import { Countdown } from '../ui/Countdown'
import { StockCapsMeter } from './IntakeParts'

interface VaultDetailHeroPromoProps {
  detail: VaultItemDetail
  activePromo: PromoView | null
  effectivePromoUnits: number | null
  promoText: string | null
  promoLabel: string | null
  promoHasUnits: boolean
  promoProgress: number
  worldTimeMs: number
}

export function VaultDetailHeroPromo({
  detail,
  activePromo,
  effectivePromoUnits,
  promoText,
  promoLabel,
  promoHasUnits,
  promoProgress,
  worldTimeMs,
}: VaultDetailHeroPromoProps) {
  return (
    <>
      {detail.description && (
        <p className="mt-3 max-w-3xl text-xs leading-relaxed text-text2">{detail.description}</p>
      )}

      {activePromo && (
        <div className="mt-3 max-w-xl rounded-card border border-purple/35 bg-purple/10 px-3 py-2">
          <div className="flex flex-wrap items-center justify-between gap-2 text-micro">
            <span className="inline-flex items-center gap-1.5 font-semibold text-lavender">
              <Timer className="size-3.5" aria-hidden /> Flash deal · allocation{' '}
              {formatQty(activePromo.qty_sold)} / {formatQty(activePromo.qty_limit)} sold
            </span>
            <Countdown
              targetMs={activePromo.end_at_ms}
              nowMs={worldTimeMs}
              prefix="Ends in"
              className="text-lavender-dim"
            />
          </div>
          <div
            className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-white/10"
            role="progressbar"
            aria-label="Promo allocation progress (raw counters)"
            aria-valuemin={0}
            aria-valuemax={Math.max(0, activePromo.qty_limit)}
            aria-valuenow={Math.max(0, Math.min(activePromo.qty_limit, activePromo.qty_sold))}
            title={`Promo allocation progress: ${formatQty(activePromo.qty_sold)} of ${formatQty(activePromo.qty_limit)} sold (${
              effectivePromoUnits != null ? `${formatQty(effectivePromoUnits)} currently purchasable` : 'no effective units'
            })`}
          >
            <div
              className="h-full rounded-full bg-gradient-to-r from-purple to-lavender"
              style={{ width: `${Math.max(0, promoProgress)}%` }}
            />
          </div>
          <p className={cn('num mt-1 text-micro', promoHasUnits ? 'text-text3' : 'text-warn')}>
            <span title={promoLabel ?? undefined} aria-label={promoLabel ?? undefined}>
              {promoText}
            </span>
            {promoHasUnits ? ' · promo purchases keep a capped Vault buyback guard' : ''}
          </p>
        </div>
      )}

      <div className="mt-4 grid gap-3 sm:grid-cols-2">
        <StockCapsMeter
          stock={detail.stock_units}
          softCap={detail.soft_cap_units}
          hardCap={detail.hard_cap_units}
        />
        <div className="space-y-1">
          <div className="flex items-center justify-between text-micro text-text3">
            <span>Stock health vs target</span>
            <span className="num">
              {formatRateBps(detail.stock_health_bps, 0)} ·{' '}
              {detail.days_of_supply >= 9999 ? 'no recent sales' : `${detail.days_of_supply}d supply`}
            </span>
          </div>
          <div className="h-2 overflow-hidden rounded-full bg-white/8">
            <div
              className="h-full rounded-full bg-gradient-to-r from-purple to-lavender"
              style={{ width: `${Math.min(100, Math.max(0, detail.stock_health_bps / 100))}%` }}
            />
          </div>
        </div>
      </div>
    </>
  )
}
