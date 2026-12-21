import { Flame, Timer, X } from 'lucide-react'

import type { PromoCampaignView } from '../../api/types'
import { formatDiscountBps, formatUsd } from '../../lib/format'
import { Countdown } from '../ui/Countdown'

/** Context banner shown when `/vault` is filtered by a campaign CTA link. */
export function VaultCampaignBanner({
  campaign,
  worldTimeMs,
  onClear,
}: {
  campaign: PromoCampaignView
  worldTimeMs: number
  onClear: () => void
}) {
  const filter = campaign.cta.filter
  const chips: string[] = []
  if (filter.promo_only) chips.push('On sale')
  if (filter.category) chips.push(filter.category.replace(/_/g, ' '))
  else if (filter.categories.length === 1) chips.push(filter.categories[0].replace(/_/g, ' '))
  else if (filter.categories.length > 1) {
    chips.push(filter.categories.map((item) => item.replace(/_/g, ' ')).join(' + '))
  }
  if (filter.collection) chips.push(filter.collection.replace(/^collection-set-/, ''))
  if (filter.max_price_cents != null) chips.push(`Under ${formatUsd(filter.max_price_cents)}`)

  return (
    <section
      aria-label="Active campaign filter"
      className="relative overflow-hidden rounded-card border border-purple/35 bg-gradient-to-r from-[#2b2145] via-surface to-surface px-4 py-3"
    >
      <div
        className="pointer-events-none absolute inset-y-0 left-0 w-1"
        style={{ background: campaign.accent || '#806cf5' }}
        aria-hidden
      />
      <div className="flex flex-wrap items-center gap-3">
        <span className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-purple/35 bg-purple/15 text-lavender">
          <Flame className="size-4" aria-hidden />
        </span>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-sm font-bold text-white">{campaign.title}</h2>
            {campaign.badge && (
              <span className="rounded-full bg-lavender px-2 py-0.5 text-[10px] font-extrabold text-[#14121b]">
                {campaign.badge}
              </span>
            )}
            {campaign.discount_bps.actual_bps > 0 && (
              <span className="num text-[11px] font-semibold text-mint">
                up to {formatDiscountBps(campaign.discount_bps.actual_bps)}
              </span>
            )}
            {campaign.ends_at_ms > worldTimeMs && (
              <span className="inline-flex items-center gap-1 text-[11px] text-text2">
                <Timer className="size-3" aria-hidden />
                <Countdown targetMs={campaign.ends_at_ms} nowMs={worldTimeMs} />
              </span>
            )}
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-1.5 text-[11px] text-text2">
            <span className="truncate">{campaign.subtitle}</span>
            {chips.map((chip) => (
              <span
                key={chip}
                className="rounded-full border border-purple/35 bg-purple/15 px-2 py-0.5 text-[10px] font-medium text-lavender"
              >
                {chip}
              </span>
            ))}
          </div>
        </div>
        <button
          type="button"
          onClick={onClear}
          className="inline-flex h-8 shrink-0 items-center gap-1 rounded-lg border border-line bg-raised px-2.5 text-[11px] font-medium text-text2 transition-colors hover:border-line-strong hover:text-white"
        >
          <X className="size-3.5" aria-hidden /> Clear campaign
        </button>
      </div>
    </section>
  )
}
