import { useEffect, useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, ChevronLeft, ChevronRight, Flame, ShieldCheck, Timer, Vault } from 'lucide-react'

import type { PromoView, VaultItemSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatDiscountBps, formatPercentBps, formatQty, formatUsd } from '../../lib/format'
import { promotionProgress } from '../../lib/vault'
import { Badge } from '../ui/Badge'
import { buttonClasses } from '../ui/Button'
import { Countdown } from '../ui/Countdown'
import { IconButton } from '../ui/IconButton'
import { ItemImage } from '../ui/ItemImage'
import { RarityBar } from '../ui/RarityBar'
import { Skeleton } from '../ui/Skeleton'

interface PromoSlide {
  promo: PromoView
  item: VaultItemSummary
}

export function VaultHero({
  promos,
  saleItems,
  worldTimeMs,
  loading,
}: {
  promos: PromoView[]
  saleItems: VaultItemSummary[]
  worldTimeMs: number
  loading?: boolean
}) {
  const slides = useMemo<PromoSlide[]>(() => {
    const bySku = new Map(saleItems.map((item) => [item.sku, item]))
    return promos
      .filter((promo) => promo.active)
      .map((promo) => {
        const item = bySku.get(promo.sku)
        return item ? { promo, item } : null
      })
      .filter((slide): slide is PromoSlide => slide != null)
      .sort((a, b) => b.promo.discount_bps - a.promo.discount_bps)
      .slice(0, 5)
  }, [promos, saleItems])

  const [index, setIndex] = useState(0)
  const [paused, setPaused] = useState(false)
  const count = slides.length

  useEffect(() => {
    if (index >= count && count > 0) {
      setIndex(0)
    }
  }, [index, count])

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
      <section className="panel-surface relative overflow-hidden p-6">
        <div className="grid gap-6 md:grid-cols-[1fr_300px] md:items-center">
          <div className="space-y-3">
            <Skeleton className="h-4 w-36" />
            <Skeleton className="h-10 w-2/3" />
            <Skeleton className="h-4 w-full max-w-xl" />
            <Skeleton className="h-10 w-44" />
          </div>
          <Skeleton className="h-48 w-full rounded-xl" />
        </div>
      </section>
    )
  }

  if (count === 0) {
    return (
      <section className="panel-surface relative overflow-hidden border-gold/25">
        <div className="bg-grid pointer-events-none absolute inset-0 opacity-40" aria-hidden />
        <div
          className="pointer-events-none absolute -top-28 -right-18 size-80 rounded-full opacity-30 blur-3xl"
          style={{ background: 'radial-gradient(circle, #f5c451 0%, transparent 70%)' }}
          aria-hidden
        />
        <div className="relative grid gap-6 p-6 md:grid-cols-[1fr_240px] md:items-center md:p-8">
          <div>
            <Badge tone="gold">
              <Vault className="size-3" aria-hidden /> The house storefront
            </Badge>
            <h1 className="mt-3 max-w-2xl font-display text-3xl leading-tight font-bold tracking-tight md:text-4xl">
              Buy skins from <span className="text-gradient-gold">VAULT730</span>. Sell back in one
              click.
            </h1>
            <p className="mt-3 max-w-2xl text-sm leading-relaxed text-text2">
              Live retail stock, promos with hard unit caps, dynamic buyback intake and an atomic
              revalidated cart — all settled in Vault Balance. No active flash deals right now;
              browse the full shelf or check the intake board.
            </p>
            <div className="mt-5 flex flex-wrap gap-2">
              <Link to="/vault?only_sale=1" className={buttonClasses('primary', 'md')}>
                Browse sale shelf <ArrowRight className="size-4" aria-hidden />
              </Link>
              <Link to="/inventory" className={buttonClasses('secondary', 'md')}>
                Sell from inventory
              </Link>
            </div>
          </div>
          <div className="relative hidden items-center justify-center md:flex">
            <div className="absolute size-44 rounded-full border border-gold/20" aria-hidden />
            <div className="absolute size-60 rounded-full border border-line" aria-hidden />
            <div className="relative flex size-36 flex-col items-center justify-center rounded-2xl border border-line-strong bg-surface/85 shadow-pop">
              <img src="/vault-mark.svg" alt="" className="size-14" />
              <span className="mt-2 font-display text-sm font-bold tracking-wide">
                VAULT<span className="text-gold">730</span>
              </span>
              <span className="text-[10px] tracking-[0.2em] text-text3 uppercase">Retail Book</span>
            </div>
          </div>
        </div>
      </section>
    )
  }

  const slide = slides[Math.min(index, count - 1)]
  const { promo, item } = slide
  const detailPath = `/vault/${encodeURIComponent(item.sku)}`
  const progress = promotionProgress(promo.qty_sold, promo.qty_limit)
  return (
    <section
      className="panel-surface relative overflow-hidden"
      aria-roledescription="carousel"
      aria-label="VAULT730 active promotions"
      onMouseEnter={() => setPaused(true)}
      onMouseLeave={() => setPaused(false)}
      onFocus={() => setPaused(true)}
      onBlur={() => setPaused(false)}
    >
      <div
        className="pointer-events-none absolute inset-0 opacity-70"
        style={{
          background: `radial-gradient(65% 120% at 78% 30%, ${item.rarity_color}3a 0%, transparent 62%), radial-gradient(55% 100% at 6% 100%, rgba(245,196,81,0.18), transparent 70%)`,
        }}
        aria-hidden
      />
      <div className="bg-grid pointer-events-none absolute inset-0 opacity-30" aria-hidden />
      <div className="relative grid min-h-[282px] gap-4 p-5 md:grid-cols-[1fr_300px] md:items-center md:p-7">
        <div key={promo.id} className="min-w-0 animate-fade-in">
          <div className="flex flex-wrap items-center gap-2">
            <Badge tone="gold">
              <Flame className="size-3" aria-hidden /> {promo.kind === 'clearance' ? 'Clearance sale' : 'Featured promo'}
            </Badge>
            <Badge tone="neutral">{item.category_name}</Badge>
            {item.provenance_eligible && (
              <Badge tone="cyan">
                <ShieldCheck className="size-3" aria-hidden /> Pedigree eligible
              </Badge>
            )}
            <Badge tone="profit">
              {formatDiscountBps(promo.discount_bps)} vs Steam reference
            </Badge>
          </div>
          <h1 className="mt-3 font-display text-2xl leading-tight font-bold tracking-tight text-text md:text-4xl">
            {item.base_name}
          </h1>
          {item.base_name !== item.name && (
            <p className="mt-1 text-sm text-text2">{item.name}</p>
          )}
          <div className="mt-4 flex flex-wrap items-end gap-x-6 gap-y-2">
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Vault promo price</p>
              <p className="num text-3xl font-bold text-gold">{formatUsd(item.sale_cents)}</p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Steam reference</p>
              <p className="num text-sm text-text2 line-through decoration-text3/60">
                {formatUsd(item.reference_price_cents)}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">You save</p>
              <p className="num text-sm font-semibold text-profit">
                {formatUsd(Math.max(0, item.reference_price_cents - item.sale_cents))}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Buyback</p>
              <p className="num text-sm text-text2">
                {item.buyback_available && item.buyback_cents != null
                  ? formatUsd(item.buyback_cents)
                  : 'Paused'}
              </p>
            </div>
          </div>

          <div className="mt-4 max-w-md rounded-card border border-gold/25 bg-bg/45 px-3 py-2">
            <div className="flex items-center justify-between gap-2 text-[11px]">
              <span className="inline-flex items-center gap-1.5 font-semibold text-gold">
                <Timer className="size-3.5" aria-hidden /> Promo stock left
              </span>
              <span className="num text-text2">
                {formatQty(promo.remaining_qty)} / {formatQty(promo.qty_limit)}
              </span>
            </div>
            <div className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-white/10">
              <div
                className="h-full rounded-full bg-gradient-to-r from-[#ffe39a] to-gold"
                style={{ width: `${Math.min(100, Math.max(0, 100 - progress))}%` }}
              />
            </div>
            <div className="mt-1.5 flex items-center justify-between text-[10px] text-text3">
              <span className="num">{item.stock_units} in retail stock</span>
              <Countdown targetMs={promo.end_at_ms} nowMs={worldTimeMs} prefix="Ends in" />
            </div>
          </div>

          <div className="mt-4 flex flex-wrap items-center gap-2">
            <Link to={detailPath} className={buttonClasses('primary', 'md')}>
              Shop deal <ArrowRight className="size-4" aria-hidden />
            </Link>
            <Link to="/vault?only_sale=1" className={buttonClasses('secondary', 'md')}>
              Shop all sale
            </Link>
          </div>
        </div>

        <div className="relative flex flex-col items-center gap-3">
          <Link
            to={detailPath}
            className="group relative flex aspect-[4/3] w-full max-w-[290px] items-center justify-center overflow-hidden rounded-panel border border-line-strong shadow-pop"
            style={{
              background: `radial-gradient(90% 90% at 50% 32%, ${item.rarity_color}30 0%, #0b0e12 74%)`,
            }}
            aria-label={`Open ${item.name}`}
          >
            <ItemImage
              image={item.image}
              alt={item.name}
              className="size-full p-5"
              glowColor={item.rarity_color}
              eager
            />
            <span className="num absolute top-2.5 left-2.5 rounded-md border border-gold/50 bg-black/65 px-2 py-1 text-sm font-bold text-gold backdrop-blur">
              {formatDiscountBps(promo.discount_bps)}
            </span>
            <span className="num absolute inset-x-3 bottom-2.5 flex items-center justify-between text-[10px] text-text3">
              <span className="rounded-md border border-line bg-black/50 px-1.5 py-0.5">
                {formatPercentBps(item.discount_vs_reference_bps, { signed: false, decimals: 1 })} below Steam
              </span>
              <span className="rounded-md border border-line bg-black/50 px-1.5 py-0.5">
                FVM {formatUsd(item.fvm_cents)}
              </span>
            </span>
            <RarityBar color={item.rarity_color} className="absolute inset-x-0 bottom-0" />
          </Link>
          <div className="flex items-center gap-2">
            <IconButton
              label="Previous promotion"
              size="sm"
              tone="ghost"
              disabled={count <= 1}
              onClick={() => setIndex((value) => (value - 1 + count) % count)}
            >
              <ChevronLeft className="size-4" />
            </IconButton>
            <div className="flex items-center gap-1.5">
              {slides.map((entry, slideIndex) => (
                <button
                  key={entry.promo.id}
                  type="button"
                  aria-label={`Show promotion ${slideIndex + 1}: ${entry.item.name}`}
                  aria-current={slideIndex === index}
                  onClick={() => setIndex(slideIndex)}
                  className={cn(
                    'h-1.5 rounded-full transition-all',
                    slideIndex === index ? 'w-5 bg-gold' : 'w-1.5 bg-white/20 hover:bg-white/40',
                  )}
                />
              ))}
            </div>
            <IconButton
              label="Next promotion"
              size="sm"
              tone="ghost"
              disabled={count <= 1}
              onClick={() => setIndex((value) => (value + 1) % count)}
            >
              <ChevronRight className="size-4" />
            </IconButton>
          </div>
        </div>
      </div>
    </section>
  )
}
