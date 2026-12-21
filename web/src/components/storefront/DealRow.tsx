import { ChevronRight, Flame } from 'lucide-react'

import type { CampaignItemView, DealSectionView } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionLabel, rarityColor, wearLabel } from '../../lib/catalogFacets'
import { formatDiscountBps, formatUsd } from '../../lib/format'
import { ItemImage } from '../ui/ItemImage'

/** Parses the wear/edition tokens encoded in a SKU for display when a row omits them. */
function variantTokens(item: CampaignItemView): string {
  if (item.stackable) {
    return 'Stackable'
  }
  const parts = item.sku.split('_')
  if (parts.length >= 3) {
    const edition = parts[parts.length - 1]
    const wear = parts[parts.length - 2]
    const wearShort = wear.toUpperCase()
    const wearFull = wearLabel(wear)
    const editionText = edition && edition !== 'normal' ? editionLabel(edition) : null
    const wearText =
      wearShort === 'FT' || wearShort === 'MW' || wearShort === 'FN' || wearShort === 'WW' || wearShort === 'BS'
        ? wearShort
        : wearFull
    return [wearText, editionText].filter(Boolean).join(' · ')
  }
  return item.collection || ''
}

export interface DealCardProps {
  item: CampaignItemView
  onViewItem: (item: CampaignItemView) => void
}

/** Dense CS.MONEY-style item card for horizontal deal rows. */
export function DealCard({ item, onViewItem }: DealCardProps) {
  const color = rarityColor(item.rarity)
  const variant = variantTokens(item)
  const promo = item.promo_id != null
  return (
    <article
      className="group w-[168px] shrink-0 overflow-hidden rounded-[12px] border border-line bg-surface transition-all duration-200 hover:-translate-y-0.5 hover:border-purple/45 hover:shadow-pop sm:w-[176px]"
      data-testid="deal-card"
      data-sku={item.sku}
    >
      <button
        type="button"
        onClick={() => onViewItem(item)}
        className="block w-full cursor-pointer text-left focus-visible:outline-offset-[-2px]"
      >
        <span
          className="relative block aspect-[5/4] overflow-hidden border-b border-line/70"
          style={{
            background: `radial-gradient(110% 95% at 50% 0%, ${color}2e 0%, #211f2a 70%)`,
          }}
        >
          <ItemImage
            image={item.image}
            alt={item.name}
            className="absolute inset-0 p-2.5"
            glowColor={color}
          />
          {item.discount_bps > 0 && (
            <span className="num absolute top-1.5 left-1.5 rounded-md bg-lavender px-1.5 py-0.5 text-[11px] leading-none font-extrabold text-[#14121b] shadow-sm">
              {formatDiscountBps(item.discount_bps)}
            </span>
          )}
          {promo && (
            <span className="absolute top-1.5 right-1.5 inline-flex items-center gap-0.5 rounded-md border border-mint/35 bg-[#100f14]/80 px-1 py-0.5 text-[9px] font-bold text-mint backdrop-blur">
              <Flame className="size-2.5" aria-hidden /> PROMO
            </span>
          )}
          <span
            aria-hidden
            className="absolute inset-x-0 bottom-0 h-[2px]"
            style={{ background: color }}
          />
        </span>
        <span className="block px-2.5 pt-2 pb-2.5">
          {variant && (
            <span className="num mb-1 block truncate text-[10px] text-text3">{variant}</span>
          )}
          <span className="line-clamp-2 block min-h-[34px] text-[12.5px] leading-snug font-semibold text-text">
            {item.name}
          </span>
          <span className="mt-1.5 flex items-baseline gap-1.5">
            <span className="num text-[15px] leading-none font-bold text-white">
              {formatUsd(item.sale_price_cents)}
            </span>
            {item.reference_price_cents > item.sale_price_cents && (
              <span className="num text-[10px] text-text3 line-through decoration-text3/60">
                {formatUsd(item.reference_price_cents)}
              </span>
            )}
          </span>
          {item.promo_remaining > 0 && promo && (
            <span className="num mt-1 block text-[10px] text-mint/90">
              {item.promo_remaining} left at promo price
            </span>
          )}
        </span>
      </button>
    </article>
  )
}

export interface DealRowProps {
  section: DealSectionView
  onShopLink: (link: string) => void
  onViewItem: (item: CampaignItemView) => void
  className?: string
}

/** Horizontal CS.MONEY-style deal section with heading, See all pill and scroll row. */
export function DealRow({ section, onShopLink, onViewItem, className }: DealRowProps) {
  if (section.items.length === 0) {
    return null
  }
  return (
    <section className={cn('min-w-0', className)} aria-labelledby={`deal-row-${section.id}`}>
      <div className="mb-3 flex items-end justify-between gap-3">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h2
              id={`deal-row-${section.id}`}
              className="text-[22px] leading-tight font-bold tracking-tight text-white md:text-[26px]"
            >
              {section.title}
            </h2>
            {section.badge && (
              <span className="inline-flex items-center gap-1 rounded-full border border-purple/40 bg-purple/15 px-2 py-0.5 text-[10px] font-bold tracking-wide text-lavender uppercase">
                <span
                  aria-hidden
                  className="size-1.5 rounded-full"
                  style={{ backgroundColor: section.accent || '#ccd2ff' }}
                />
                {section.badge}
              </span>
            )}
          </div>
          {section.subtitle && (
            <p className="mt-1 line-clamp-1 text-xs text-text2">{section.subtitle}</p>
          )}
        </div>
        <button
          type="button"
          onClick={() => onShopLink(section.cta.link)}
          className="inline-flex h-8 shrink-0 items-center gap-1 rounded-lg border border-line bg-raised px-3 text-[11.5px] font-semibold text-text transition-colors hover:border-line-strong hover:bg-raised2"
        >
          See all
          <ChevronRight className="size-3.5" aria-hidden />
        </button>
      </div>
      <div className="flex gap-2.5 overflow-x-auto pb-2 scrollbar-none">
        {section.items.map((item) => (
          <DealCard key={item.sku} item={item} onViewItem={onViewItem} />
        ))}
      </div>
    </section>
  )
}
