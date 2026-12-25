import { useEffect, useMemo, useState } from 'react'
import { ArrowRight, ChevronLeft, ChevronRight, Flame, Pause, Play, Timer, Zap } from 'lucide-react'

import type { CampaignItemView, PromoCampaignView } from '../../api/types'
import { cn } from '../../lib/cn'
import { itemDisplayName } from '../../lib/skuDisplay'
import { formatDiscountBps } from '../../lib/format'
import {
  campaignFallbackAvailableUnits,
  promoAvailabilityText,
} from '../../lib/availability'
import { rarityColor } from '../../lib/catalogFacets'
import { PURPLE_HERO_GRADIENT, heroAccentOverlay } from '../../lib/heroTheme'
import { isItemTradable } from '../../lib/tradability'
import { Countdown } from '../ui/Countdown'
import { IconButton } from '../ui/IconButton'
import { ItemImage } from '../ui/ItemImage'
import { Skeleton } from '../ui/Skeleton'

export interface FallbackHeroSlide {
  id: string
  eyebrow: string
  title: string
  subtitle: string
  badge?: string
  ctaLabel: string
  ctaLink: string
  accent?: string
  items?: CampaignItemView[]
}

interface HeroSlide {
  id: string
  eyebrow: string
  title: string
  subtitle: string
  badge: string
  ctaLabel: string
  ctaLink: string
  accent: string
  discountBps: number
  endsAtMs: number | null
  stockLeft: number | null
  stockTotal: number | null
  items: CampaignItemView[]
}

function campaignItems(campaign: PromoCampaignView): CampaignItemView[] {
  const bySku = new Map(
    campaign.items.filter(isItemTradable).map((item) => [item.sku, item]),
  )
  const ordered: CampaignItemView[] = []
  for (const sku of campaign.featured_skus) {
    const found = bySku.get(sku)
    if (found) {
      ordered.push(found)
      bySku.delete(sku)
    }
  }
  return [...ordered, ...bySku.values()]
}

function fromCampaign(campaign: PromoCampaignView): HeroSlide {
  const items = campaignItems(campaign)
  const explicitEffective =
    campaign.promo_available_units != null && Number.isFinite(campaign.promo_available_units)
      ? Math.max(0, campaign.promo_available_units)
      : null
  const legacyFallback = campaignFallbackAvailableUnits(items)
  const effectiveUnits = explicitEffective ?? legacyFallback
  return {
    id: campaign.id,
    eyebrow: campaign.eyebrow || 'LIVE NOW',
    title: campaign.title,
    subtitle: campaign.subtitle,
    badge: campaign.badge,
    ctaLabel: campaign.cta.label || 'Shop deals',
    ctaLink: campaign.cta.link || `/vault?campaign=${encodeURIComponent(campaign.id)}&promo_only=true`,
    accent: campaign.accent || '#806cf5',
    discountBps: campaign.discount_bps.actual_bps,
    endsAtMs: campaign.ends_at_ms,
    stockLeft:
      campaign.stock_total > 0 && effectiveUnits != null
        ? Math.min(campaign.stock_total, effectiveUnits)
        : null,
    stockTotal: campaign.stock_total > 0 && effectiveUnits != null ? campaign.stock_total : null,
    items,
  }
}

function fromFallback(slide: FallbackHeroSlide): HeroSlide {
  return {
    id: slide.id,
    eyebrow: slide.eyebrow,
    title: slide.title,
    subtitle: slide.subtitle,
    badge: slide.badge ?? '',
    ctaLabel: slide.ctaLabel,
    ctaLink: slide.ctaLink,
    accent: slide.accent ?? '#806cf5',
    discountBps: 0,
    endsAtMs: null,
    stockLeft: null,
    stockTotal: null,
    items: slide.items ?? [],
  }
}

export interface CampaignCarouselProps {
  campaigns: PromoCampaignView[]
  worldTimeMs: number
  loading?: boolean
  fallback: FallbackHeroSlide[]
  onShop: (link: string) => void
  onViewItem: (item: CampaignItemView) => void
  ariaLabel?: string
  headingLevel?: 'h1' | 'h2'
  /** Compact slot for below-catalog campaign shelves (Vault storefront). */
  compact?: boolean
}

