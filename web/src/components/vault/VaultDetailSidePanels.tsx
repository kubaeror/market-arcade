import { Coins, Gauge, ShieldCheck } from 'lucide-react'

import type { QuotaSummary, VaultCategorySummary, VaultItemDetail } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatQty, formatUsd } from '../../lib/format'
import { NON_TRADABLE_REASON, NOT_TRADABLE_LABEL, isItemTradable } from '../../lib/tradability'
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
  const tradable = isItemTradable(detail)
  const quoteRows = [
    {
      label: 'Retail sale',
      value: formatUsd(detail.sale_cents),
      accent: 'text-lavender',
    },
    {
      label: 'Steam reference',
      value: formatUsd(detail.reference_price_cents),
      accent: 'text-text2',
    },
    {
      label: 'Buyback quote',
      value: !tradable
        ? 'Not tradable'
        : detail.buyback_cents != null
          ? formatUsd(detail.buyback_cents)
          : 'Unavailable',
      accent: !tradable
        ? 'text-text2'
        : detail.buyback_cents != null
          ? 'text-mint'
          : 'text-loss',
    },
    {
      label: 'Liquidity tier',
      value: detail.liquidity_tier,
      accent: 'text-text capitalize',
    },
    {
      label: 'Demand score',
      value: formatPercentBps(detail.demand_score_bps, { signed: false, decimals: 1 }),
      accent: 'text-text2',
    },
    {
      label: 'Retail stock',
      value: formatQty(detail.stock_units),
      accent: 'text-text2',
    },
  ]

  return (
    <div className="space-y-4">
      <Panel
        title={tradable ? 'Intake & quota' : 'Tradability'}
        subtitle={
          tradable
            ? 'Dynamic house capacity, buyback factors and your rolling 24h quota'
            : 'Keys, collectibles and souvenir-only stickers are not tradable; keys keep Vault retail purchase at normal price'
        }
        tone="brand"
        icon={<Gauge className="size-4" />}
        bodyClassName="space-y-3 p-3.5"
      >
        <div className="flex flex-wrap items-center gap-2">
          {tradable && (
            <>
              <IntakeStateBadge state={detail.intake_state} scope="SKU" />
              <IntakeStateBadge state={detail.category_state} scope="Category" />
            </>
          )}
          {!tradable && (
            <Badge tone="neutral" title={NON_TRADABLE_REASON}>
              {NOT_TRADABLE_LABEL}
            </Badge>
          )}
          {detail.provenance_eligible && (
            <Badge tone="lavender">
              <ShieldCheck className="size-3" aria-hidden /> Pedigree eligible
            </Badge>
          )}
          {tradable && detail.quote.buyback_suspended && (
            <Badge tone="loss">Buyback suspended</Badge>
          )}
        </div>

        {tradable ? (
          <>
            <QuotaSummaryLine quota={quota} resetAtMs={quotaReset} worldTimeMs={worldTimeMs} />

            {categoryStatus && (
              <div className="rounded-card border border-line bg-raised/50 px-3 py-2.5 text-[11px] text-text3">
                <div className="flex items-center justify-between gap-2">
                  <span>Category cap · {categoryStatus.name}</span>
                  <span className="num text-text2">
                    {formatQty(categoryStatus.units)} / {formatQty(categoryStatus.max_units)} units
                  </span>
                </div>
                <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-white/10">
                  <div
                    className={cn(
                      'h-full rounded-full',
                      categoryStatus.at_cap
                        ? 'bg-loss'
                        : categoryStatus.near_cap
                          ? 'bg-warn'
                          : 'bg-mint',
                    )}
                    style={{
                      width: `${Math.min(100, Math.round((categoryStatus.units / Math.max(1, categoryStatus.max_units)) * 100))}%`,
                    }}
                  />
                </div>
              </div>
            )}

            <dl className="grid grid-cols-2 gap-2 text-[11px]">
              {[
                {
                  label: 'Tier multiplier',
                  value: formatPercentBps(detail.quote.tier_multiplier_bps, {
                    signed: false,
                    decimals: 1,
                  }),
                },
                {
                  label: 'Reserve factor',
                  value: formatPercentBps(detail.quote.reserve_multiplier_bps, {
                    signed: false,
                    decimals: 1,
                  }),
                },
                {
                  label: 'Buyback margin',
                  value: formatPercentBps(detail.quote.buyback_margin_bps, {
                    signed: false,
                    decimals: 1,
                  }),
                },
                {
                  label: 'Normal buyback',
                  value:
                    detail.quote.normal_buyback_cents != null
                      ? formatUsd(detail.quote.normal_buyback_cents)
                      : '—',
                },
                {
                  label: 'Min margin guard',
                  value: formatPercentBps(detail.quote.min_buyback_margin_bps, {
                    signed: false,
                    decimals: 1,
                  }),
                },
                {
                  label: 'Target stock',
                  value: `${(detail.quote.target_units_micro / 1_000_000).toFixed(1)} units`,
                },
              ].map((row) => (
                <div
                  key={row.label}
                  className="rounded-lg border border-line bg-raised/50 px-2.5 py-2"
                >
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">{row.label}</dt>
                  <dd className="num mt-0.5 font-semibold text-text">{row.value}</dd>
                </div>
              ))}
            </dl>

            <p className="rounded-lg border border-line bg-canvas/40 px-3 py-2 text-[11px] leading-relaxed text-text3">
              Buyback is capped by a hard guard at{' '}
              <span className="num text-text2">
                {formatPercentBps(10_000 - detail.quote.min_buyback_margin_bps, {
                  signed: false,
                  decimals: 0,
                })}
              </span>{' '}
              of the effective sale price (promos included). Items bought during a promo carry a capped
              buyback until resold on a public venue.
            </p>
          </>
        ) : (
          <>
            <dl className="grid grid-cols-2 gap-2 text-[11px]">
              <div className="rounded-lg border border-line bg-raised/50 px-2.5 py-2">
                <dt className="text-[10px] tracking-wide text-text3 uppercase">Retail stock</dt>
                <dd className="num mt-0.5 font-semibold text-text">
                  {formatQty(detail.stock_units)} units
                </dd>
              </div>
              <div className="rounded-lg border border-line bg-raised/50 px-2.5 py-2">
                <dt className="text-[10px] tracking-wide text-text3 uppercase">Vault price</dt>
                <dd className="num mt-0.5 font-semibold text-text">
                  {formatUsd(detail.sale_cents)}
                </dd>
              </div>
            </dl>
            <p className="rounded-lg border border-line bg-canvas/40 px-3 py-2 text-[11px] leading-relaxed text-text3">
              {NON_TRADABLE_REASON} Buyback, promos, intake and trading are disabled; Vault retail
              purchase remains at normal price.
            </p>
          </>
        )}
      </Panel>

      <Panel
        title="Quote breakdown"
        subtitle="Server-computed retail and buyback anchors"
        icon={<Coins className="size-4" />}
        bodyClassName="p-2"
      >
        <dl className="divide-y divide-line/70">
          {quoteRows.map((row) => (
            <div key={row.label} className="flex items-center justify-between gap-3 px-2 py-2 text-xs">
              <dt className="text-[11px] text-text3">{row.label}</dt>
              <dd className={cn('num text-right font-semibold text-text', row.accent)}>{row.value}</dd>
            </div>
          ))}
        </dl>
      </Panel>
    </div>
  )
}
