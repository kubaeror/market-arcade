import type {
  BootstrapResponse,
  CampaignItemView,
  DealSectionView,
  PromoCampaignView,
} from '../api/types'

export interface HeroSlideCopy {
  id: string
  eyebrow: string
  title: string
  subtitle: string
  badge?: string
  ctaLabel: string
  ctaLink: string
  accent?: string
  gradient?: string
  items?: CampaignItemView[]
}

/** Deals from `/api/vault/deals`, falling back to active campaign rows. */
export function dealSectionsFromSources(
  apiSections: DealSectionView[],
  campaigns: PromoCampaignView[],
): DealSectionView[] {
  if (apiSections.length > 0) {
    return apiSections.filter((section) => section.items.length > 0)
  }
  return campaigns
    .filter((campaign) => campaign.items.length > 0)
    .map((campaign) => ({
      id: `campaign:${campaign.id}`,
      title: campaign.title,
      subtitle: campaign.subtitle,
      badge: campaign.badge,
      kind: campaign.kind,
      theme: campaign.theme,
      accent: campaign.accent,
      gradient: campaign.gradient,
      campaign_id: campaign.id,
      cta: campaign.cta,
      items: campaign.items.slice(0, 8),
      total: campaign.items.length,
    }))
}

export function landingFallbackSlides(dealSections: DealSectionView[]): HeroSlideCopy[] {
  const items = dealSections.flatMap((section) => section.items).slice(0, 3)
  return [
    {
      id: 'fallback-storefront',
      eyebrow: 'THE VAULT730 SKIN MARKET',
      title: 'Buy, sell and trade CS2 skins.',
      subtitle:
        'One living player-driven economy: a real order book on the Market, daily Vault markdowns and instant buyback quotes. Pick a trader to enter.',
      badge: 'LIVE WORLD',
      ctaLabel: 'Play now',
      ctaLink: '/market',
      items,
    },
    {
      id: 'fallback-vault',
      eyebrow: 'VAULT730 STOREFRONT',
      title: 'Daily deals. Instant buyback.',
      subtitle:
        'Shop limited-stock promos from the house storefront and sell skins back for Vault Balance whenever intake is open.',
      ctaLabel: 'Shop VAULT730',
      ctaLink: '/vault?promo_only=true&sort=discount',
      accent: '#ccd2ff',
      gradient: 'linear-gradient(115deg, #4b2ed8 0%, #6450e6 38%, #806cf5 68%, #b7a7ff 100%)',
      items,
    },
  ]
}

export function vaultFallbackSlides(dealSections: DealSectionView[]): HeroSlideCopy[] {
  const items = dealSections.flatMap((section) => section.items).slice(0, 3)
  return [
    {
      id: 'vault-fallback-store',
      eyebrow: 'THE HOUSE STOREFRONT',
      title: 'Shop the Vault. Sell back in one click.',
      subtitle:
        'Live retail stock, limited-unit promos and dynamic buyback intake — all settled in Vault Balance with an atomically revalidated cart.',
      badge: 'VAULT730',
      ctaLabel: 'Browse sale shelf',
      ctaLink: '/vault?only_sale=1&sort=discount',
      items,
    },
    {
      id: 'vault-fallback-sell',
      eyebrow: 'INSTANT BUYBACK',
      title: 'Sell your skins to VAULT730.',
      subtitle:
        'Get a server-quoted buyback offer for unlocked inventory items, with live intake state, remaining stock caps and your daily quota shown upfront.',
      badge: 'INSTANT SELL',
      ctaLabel: 'Open inventory',
      ctaLink: '/inventory',
      accent: '#ccd2ff',
      gradient: 'linear-gradient(115deg, #4b2ed8 0%, #6450e6 38%, #806cf5 68%, #b7a7ff 100%)',
      items,
    },
  ]
}

export function worldCatalogStats(
  bootstrap: BootstrapResponse | undefined,
): Array<{ label: string; value: string }> {
  if (!bootstrap) {
    return []
  }
  return [
    { label: 'Catalog SKUs', value: bootstrap.catalog_counts.skus.toLocaleString('en-US') },
    { label: 'Base items', value: bootstrap.catalog_counts.base_items.toLocaleString('en-US') },
    { label: 'Categories', value: bootstrap.catalog_counts.categories.toLocaleString('en-US') },
    { label: 'Contacts', value: bootstrap.content_counts.contacts.toLocaleString('en-US') },
    { label: 'Quest contracts', value: bootstrap.content_counts.quests.toLocaleString('en-US') },
  ]
}
