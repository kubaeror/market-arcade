import type { VaultItemDetail } from '../../api/types'
import { cn } from '../../lib/cn'
import {
  formatPercentBps,
  formatQty,
  formatUsd,
} from '../../lib/format'
import {
  NON_TRADABLE_REASON,
} from '../../lib/tradability'
import { PriceFlash } from '../ui/PriceFlash'
import type { VaultDetailHeroView } from './vaultDetailHeroModel'

interface VaultDetailHeroStatsProps {
  detail: VaultItemDetail
  soldOut: boolean
  offerPricing: VaultDetailHeroView['offerPricing']
  discount: number
  tradable: boolean
}

export function VaultDetailHeroStats({
  detail,
  soldOut,
  offerPricing,
  discount,
  tradable,
}: VaultDetailHeroStatsProps) {
  return (
    <div className="mt-4 grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-6">
      <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
        <p className="text-micro tracking-wide text-text3 uppercase">Vault price</p>
        <p className={cn('num mt-0.5 text-lg font-bold', soldOut ? 'text-text3' : 'text-white')}>
          {soldOut ? (
            'Sold out'
          ) : offerPricing ? (
            offerPricing.rangeLabel
          ) : (
            <PriceFlash valueCents={detail.sale_cents}>
              {formatUsd(detail.sale_cents)}
            </PriceFlash>
          )}
        </p>
        {offerPricing && (
          <p className="num mt-0.5 text-micro text-text3" data-testid="vault-detail-offer-summary">
            {offerPricing.offerCount} offers
            {offerPricing.depthUnits != null
              ? ` · ${formatQty(offerPricing.depthUnits)} units depth`
              : ''}
          </p>
        )}
      </div>
      <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
        <p className="text-micro tracking-wide text-text3 uppercase">Steam reference</p>
        <p className="num mt-0.5 text-sm text-text2 line-through decoration-text3/60">
          {formatUsd(detail.reference_price_cents)}
        </p>
      </div>
      {discount > 0 && (
        <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
          <p className="text-micro tracking-wide text-text3 uppercase">Discount</p>
          <p className="num mt-0.5 text-sm font-semibold text-mint">
            {formatPercentBps(discount, { signed: false, decimals: 1 })} below Steam
          </p>
        </div>
      )}
      <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
        <p className="text-micro tracking-wide text-text3 uppercase">Buyback quote</p>
        {!tradable ? (
          <p
            className="mt-0.5 text-sm font-semibold text-text2"
            title={NON_TRADABLE_REASON}
          >
            Not tradable
          </p>
        ) : detail.buyback_available && detail.buyback_cents != null ? (
          <p className="num mt-0.5 text-sm font-semibold text-mint">
            {formatUsd(detail.buyback_cents)}
          </p>
        ) : (
          <p className="mt-0.5 text-sm font-semibold text-loss">Not buying</p>
        )}
        {(detail.buyback_depth_units ?? 0) > 0 && (
          <p
            className="num mt-0.5 text-micro text-text3"
            data-testid="vault-buyback-depth"
          >
            {formatQty(detail.buyback_depth_units ?? 0)} units ·{' '}
            {detail.bid_levels?.length ?? 0} bid levels
          </p>
        )}
      </div>
      <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
        <p className="text-micro tracking-wide text-text3 uppercase">FVM</p>
        <p className="num mt-0.5 text-sm text-lavender-dim">{formatUsd(detail.fvm_cents)}</p>
      </div>
      <div className="rounded-lg border border-line bg-raised/50 px-3 py-2">
        <p className="text-micro tracking-wide text-text3 uppercase">Retail stock</p>
        <p className="num mt-0.5 text-sm text-text">
          {formatQty(detail.stock_units)} unit{detail.stock_units === 1 ? '' : 's'}
        </p>
      </div>
    </div>
  )
}
