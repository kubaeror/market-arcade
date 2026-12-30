import type { ReactNode } from 'react'

import { cn } from '../../lib/cn'

export function ExplainerShort() {
  return (
    <>
      <strong>Reference data: live Skinport median</strong> for SKUs mapped to live PriceBook rows;
      other SKUs use the catalog <strong>heuristic fallback</strong>.{' '}
      <span className="num">suggested_price</span> is never used as a live reference. This panel is
      status context only — the market items API does not return a per-SKU reference source.
    </>
  )
}

export function ExplainerFull() {
  return (
    <p className="rounded-lg border border-line/70 bg-bg/30 px-2.5 py-2 text-micro leading-relaxed text-text2">
      <strong className="text-text">Reference data: live Skinport median</strong> is applied to SKUs
      backed by live PriceBook listings (
      <span className="num">confidence_counts.pricebook_live_median</span>); remaining SKUs use the
      catalog <strong className="text-text">heuristic fallback</strong> (
      <span className="num">confidence_counts.catalog_heuristic_fallback</span>).{' '}
      <span className="num">suggested_price</span> is a non-live reference and is never used as a live
      price or quote. Age and staleness use deterministic world game time (not wall-clock idle
      time), matching the indicative Market Maker confidence verdict. Below Steam / discount badges
      remain server-computed from reference prices; this status is reference-data context only and
      does not attribute a per-SKU source to each card.
    </p>
  )
}

export function ShellIcon({
  tone = 'default',
  children,
}: {
  tone?: 'default' | 'warn'
  children: ReactNode
}) {
  return (
    <span
      className={cn(
        'flex size-7 shrink-0 items-center justify-center rounded-lg border',
        tone === 'warn'
          ? 'border-warn/30 bg-warn/10 text-warn'
          : 'border-line bg-bg/40 text-lavender-dim',
      )}
      aria-hidden
    >
      {children}
    </span>
  )
}

export function CountCell({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0 rounded-lg border border-line/70 bg-bg/35 px-2 py-1.5">
      <dt className="truncate text-micro text-text3">{label}</dt>
      <dd className="num mt-0.5 font-semibold text-text">{value}</dd>
    </div>
  )
}

export function DetailRow({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-2">
      <dt className="shrink-0 text-text3">{label}</dt>
      <dd className="min-w-0 truncate text-right text-text2">{value}</dd>
    </div>
  )
}
