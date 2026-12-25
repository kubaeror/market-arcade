import { Flame, Timer, X } from 'lucide-react'

import type { Category, PromoCampaignView } from '../../api/types'
import { collectionLabel } from '../../lib/catalogFacets'
import { categoryLabel } from '../../lib/enumLabels'
import { formatDiscountBps, formatUsd } from '../../lib/format'
import type { VaultFilters } from '../../lib/vaultFilters'
import { Countdown } from '../ui/Countdown'

/** Context banner shown when `/vault` is filtered by a campaign CTA link. */
export function VaultCampaignBanner({
  campaign,
  filters,
  categories = [],
  worldTimeMs,
  onClear,
}: {
  campaign: PromoCampaignView
  filters: VaultFilters
  categories?: Category[]
  worldTimeMs: number
  onClear: () => void
}) {
  const categoryName = (id: string) =>
    categories.find((category) => category.id === id)?.name ?? categoryLabel(id)
  // Render chips from the effective URL filters, not the campaign definition,
  // so clearing a campaign-derived filter also removes its banner chip.
  const chips: string[] = []
  if (filters.onlySale) chips.push('On sale')
  if (filters.category) chips.push(categoryName(filters.category))
  else if (filters.categories) {
    const list = filters.categories.split(',').filter(Boolean)
    if (list.length > 0) {
      chips.push(list.map(categoryName).join(' + '))
    }
  }
  if (filters.collection) chips.push(collectionLabel(filters.collection))
  if (filters.priceMaxCents) chips.push(`Under ${formatUsd(Number(filters.priceMaxCents))}`)

  return (
    <section
      aria-label="Active campaign filter"
      className="relative overflow-hidden rounded-card border border-purple/35 bg-gradient-to-r from-hero-from via-surface to-surface px-4 py-3"
    >
      <div
        className="pointer-events-none absolute inset-y-0 left-0 w-1"
        style={{ background: campaign.accent || 'var(--color-purple)' }}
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
              <span className="rounded-full bg-lavender px-2 py-0.5 text-micro font-extrabold text-on-accent">
                {campaign.badge}
              </span>
            )}
            {campaign.discount_bps.actual_bps > 0 && (
              <span className="num text-micro font-semibold text-mint">
                up to {formatDiscountBps(campaign.discount_bps.actual_bps)}
              </span>
            )}
            {campaign.ends_at_ms > worldTimeMs && (
              <span className="inline-flex items-center gap-1 text-micro text-text2">
                <Timer className="size-3" aria-hidden />
                <Countdown targetMs={campaign.ends_at_ms} nowMs={worldTimeMs} />
              </span>
            )}
          </div>
          <div className="mt-1 flex flex-wrap items-center gap-1.5 text-micro text-text2">
            <span className="truncate">{campaign.subtitle}</span>
            {chips.map((chip) => (
              <span
                key={chip}
                className="rounded-full border border-purple/35 bg-purple/15 px-2 py-0.5 text-micro font-medium text-lavender"
              >
                {chip}
              </span>
            ))}
          </div>
        </div>
        <button
          type="button"
          onClick={onClear}
          className="inline-flex h-8 shrink-0 items-center gap-1 rounded-lg border border-line bg-raised px-2.5 text-micro font-medium text-text2 transition-colors hover:border-line-strong hover:text-white"
        >
          <X className="size-3.5" aria-hidden /> Clear campaign
        </button>
      </div>
    </section>
  )
}
