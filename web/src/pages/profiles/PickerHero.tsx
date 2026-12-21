import { Activity, Clock3, Sparkles, Wallet } from 'lucide-react'

import type { BootstrapResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import { Badge } from '../../components/ui/Badge'
import { Skeleton } from '../../components/ui/Skeleton'

function fmtCount(value: number): string {
  return value.toLocaleString('en-US')
}

export function PickerHero({
  bootstrap,
  loading,
}: {
  bootstrap: BootstrapResponse | undefined
  loading: boolean
}) {
  const stats = bootstrap
    ? [
        { label: 'Catalog SKUs', value: fmtCount(bootstrap.catalog_counts.skus) },
        { label: 'Base items', value: fmtCount(bootstrap.catalog_counts.base_items) },
        { label: 'Categories', value: fmtCount(bootstrap.catalog_counts.categories) },
        { label: 'Contacts', value: fmtCount(bootstrap.content_counts.contacts) },
        { label: 'Quest contracts', value: fmtCount(bootstrap.content_counts.quests) },
      ]
    : []

  return (
    <section className="relative overflow-hidden rounded-panel border border-line bg-surface/80 p-6 shadow-card md:p-10">
      <div className="bg-grid pointer-events-none absolute inset-0 opacity-40" aria-hidden />
      <div
        className="pointer-events-none absolute -top-24 -left-10 size-80 rounded-full opacity-25 blur-3xl"
        style={{ background: 'radial-gradient(circle, #f5c451 0%, transparent 70%)' }}
        aria-hidden
      />
      <div
        className="pointer-events-none absolute -right-16 -bottom-32 size-96 rounded-full opacity-25 blur-3xl"
        style={{ background: 'radial-gradient(circle, #39d0c3 0%, transparent 70%)' }}
        aria-hidden
      />
      <div className="relative grid gap-8 lg:grid-cols-[1.15fr_0.85fr] lg:items-center">
        <div>
          <p className="micro-label flex items-center gap-2 text-gold">
            <Sparkles className="size-3.5" aria-hidden /> Storefront · Order book · Living world
          </p>
          <h1 className="mt-3 max-w-xl font-display text-4xl leading-[1.05] font-bold tracking-tight md:text-5xl">
            Pick a trader.
            <br />
            <span className="text-gradient-gold">Enter the Vault.</span>
          </h1>
          <p className="mt-4 max-w-xl text-sm leading-relaxed text-text2">
            Buy and sell real CS2 skins on a server-authoritative order book, hunt discounts against
            the simulated Steam reference, and grow a net worth across two balances. One world, one
            active session, zero real money.
          </p>
          <div className="mt-5 flex flex-wrap gap-2">
            <Badge tone="cyan">
              <Wallet className="size-3" aria-hidden /> Market Balance · order book &amp; fees
            </Badge>
            <Badge tone="gold">
              <Wallet className="size-3" aria-hidden /> Vault Balance · house &amp; lots
            </Badge>
            <Badge tone="neutral">
              <Clock3 className="size-3" aria-hidden /> World clock ×1–×1000
            </Badge>
          </div>
        </div>

        <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3 lg:grid-cols-2">
          {loading && !bootstrap
            ? Array.from({ length: 4 }).map((_, index) => (
                <Skeleton key={index} className="h-20 w-full rounded-card" />
              ))
            : stats.map((stat, index) => (
                <div
                  key={stat.label}
                  className={cn(
                    'rounded-card border border-line bg-bg/45 px-3.5 py-3 backdrop-blur',
                    index === 0 && 'col-span-2 sm:col-span-1 lg:col-span-2',
                  )}
                >
                  <p className="text-[10px] tracking-[0.12em] text-text3 uppercase">{stat.label}</p>
                  <p className="num mt-1 font-display text-2xl font-bold text-text">{stat.value}</p>
                </div>
              ))}
          {bootstrap && (
            <div className="col-span-2 flex flex-wrap items-center gap-2 rounded-card border border-line bg-bg/45 px-3.5 py-2.5 text-[11px] text-text3 sm:col-span-3 lg:col-span-2">
              <span className="num">catalog v{bootstrap.catalog_version}</span>
              <span className="num">content v{bootstrap.content_version}</span>
              <span className="ml-auto inline-flex items-center gap-1 text-profit">
                <Activity className="size-3" aria-hidden /> One shared live world
              </span>
            </div>
          )}
        </div>
      </div>
    </section>
  )
}
