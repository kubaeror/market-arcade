import { useEffect, useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, ChevronLeft, ChevronRight, Flame, ShieldCheck } from 'lucide-react'

import type { MarketItemSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatDiscountBps, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { buttonClasses } from '../ui/Button'
import { IconButton } from '../ui/IconButton'
import { ItemImage } from '../ui/ItemImage'
import { Skeleton } from '../ui/Skeleton'

const FALLBACK_SLIDES: Array<{
  eyebrow: string
  title: string
  body: string
  cta: string
  to: string
  tone: 'cyan' | 'gold'
}> = [
  {
    eyebrow: 'The order book is live',
    title: 'Trade skins on a real book.',
    body: 'Limit, market, ladder and iceberg orders settle against a server-authoritative matching engine. Every fill prints to the Global Tape and moves the Steam reference and FVM.',
    cta: 'Explore the Market',
    to: '/market?sort=biggest_discount',
    tone: 'cyan',
  },
  {
    eyebrow: 'VAULT730 storefront',
    title: 'Buy the dip. Sell into the house.',
    body: 'Daily promotions, dynamic intake and instant buyback quotes — all settled in Vault Balance alongside the rest of the house services.',
    cta: 'Open VAULT730',
    to: '/vault730',
    tone: 'gold',
  },
]

export function HeroCarousel({
  items,
  loading,
  worldTimeMs,
}: {
  items: MarketItemSummary[]
  loading: boolean
  worldTimeMs: number
}) {
  const slides = useMemo(() => items.filter((item) => item.best_ask_cents != null).slice(0, 4), [items])
  const [index, setIndex] = useState(0)
  const [paused, setPaused] = useState(false)
  const count = slides.length

  useEffect(() => {
    if (index >= count && count > 0) {
      setIndex(0)
    }
  }, [count, index])

  useEffect(() => {
    if (count <= 1 || paused) {
      return
    }
    const reduced =
      typeof window !== 'undefined' &&
      window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
    if (reduced) {
      return
    }
    const timer = window.setInterval(() => setIndex((value) => (value + 1) % count), 6_000)
    return () => window.clearInterval(timer)
  }, [count, paused])

  if (loading) {
    return (
      <div className="panel-surface relative overflow-hidden p-6">
        <div className="grid gap-6 md:grid-cols-[1fr_320px] md:items-center">
          <div className="space-y-3">
            <Skeleton className="h-4 w-36" />
            <Skeleton className="h-10 w-3/4" />
            <Skeleton className="h-4 w-full max-w-xl" />
            <Skeleton className="h-4 w-2/3" />
            <Skeleton className="mt-4 h-10 w-40" />
          </div>
          <Skeleton className="h-52 w-full rounded-xl" />
        </div>
      </div>
    )
  }

  if (count === 0) {
    const slide = FALLBACK_SLIDES[0]
    return (
      <section className="panel-surface relative overflow-hidden border-cyan/25">
        <div className="bg-grid pointer-events-none absolute inset-0 opacity-40" aria-hidden />
        <div
          className="pointer-events-none absolute -top-32 -right-20 size-80 rounded-full opacity-30 blur-3xl"
          style={{ background: 'radial-gradient(circle, #39d0c3 0%, transparent 70%)' }}
          aria-hidden
        />
        <div className="relative grid gap-6 p-6 md:grid-cols-[1fr_260px] md:items-center md:p-8">
          <div>
            <Badge tone="cyan">
              <Flame className="size-3" aria-hidden /> {slide.eyebrow}
            </Badge>
            <h1 className="mt-3 max-w-2xl font-display text-3xl leading-tight font-bold tracking-tight md:text-4xl">
              {slide.title.split(' ').slice(0, -1).join(' ')}{' '}
              <span className="text-gradient-cyan">{slide.title.split(' ').slice(-1)}</span>
            </h1>
            <p className="mt-3 max-w-2xl text-sm leading-relaxed text-text2">{slide.body}</p>
            <div className="mt-5 flex flex-wrap gap-2">
              <Link to={slide.to} className={buttonClasses('market', 'md')}>
                {slide.cta} <ArrowRight className="size-4" aria-hidden />
              </Link>
              <Link
                to="/vault730"
                className={buttonClasses('secondary', 'md')}
              >
                Browse VAULT730
              </Link>
            </div>
          </div>
          <div className="relative hidden items-center justify-center md:flex">
            <div className="absolute size-48 rounded-full border border-cyan/20" aria-hidden />
            <div className="absolute size-64 rounded-full border border-line" aria-hidden />
            <div className="relative flex size-40 flex-col items-center justify-center rounded-2xl border border-line-strong bg-surface/80 shadow-pop">
              <img src="/vault-mark.svg" alt="" className="size-16" />
              <span className="mt-2 font-display text-sm font-bold tracking-wide">
                VAULT<span className="text-gold">730</span>
              </span>
              <span className="text-[10px] tracking-[0.2em] text-text3 uppercase">Market live</span>
            </div>
          </div>
        </div>
      </section>
    )
  }

  const current = slides[Math.min(index, count - 1)]
  const detailPath = `/market/${encodeURIComponent(current.sku)}?intent=buy`
  const rarity = current.rarity_color
  return (
    <section
      className="panel-surface relative overflow-hidden"
      aria-roledescription="carousel"
      aria-label="Featured market deals"
      onMouseEnter={() => setPaused(true)}
      onMouseLeave={() => setPaused(false)}
      onFocus={() => setPaused(true)}
      onBlur={() => setPaused(false)}
    >
      <div
        className="pointer-events-none absolute inset-0 opacity-60"
        style={{
          background: `radial-gradient(70% 120% at 78% 30%, ${rarity}33 0%, transparent 62%), radial-gradient(50% 100% at 8% 100%, rgba(57,208,195,0.12), transparent 70%)`,
        }}
        aria-hidden
      />
      <div className="bg-grid pointer-events-none absolute inset-0 opacity-30" aria-hidden />
      <div className="relative grid min-h-[270px] gap-4 p-5 md:grid-cols-[1fr_300px] md:items-center md:p-7">
        <div key={current.sku} className="min-w-0 animate-fade-in">
          <div className="flex flex-wrap items-center gap-2">
            <Badge tone="gold">
              <Flame className="size-3" aria-hidden /> Featured deal
            </Badge>
            <Badge tone="neutral">{current.category_name}</Badge>
            {current.provenance_eligible && (
              <Badge tone="cyan">
                <ShieldCheck className="size-3" aria-hidden /> Pedigree eligible
              </Badge>
            )}
            {current.discount_vs_reference_bps != null && current.discount_vs_reference_bps > 0 && (
              <Badge tone="profit">
                {formatDiscountBps(current.discount_vs_reference_bps)} vs Steam ref
              </Badge>
            )}
          </div>
          <h1 className="mt-3 font-display text-2xl leading-tight font-bold tracking-tight text-text md:text-3xl">
            {current.base_name}
          </h1>
          {current.base_name !== current.name && (
            <p className="mt-1 text-sm text-text2">{current.name}</p>
          )}
          <div className="mt-4 flex flex-wrap items-end gap-x-5 gap-y-2">
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Best ask</p>
              <p className="num text-2xl font-bold text-text">
                {formatUsd(current.best_ask_cents ?? current.reference_price_cents)}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Steam reference</p>
              <p className="num text-sm text-text2 line-through decoration-text3/60">
                {formatUsd(current.reference_price_cents)}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">FVM</p>
              <p className="num text-sm text-cyan">{formatUsd(current.fvm_cents)}</p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Spread</p>
              <p className="num text-sm text-text2">
                {current.spread_bps != null
                  ? `${(current.spread_bps / 100).toFixed(1)}%`
                  : '—'}
              </p>
            </div>
          </div>
          <div className="mt-5 flex flex-wrap items-center gap-2">
            <Link to={detailPath} className={buttonClasses('primary', 'md')}>
              View deal <ArrowRight className="size-4" aria-hidden />
            </Link>
            <Link
              to={`/market?category=${encodeURIComponent(current.category)}`}
              className={buttonClasses('secondary', 'md')}
            >
              More {current.category_name}
            </Link>
          </div>
        </div>

        <div className="relative hidden h-full min-h-[210px] items-center justify-center md:flex">
          <div
            className="absolute size-52 rounded-full opacity-30 blur-2xl"
            style={{ background: rarity }}
            aria-hidden
          />
          <Link to={detailPath} className="relative block size-full max-w-[280px]">
            <ItemImage
              image={current.image}
              alt={current.name}
              className="size-full"
              glowColor={rarity}
              eager
            />
          </Link>
          <div className="absolute bottom-0 right-0 flex items-center gap-1.5">
            <span className="num rounded-md border border-line bg-black/50 px-1.5 py-0.5 text-[10px] text-text2 backdrop-blur">
              {current.wear_name ?? 'Stackable'}
            </span>
            {current.edition && current.edition !== 'normal' && (
              <span className="rounded-md border border-line bg-black/50 px-1.5 py-0.5 text-[10px] text-text2 backdrop-blur">
                {current.edition === 'stattrak' ? 'StatTrak™' : 'Souvenir'}
              </span>
            )}
          </div>
        </div>
      </div>

      <div className="absolute right-4 bottom-3 flex items-center gap-1.5">
        {count > 1 && (
          <>
            <IconButton
              label="Previous featured deal"
              size="sm"
              tone="ghost"
              className="border border-line bg-black/40"
              onClick={() => setIndex((value) => (value - 1 + count) % count)}
            >
              <ChevronLeft className="size-4" />
            </IconButton>
            <div className="flex items-center gap-1">
              {slides.map((slide, slideIndex) => (
                <button
                  key={slide.sku}
                  type="button"
                  aria-label={`Show slide ${slideIndex + 1}: ${slide.name}`}
                  aria-current={slideIndex === index}
                  onClick={() => setIndex(slideIndex)}
                  className={cn(
                    'h-1.5 rounded-full transition-all',
                    slideIndex === index ? 'w-5 bg-cyan' : 'w-1.5 bg-white/25 hover:bg-white/50',
                  )}
                />
              ))}
            </div>
            <IconButton
              label="Next featured deal"
              size="sm"
              tone="ghost"
              className="border border-line bg-black/40"
              onClick={() => setIndex((value) => (value + 1) % count)}
            >
              <ChevronRight className="size-4" />
            </IconButton>
          </>
        )}
        {worldTimeMs > 0 && (
          <span className="sr-only">World clock {new Date(worldTimeMs).toISOString()}</span>
        )}
      </div>
    </section>
  )
}
