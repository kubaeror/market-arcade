import { ChevronRight } from 'lucide-react'

import { Button } from '../ui/Button'
import { SectionHeading } from '../ui/SectionHeading'

import type { CampaignItemView, DealSectionView } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionLabel, rarityColor, wearLabel } from '../../lib/catalogFacets'
import {
  campaignPromoAvailableUnits,
  promoAvailabilityLabel,
  promoAvailabilityText,
} from '../../lib/availability'
import type { SkinCardData } from '../../lib/skinCard'
import { itemDisplayName } from '../../lib/skuDisplay'
import { CardBadgeSet } from '../skins/CardParts'
import { SkinCard } from '../skins/SkinCard'
import { isItemTradable } from '../../lib/tradability'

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
  const tradable = isItemTradable(item)
  const promo = tradable && item.promo_id != null
  const effectivePromoUnits = campaignPromoAvailableUnits(item)
  const promoText = promoAvailabilityText(effectivePromoUnits, item.promo_qty_limit)
  const promoLabel = promoAvailabilityLabel(promoText, item.sale_price_cents)
  const promoHasUnits = effectivePromoUnits != null && effectivePromoUnits > 0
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
        topBadges={
          item.discount_bps > 0 ? (
            <CardBadgeSet discountBps={item.discount_bps} />
          ) : null
        }
      >
        {promo && promoText && (
          <span
            className={`num mt-1 block text-micro ${promoHasUnits ? 'text-mint/90' : 'text-warn'}`}
            title={promoLabel ?? undefined}
            aria-label={promoLabel ?? undefined}
          >
            {promoText}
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
  const items = section.items.filter(isItemTradable)
  if (items.length === 0) {
    return null
  }
  return (
    <section className={cn('min-w-0', className)} aria-labelledby={`deal-row-${section.id}`}>
      <SectionHeading
        id={`deal-row-${section.id}`}
        size="lg"
        title={section.title}
        badge={
          section.badge ? (
            <span className="inline-flex items-center gap-1 rounded-full border border-purple/40 bg-purple/15 px-2 py-0.5 text-micro font-bold tracking-wide text-lavender uppercase">
              <span
                aria-hidden
                className="size-1.5 rounded-full"
                style={{ backgroundColor: section.accent || 'var(--color-lavender)' }}
              />
              {section.badge}
            </span>
          ) : undefined
        }
        subtitle={section.subtitle}
        action={
          <Button
            variant="secondary"
            size="sm"
            onClick={() => onShopLink(section.cta.link)}
            rightIcon={<ChevronRight className="size-3.5" aria-hidden />}
          >
            See all
          </Button>
        }
        className="mb-3 items-start"
      />
      <div className="flex gap-2.5 overflow-x-auto pb-2 scrollbar-none">
        {items.map((item) => (
          <DealCard key={item.sku} item={item} onViewItem={onViewItem} />
        ))}
      </div>
    </section>
  )
}
