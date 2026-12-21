import { ShieldCheck } from 'lucide-react'

import type { QuotaSummary, VaultCategorySummary, VaultItemDetail } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatQty, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { IntakeStateBadge, QuotaSummaryLine } from './IntakeParts'

export function VaultDetailSidePanels({
  detail,
  quota,
  quotaReset,
  worldTimeMs,
  categoryStatus,
}: {
  detail: VaultItemDetail
  quota: QuotaSummary | null
  quotaReset: number | null
  worldTimeMs: number
  categoryStatus: VaultCategorySummary | undefined
}) {
  return (
    <>
          <Panel
            title="Intake & quota"
            subtitle="Dynamic house capacity, buyback factors and your rolling 24h quota"
            tone="gold"
          >
            <div className="space-y-3">
              <div className="flex flex-wrap items-center gap-2">
                <IntakeStateBadge state={detail.intake_state} scope="SKU" />
                <IntakeStateBadge state={detail.category_state} scope="Category" />
                {detail.provenance_eligible && (
                  <Badge tone="cyan">
                    <ShieldCheck className="size-3" aria-hidden /> Pedigree eligible
                  </Badge>
                )}
                {detail.quote.buyback_suspended && <Badge tone="loss">Buyback suspended</Badge>}
              </div>
              <QuotaSummaryLine
                quota={quota}
                resetAtMs={quotaReset}
                worldTimeMs={worldTimeMs}
              />
              {categoryStatus && (
                <div className="rounded-control border border-line bg-bg/40 px-3 py-2 text-[11px] text-text3">
                  <div className="flex items-center justify-between">
                    <span>Category cap usage · {categoryStatus.name}</span>
                    <span className="num text-text2">
                      {formatQty(categoryStatus.units)} / {formatQty(categoryStatus.max_units)} units
                    </span>
                  </div>
                  <div className="mt-1 h-1.5 overflow-hidden rounded-full bg-white/10">
                    <div
                      className={cn(
                        'h-full rounded-full',
                        categoryStatus.at_cap
                          ? 'bg-loss'
                          : categoryStatus.near_cap
                            ? 'bg-warn'
                            : 'bg-profit',
                      )}
                      style={{
                        width: `${Math.min(100, Math.round((categoryStatus.units / Math.max(1, categoryStatus.max_units)) * 100))}%`,
                      }}
                    />
                  </div>
                </div>
              )}
              <dl className="grid grid-cols-2 gap-x-3 gap-y-2 text-[11px]">
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Tier multiplier</dt>
                  <dd className="num mt-0.5 text-text">
                    {formatPercentBps(detail.quote.tier_multiplier_bps, { signed: false, decimals: 1 })}
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Reserve factor</dt>
                  <dd className="num mt-0.5 text-text">
                    {formatPercentBps(detail.quote.reserve_multiplier_bps, { signed: false, decimals: 1 })}
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Buyback margin</dt>
                  <dd className="num mt-0.5 text-text">
                    {formatPercentBps(detail.quote.buyback_margin_bps, { signed: false, decimals: 1 })}
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Normal buyback</dt>
                  <dd className="num mt-0.5 text-text2">
                    {detail.quote.normal_buyback_cents != null
                      ? formatUsd(detail.quote.normal_buyback_cents)
                      : '—'}
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Min margin guard</dt>
                  <dd className="num mt-0.5 text-text2">
                    {formatPercentBps(detail.quote.min_buyback_margin_bps, { signed: false, decimals: 1 })}
                  </dd>
                </div>
                <div>
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Target stock</dt>
                  <dd className="num mt-0.5 text-text2">
                    {(detail.quote.target_units_micro / 1_000_000).toFixed(1)} units
                  </dd>
                </div>
              </dl>
              <p className="text-[11px] leading-relaxed text-text3">
                Buyback is capped by a hard guard at{' '}
                <span className="num text-text2">
                  {formatPercentBps(10_000 - detail.quote.min_buyback_margin_bps, { signed: false, decimals: 0 })}
                </span>{' '}
                of the effective sale price (promos included). Items bought during a promo carry a
                capped buyback until resold on a public venue.
              </p>
            </div>
          </Panel>

          <Panel title="Quote breakdown" subtitle="Server-computed retail and buyback anchors">
            <dl className="grid grid-cols-2 gap-x-3 gap-y-2 text-[11px]">
              <div>
                <dt className="text-[10px] tracking-wide text-text3 uppercase">Retail sale</dt>
                <dd className="num mt-0.5 font-semibold text-gold">{formatUsd(detail.sale_cents)}</dd>
              </div>
              <div>
                <dt className="text-[10px] tracking-wide text-text3 uppercase">Reference</dt>
                <dd className="num mt-0.5 text-text2">{formatUsd(detail.reference_price_cents)}</dd>
              </div>
              <div>
                <dt className="text-[10px] tracking-wide text-text3 uppercase">Buyback quote</dt>
                <dd className="num mt-0.5 text-text">
                  {detail.buyback_cents != null ? formatUsd(detail.buyback_cents) : 'Unavailable'}
                </dd>
              </div>
              <div>
                <dt className="text-[10px] tracking-wide text-text3 uppercase">Liquidity tier</dt>
                <dd className="mt-0.5 text-text capitalize">{detail.liquidity_tier}</dd>
              </div>
              <div>
                <dt className="text-[10px] tracking-wide text-text3 uppercase">Demand score</dt>
                <dd className="num mt-0.5 text-text2">
                  {(detail.demand_score_bps / 100).toFixed(1)}%
                </dd>
              </div>
              <div>
                <dt className="text-[10px] tracking-wide text-text3 uppercase">Retail stock</dt>
                <dd className="num mt-0.5 text-text2">{formatQty(detail.stock_units)}</dd>
              </div>
            </dl>
          </Panel>
    </>
  )
}