/**
 * CS.MONEY-style full-width gradient hero carousel driven by real campaign
 * data: eyebrow/badge, headline, subtitle, countdown/stock chips, white CTA
 * pill and a right-hand montage of real campaign item images. Autoplay pauses
 * on hover/focus, has an explicit Pause/Play control (WCAG 2.2.2) and is
 * disabled for reduced-motion users.
 */
export function CampaignCarousel({
  campaigns,
  worldTimeMs,
  loading = false,
  fallback,
  onShop,
  onViewItem,
  ariaLabel = 'Featured VAULT730 campaigns',
  headingLevel = 'h1',
  compact = false,
}: CampaignCarouselProps) {
  const slides = useMemo<HeroSlide[]>(() => {
    const active = campaigns.filter((campaign) => campaign.state === 'active')
    if (active.length > 0) {
      return active.slice(0, 5).map(fromCampaign)
    }
    return fallback.map(fromFallback)
  }, [campaigns, fallback])

  const [index, setIndex] = useState(0)
  const [userPaused, setUserPaused] = useState(false)
  const [hoverPaused, setHoverPaused] = useState(false)
  const count = slides.length

  useEffect(() => {
    if (count <= 1 || userPaused || hoverPaused) {
      return
    }
    const reduced =
      typeof window !== 'undefined' &&
      window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
    if (reduced) {
      return
    }
    const timer = window.setInterval(() => setIndex((value) => (value + 1) % count), 6_500)
    return () => window.clearInterval(timer)
  }, [count, userPaused, hoverPaused])

  if (loading && count === 0) {
    return (
      <Skeleton
        className={cn(
          'w-full rounded-panel',
          compact ? 'h-[180px]' : 'h-[300px] md:h-[360px]',
        )}
      />
    )
  }

  if (count === 0) {
    return null
  }

  const safeIndex = Math.min(index, count - 1)
  const slide = slides[safeIndex]
  const montage = slide.items.slice(0, 3)
  const Heading = headingLevel

  return (
    <section aria-roledescription="carousel" aria-label={ariaLabel}>
      <div
        className="relative overflow-hidden rounded-panel border border-white/10 shadow-pop"
        onMouseEnter={() => setHoverPaused(true)}
        onMouseLeave={() => setHoverPaused(false)}
        onFocus={() => setHoverPaused(true)}
        onBlur={() => setHoverPaused(false)}
      >
        <div
          key={slide.id}
          className={cn(
            'relative animate-fade-in',
            compact ? 'min-h-[190px]' : 'min-h-[300px] md:min-h-[360px]',
          )}
          // Every hero slide keeps the purple storefront base; campaign accents are
          // restricted to badge/chip/glow overlays so green/orange/red never fills the hero.
          style={{ background: PURPLE_HERO_GRADIENT }}
          data-hero-gradient="purple"
          aria-roledescription="slide"
          aria-label={`${safeIndex + 1} of ${count}: ${slide.title}`}
        >
          <div
            className="pointer-events-none absolute inset-0"
            style={{
              background:
                'linear-gradient(90deg, rgba(16,15,20,0.86) 0%, rgba(16,15,20,0.58) 44%, rgba(16,15,20,0.12) 78%, rgba(16,15,20,0.2) 100%)',
            }}
            aria-hidden
          />
          <div
            className="pointer-events-none absolute inset-0"
            style={{ background: heroAccentOverlay(slide.accent) }}
            aria-hidden
          />
          <div
            className="pointer-events-none absolute -top-24 right-[18%] size-[420px] rounded-full opacity-30 blur-3xl"
            style={{ background: slide.accent }}
            aria-hidden
          />
          <HeroArt accent={slide.accent} />

          <div
            className={cn(
              'relative grid items-center gap-4 px-5 md:grid-cols-[minmax(0,1.05fr)_minmax(0,0.95fr)]',
              compact ? 'min-h-[190px] py-4 md:px-7' : 'min-h-[300px] py-7 md:min-h-[360px] md:px-12',
            )}
          >
            <div className="relative z-10 max-w-xl">
              <div className="flex flex-wrap items-center gap-2">
                <span className="inline-flex items-center gap-1.5 rounded-full border border-white/20 bg-white/12 px-2.5 py-1 text-micro font-bold tracking-[0.08em] text-lavender uppercase backdrop-blur">
                  <Zap className="size-3 fill-current" aria-hidden /> {slide.eyebrow}
                </span>
                {slide.badge && (
                  <span className="inline-flex items-center gap-1 rounded-full bg-white px-2.5 py-1 text-micro font-extrabold tracking-wide text-on-accent uppercase">
                    <Flame className="size-3" aria-hidden /> {slide.badge}
                  </span>
                )}
              </div>
              <Heading
                className={cn(
                  'mt-3 leading-[1.05] font-extrabold tracking-tight text-white',
                  compact ? 'text-xl sm:text-2xl' : 'text-[32px] md:text-[46px]',
                )}
              >
                {slide.title}
              </Heading>
              <p className="mt-3 max-w-lg text-sm leading-relaxed text-white/85">
                {slide.subtitle}
              </p>

              <div className="mt-4 flex flex-wrap items-center gap-2 text-micro text-white/85">
                {slide.discountBps > 0 && (
                  <span className="rounded-md border border-white/15 bg-black/25 px-2 py-1 font-semibold text-white backdrop-blur">
                    Up to {formatDiscountBps(slide.discountBps)}
                  </span>
                )}
                {slide.endsAtMs != null && (
                  <span className="inline-flex items-center gap-1 rounded-md border border-white/15 bg-black/25 px-2 py-1 backdrop-blur">
                    <Timer className="size-3" aria-hidden />
                    <Countdown targetMs={slide.endsAtMs} nowMs={worldTimeMs} className="text-white" />
                  </span>
                )}
                {slide.stockLeft != null && slide.stockTotal != null && (
                  <span
                    className={`num rounded-md border border-white/15 bg-black/25 px-2 py-1 backdrop-blur ${
                      slide.stockLeft > 0 ? '' : 'text-warn'
                    }`}
                  >
                    {promoAvailabilityText(slide.stockLeft, slide.stockTotal)}
                  </span>
                )}
              </div>

              <div className="mt-5 flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={() => onShop(slide.ctaLink)}
                  className="inline-flex h-10 items-center justify-center gap-2 rounded-control bg-white px-5 text-sm font-semibold text-on-accent transition-colors hover:bg-lavender"
                >
                  {slide.ctaLabel}
                  <ArrowRight className="size-4" aria-hidden />
                </button>
              </div>
            </div>

            <div className={cn('relative hidden h-full items-center justify-center md:flex', compact ? 'min-h-[150px]' : 'min-h-[280px]')}>
              {montage.length > 0 ? (
                <HeroMontage items={montage} onViewItem={onViewItem} compact={compact} />
              ) : (
                <div className="relative flex size-44 items-center justify-center rounded-panel border border-white/20 bg-black/25 shadow-pop backdrop-blur">
                  <img src="/vault-mark.svg" alt="" className="size-20" />
                </div>
              )}
            </div>
          </div>
        </div>

        {count > 1 && (
          <>
            <div className="pointer-events-none absolute inset-y-0 left-2 hidden items-center md:flex">
              <IconButton
                label="Previous campaign"
                size="md"
                tone="ghost"
                className="pointer-events-auto border border-white/20 bg-black/30 text-white hover:bg-black/50"
                onClick={() => setIndex((safeIndex - 1 + count) % count)}
              >
                <ChevronLeft className="size-4" />
              </IconButton>
            </div>
            <div className="pointer-events-none absolute inset-y-0 right-2 hidden items-center md:flex">
              <IconButton
                label="Next campaign"
                size="md"
                tone="ghost"
                className="pointer-events-auto border border-white/20 bg-black/30 text-white hover:bg-black/50"
                onClick={() => setIndex((safeIndex + 1) % count)}
              >
                <ChevronRight className="size-4" />
              </IconButton>
            </div>
          </>
        )}
      </div>

      {count > 1 && (
        <div className="mt-3 flex items-center justify-center gap-2">
          <div className="flex items-center gap-1.5" role="group" aria-label="Choose campaign slide">
            {slides.map((entry, slideIndex) => (
              <button
                key={entry.id}
                type="button"
                aria-label={`Show campaign ${slideIndex + 1}: ${entry.title}`}
                aria-current={slideIndex === safeIndex}
                onClick={() => setIndex(slideIndex)}
                className={cn(
                  'h-1.5 rounded-full transition-all',
                  slideIndex === safeIndex
                    ? 'w-6 bg-lavender-dim'
                    : 'w-1.5 bg-white/25 hover:bg-white/45',
                )}
              />
            ))}
          </div>
          <button
            type="button"
            aria-label={userPaused ? 'Play carousel autoplay' : 'Pause carousel autoplay'}
            aria-pressed={userPaused}
            onClick={() => setUserPaused((value) => !value)}
            className="inline-flex h-7 items-center gap-1 rounded-full border border-line bg-surface/80 px-2.5 text-micro font-semibold text-text2 transition-colors hover:border-purple/45 hover:text-white"
          >
            {userPaused ? (
              <Play className="size-3" aria-hidden />
            ) : (
              <Pause className="size-3" aria-hidden />
            )}
            {userPaused ? 'Play' : 'Pause'}
          </button>
        </div>
      )}
    </section>
  )
}

