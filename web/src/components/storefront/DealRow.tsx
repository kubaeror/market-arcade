import { ChevronRight } from 'lucide-react'

import type { CampaignItemView, DealSectionView } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionLabel, rarityColor, wearLabel } from '../../lib/catalogFacets'
import { formatDiscountBps } from '../../lib/format'
import type { SkinCardData } from '../../lib/skinCard'
import { itemDisplayName } from '../../lib/skuDisplay'
import { SkinCard } from '../skins/SkinCard'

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

/** Dense CS.MONEY-style item card for horizontal deal rows (shared SkinCard). */
export function DealCard({ item, onViewItem }: DealCardProps) {
  const color = rarityColor(item.rarity)
  const variant = variantTokens(item)
  const promo = item.promo_id != null
  const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
  const data: SkinCardData = {
    kind: item.stackable ? 'stackable' : 'unique_skin_variant',
    instance_id: null,
    sku: item.sku,
    qty: 1,
    name: displayName,
    base_name: item.base_name,
    image: item.image,
    rarity: item.rarity,
    rarity_color: color,
    category: item.category,
    collection_name: item.collection,
    wear: null,
    edition: null,
    float_micro: null,
    stickers: [],
    sticker_count: 0,
    price_cents: item.sale_price_cents,
    fvm_cents: item.fvm_cents,
    reference_price_cents: item.reference_price_cents,
    discount_vs_reference_bps: item.discount_bps,
    below_steam: item.sale_price_cents < item.reference_price_cents,
    promo_purchase: promo,
  }
  return (
    <div className="w-[168px] shrink-0 sm:w-[176px]">
      <SkinCard
        mode="market"
        item={data}
        onOpen={() => onViewItem(item)}
        openLabel={`View deal: ${displayName}`}
        variantLineOverride={variant || item.category || 'Item'}
        showSteamLine
        testId="deal-card"
        promoBadge={
          item.discount_bps > 0 ? (
            <span className="num rounded-md bg-lavender px-1.5 py-0.5 text-[11px] leading-none font-extrabold text-[#14121b] shadow-sm">
              {formatDiscountBps(item.discount_bps)}
            </span>
          ) : null
        }
      >
        {item.promo_remaining > 0 && promo && (
          <span className="num mt-1 block text-[10px] text-mint/90">
            {item.promo_remaining} left at promo price
          </span>
        )}
      </SkinCard>
    </div>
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
