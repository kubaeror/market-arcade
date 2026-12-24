import { Link } from 'react-router-dom'
import { ArrowLeft, ArrowRight } from 'lucide-react'

import type { GazetteIssue } from '../../../api/types'
import { useSkuLookup } from '../../../hooks/useSkuLookup'
import {
  formatIndexMicros,
  formatPercentBps,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../../lib/format'
import { Badge } from '../../ui/Badge'
import { Button } from '../../ui/Button'
import { ItemImage } from '../../ui/ItemImage'
import { ChangeBadge } from '../../ui/Usd'
import { IndexStat } from './gazetteParts'
import { itemDisplayName } from '../../../lib/skuDisplay'

export function GazetteCover({
  issue,
  onBack,
}: {
  issue: GazetteIssue
  onBack: () => void
}) {
  const skus = [
    issue.cover_sku,
    ...issue.featured_items,
    ...issue.top_headlines.flatMap((article) => article.related_skus),
  ].filter((sku): sku is string => Boolean(sku))
  const lookup = useSkuLookup([...new Set(skus)])
  const cover = issue.cover_sku ? lookup.get(issue.cover_sku) : undefined
  const index = issue.index_summary
  const published = issue.published_at_ms > 0

  return (
    <>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Button
          variant="secondary"
          size="sm"
          onClick={onBack}
          leftIcon={<ArrowLeft className="size-3.5" />}
        >
          All issues
        </Button>
        <div className="flex flex-wrap items-center gap-1.5">
          <Badge tone="lavender">Issue #{issue.issue_number}</Badge>
          <Badge tone={published ? 'profit' : 'warn'}>
            {published ? `Published ${formatWorldTime(issue.published_at_ms)}` : 'Current week preview (unpublished)'}
          </Badge>
        </div>
      </div>

      <section className="relative overflow-hidden rounded-panel border border-line bg-[#16141d] shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0 opacity-80"
          style={{
            background:
              'radial-gradient(70% 130% at 8% 0%, rgba(128,108,245,0.16), transparent 58%), radial-gradient(50% 100% at 95% 0%, rgba(183,167,255,0.1), transparent 62%)',
          }}
        />
        <div className="relative grid gap-5 p-5 lg:grid-cols-[minmax(0,1fr)_280px] lg:items-center lg:p-7">
          <div>
            <p className="border-b border-white/15 pb-2 font-display text-xs tracking-[0.4em] text-text3 uppercase">
              {issue.title || 'The Vault Gazette'}
            </p>
            <p className="mt-3 flex flex-wrap items-center gap-2 text-[11px] text-text3">
              <span>Issue #{issue.issue_number}</span>
              <span>·</span>
              <span className="num">
                {formatWorldTime(issue.week_start_ms)} — {formatWorldTime(issue.week_end_ms)}
              </span>
            </p>
            <h1 className="mt-3 font-display text-2xl leading-tight font-bold tracking-tight text-text sm:text-3xl">
              {issue.cover_headline}
            </h1>
            <p className="mt-2 max-w-2xl font-display text-sm leading-relaxed text-text2">
              {issue.cover_lead}
            </p>
            {issue.cover_body && (
              <p className="mt-2 max-w-2xl text-xs leading-relaxed text-text3">{issue.cover_body}</p>
            )}
            {issue.featured_items.length > 0 && (
              <div className="mt-3 flex flex-wrap gap-1.5">
                {issue.featured_items.map((sku) => (
                  <Link
                    key={sku}
                    to={`/market/${encodeURIComponent(sku)}`}
                    className="inline-flex items-center gap-1 rounded-full border border-lavender/25 bg-lavender/[0.06] px-2 py-0.5 text-[10px] text-lavender hover:border-lavender/50"
                    title={`${itemDisplayName({ name: lookup.get(sku)?.name, sku })} · ${sku}`}
                  >
                    {itemDisplayName({ name: lookup.get(sku)?.name, sku })}
                    <ArrowRight className="size-2.5" aria-hidden />
                  </Link>
                ))}
              </div>
            )}
          </div>
          <div className="flex flex-col items-center gap-3">
            {cover && (
              <div className="flex w-full items-center gap-3 rounded-card border border-lavender/25 bg-bg/50 p-3">
                <ItemImage
                  image={cover.image}
                  alt={itemDisplayName({ name: cover.name, sku: cover.sku })}
                  className="size-20 shrink-0 rounded-lg"
                />
                <div className="min-w-0">
                  <p className="micro-label text-lavender/80">Cover item</p>
                  <Link
                    to={`/market/${encodeURIComponent(cover.sku)}`}
                    className="mt-0.5 block truncate font-display text-xs font-semibold text-text hover:text-lavender"
                  >
                    {itemDisplayName({ name: cover.name, sku: cover.sku })}
                  </Link>
                  <p className="num mt-1 text-[11px] text-text2">
                    {formatUsd(cover.reference_price_cents)} ref
                  </p>
                </div>
              </div>
            )}
            <div className="grid w-full grid-cols-2 gap-2">
              <IndexStat label="V730 Index" value={index ? formatIndexMicros(index.index_value_micros) : '—'} />
              <div className="rounded-card border border-line bg-bg/45 px-2.5 py-2">
                <p className="text-micro tracking-wide text-text3 uppercase">Change</p>
                <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-[11px]">
                  <span className="text-text3">24h</span>
                  <ChangeBadge bps={index?.change_24h_bps} compact />
                  <span className="text-text3">7D</span>
                  <ChangeBadge bps={index?.change_7d_bps} compact />
                </div>
              </div>
              <IndexStat
                label="Breadth"
                value={index ? formatPercentBps(index.breadth_bps, { signed: false, decimals: 1 }) : '—'}
              />
              <IndexStat label="Volume" value={index ? formatUsd(index.volume_gross_cents) : '—'} />
            </div>
            <Badge tone="lavender" className="capitalize">
              {humanizeKey(index?.regime || 'calm')} regime
            </Badge>
          </div>
        </div>
      </section>
    </>
  )
}