function HeroMontage({
  items,
  onViewItem,
  compact = false,
}: {
  items: CampaignItemView[]
  onViewItem: (item: CampaignItemView) => void
  compact?: boolean
}) {
  const layouts = [
    'left-[6%] top-[8%] w-[74%] rotate-[-8deg]',
    'right-[2%] bottom-[6%] w-[66%] rotate-[7deg]',
    'left-[0%] bottom-[2%] w-[46%] rotate-[4deg] opacity-90',
  ]
  return (
    <div className={cn('relative w-full max-w-[440px]', compact ? 'h-[150px]' : 'h-[280px]')}>
      <div
        className="pointer-events-none absolute inset-x-10 top-1/2 h-36 -translate-y-1/2 rounded-full bg-white/20 blur-3xl"
        aria-hidden
      />
      {items.map((item, position) => {
        const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
        return (
          <button
            key={item.sku}
            type="button"
            onClick={() => onViewItem(item)}
            aria-label={`View deal: ${displayName}`}
            className={cn(
              'group absolute flex aspect-[5/4] items-center justify-center rounded-2xl border border-white/15 bg-gradient-to-br from-white/18 to-white/5 p-2 shadow-[0_26px_50px_-20px_rgba(0,0,0,0.75)] backdrop-blur-[2px] transition-transform duration-300 hover:scale-[1.03]',
              layouts[position] ?? layouts[0],
            )}
          >
            <ItemImage
              image={item.image}
              alt={displayName}
              className="size-full"
              glowColor={rarityColor(item.rarity)}
              eager={position === 0}
            />
          </button>
        )
      })}
    </div>
  )
}

function HeroArt({ accent }: { accent: string }) {
  return (
    <div className="pointer-events-none absolute inset-0 overflow-hidden" aria-hidden>
      <div
        className="absolute top-[12%] left-[46%] size-64 rounded-full opacity-30 blur-2xl"
        style={{ background: accent }}
      />
      <svg
        className="absolute right-[8%] bottom-0 h-[78%] w-[46%] opacity-50"
        viewBox="0 0 420 340"
        fill="none"
        preserveAspectRatio="none"
      >
        <path
          d="M40 250 L135 150 L175 190 L255 70 L300 130 L395 20"
          stroke="rgba(255,255,255,0.35)"
          strokeWidth="2"
        />
        <path
          d="M90 320 L185 215 L220 255 L318 135 L350 175 L420 105"
          stroke={accent}
          strokeWidth="2.5"
          opacity="0.75"
        />
        <path
          d="M270 60 L250 92 L270 86 L248 124"
          stroke="rgba(255,255,255,0.65)"
          strokeWidth="2.5"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </svg>
      <div className="absolute inset-0 bg-[radial-gradient(circle_at_72%_35%,rgba(255,255,255,0.18),transparent_45%)]" />
    </div>
  )
}
