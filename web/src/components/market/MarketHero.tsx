import { Link } from 'react-router-dom'
import { ArrowRight, ShieldCheck, ShoppingBasket, Zap } from 'lucide-react'

import { PURPLE_HERO_GRADIENT, heroAccentOverlay } from '../../lib/heroTheme'

/** CS.MONEY-style purple storefront hero above the Market catalog. */
export function MarketHero({ total }: { total?: number }) {
  return (
    <section
      aria-label="Market highlights"
      data-hero-gradient="purple"
      className="relative overflow-hidden rounded-[16px] border border-white/10 shadow-pop"
      style={{ background: PURPLE_HERO_GRADIENT }}
    >
      <div
        className="pointer-events-none absolute inset-0"
        style={{
          background:
            'linear-gradient(90deg, rgba(16,15,20,0.82) 0%, rgba(16,15,20,0.58) 46%, rgba(16,15,20,0.18) 100%)',
        }}
        aria-hidden
      />
      <div
        className="pointer-events-none absolute inset-0"
        style={{ background: heroAccentOverlay('#b7a7ff') }}
        aria-hidden
      />
      <div className="relative flex flex-col gap-4 px-5 py-6 md:flex-row md:items-center md:justify-between md:px-10 md:py-8">
        <div className="max-w-2xl">
          <div className="flex flex-wrap items-center gap-2">
            <span className="inline-flex items-center gap-1.5 rounded-full border border-white/20 bg-white/12 px-2.5 py-1 text-[10px] font-bold tracking-[0.08em] text-lavender uppercase backdrop-blur">
              <Zap className="size-3 fill-current" aria-hidden /> Live order book
            </span>
            <span className="inline-flex items-center gap-1 rounded-full bg-white px-2.5 py-1 text-[10px] font-extrabold tracking-wide text-[#14121b] uppercase">
              <ShieldCheck className="size-3" aria-hidden /> Simulated Steam refs
            </span>
          </div>
          <h1 className="mt-3 text-[30px] leading-[1.05] font-extrabold tracking-tight text-white md:text-[42px]">
            Best prices. Instant delivery
          </h1>
          <p className="mt-2 max-w-xl text-sm leading-relaxed text-white/85">
            {total != null && total > 0
              ? `${total.toLocaleString('en-US')} tradeable SKUs with live asks, real listings and below-Steam deals settled by the Rust engine.`
              : 'Browse every listed SKU with live orders, real below-Steam deals and instant basket checkout.'}
          </p>
          <div className="mt-4 flex flex-wrap items-center gap-2">
            <Link
              to="/vault?promo_only=true&sort=discount"
              className="inline-flex h-10 items-center gap-2 rounded-lg bg-white px-5 text-sm font-semibold text-[#14121b] transition-colors hover:bg-[#eceaf5]"
            >
              Shop deals <ArrowRight className="size-4" aria-hidden />
            </Link>
            <span className="inline-flex h-10 items-center gap-1.5 rounded-lg border border-white/20 bg-black/25 px-3 text-xs font-medium text-white backdrop-blur">
              <ShoppingBasket className="size-3.5" aria-hidden /> Basket checkout in one confirm
            </span>
          </div>
        </div>
        <div className="hidden shrink-0 items-center justify-center md:flex" aria-hidden>
          <div className="relative flex size-40 items-center justify-center rounded-3xl border border-white/20 bg-black/25 shadow-pop backdrop-blur">
            <img src="/vault-mark.svg" alt="" className="size-20" />
          </div>
        </div>
      </div>
    </section>
  )
}
