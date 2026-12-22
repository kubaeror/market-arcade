import { Link } from 'react-router-dom'
import { BookOpen, Newspaper } from 'lucide-react'

import type { GazetteIssue } from '../../../api/types'
import { cn } from '../../../lib/cn'
import {
  formatIndexMicros,
  formatPercentBps,
  formatQty,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../../lib/format'
import { newsCategoryLabel, newsCategoryTone, VENUE_LABEL, VENUE_TONE } from '../../../lib/news'
import { Badge } from '../../ui/Badge'
import { Table, TBody, TD, TH, THead, TR } from '../../ui/Table'
import { EmptyNote, SectionTitle } from './gazetteParts'
import { itemDisplayName } from '../../../lib/skuDisplay'

export function GazetteTopSections({
  issue,
  onOpenArticle,
}: {
  issue: GazetteIssue
  onOpenArticle: (id: string) => void
}) {
  const index = issue.index_summary
  return (
    <>
        <section className="panel-surface p-4">
          <SectionTitle
            icon={<Newspaper className="size-3.5" aria-hidden />}
            title="Top stories"
            subtitle={`${issue.top_headlines.length} stories from the week`}
          />
          {issue.top_headlines.length === 0 ? (
            <EmptyNote text="No front-page stories were filed this week." />
          ) : (
            <ul className="space-y-2">
              {issue.top_headlines.map((article) => (
                <li key={article.id}>
                  <button
                    type="button"
                    onClick={() => onOpenArticle(article.id)}
                    className="w-full rounded-card border border-line bg-bg/35 px-3 py-2.5 text-left transition-colors hover:border-line-strong hover:bg-white/[0.03]"
                  >
                    <div className="flex flex-wrap items-center gap-1.5">
                      <Badge tone={newsCategoryTone(article.category)}>
                        {newsCategoryLabel(article.category)}
                      </Badge>
                      {article.is_rumor && <Badge tone="warn">Rumour</Badge>}
                      <span className="num text-[10px] text-text3">
                        {formatWorldTime(article.world_time_ms)}
                      </span>
                    </div>
                    <p className="mt-1 font-display text-xs font-semibold leading-snug text-text">
                      {article.headline}
                    </p>
                    <p className="mt-0.5 line-clamp-2 text-[11px] leading-relaxed text-text2">
                      {article.lead}
                    </p>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<BookOpen className="size-3.5" aria-hidden />}
            title="Market wrap"
            subtitle="Index, top prints and top flips"
          />
          <div className="mb-3 rounded-card border border-line bg-bg/40 p-3 text-[11px] leading-relaxed text-text2">
            The V730 index closed the week at{' '}
            <span className="num font-semibold text-text">
              {index ? formatIndexMicros(index.index_value_micros) : '—'}
            </span>{' '}
            in a <span className="text-lavender">{humanizeKey(index?.regime || 'calm')}</span> regime,
            breadth {index ? formatPercentBps(index.breadth_bps, { signed: false, decimals: 1 }) : '—'} and{' '}
            <span className="num">{index ? formatUsd(index.volume_gross_cents) : '—'}</span> gross
            volume across the tape.
          </div>
          <h3 className="mb-1.5 text-[10px] font-semibold tracking-wide text-text3 uppercase">
            Top prints
          </h3>
          {issue.top_prints.length === 0 ? (
            <EmptyNote text="No standout prints this week." />
          ) : (
            <Table>
              <THead>
                <TR>
                  <TH>Item</TH>
                  <TH>Venue</TH>
                  <TH className="text-right">Qty</TH>
                  <TH className="text-right">Price</TH>
                  <TH className="text-right">Value</TH>
                  <TH>Buyer → Seller</TH>
                </TR>
              </THead>
              <TBody>
                {issue.top_prints.slice(0, 10).map((row) => (
                  <TR key={row.tape_id}>
                    <TD>
                      <Link
                        to={`/market/${encodeURIComponent(row.sku)}`}
                        className="block max-w-[160px] truncate text-[11px] font-medium text-text hover:text-lavender-dim"
                        title={itemDisplayName({ name: row.item_name, sku: row.sku })}
                      >
                        {itemDisplayName({ name: row.item_name, sku: row.sku })}
                      </Link>
                      <span className="num block text-[9px] text-text3">{formatWorldTime(row.world_time_ms)}</span>
                    </TD>
                    <TD>
                      <Badge tone={VENUE_TONE[row.venue] ?? 'neutral'} className="text-[9px]">
                        {VENUE_LABEL[row.venue] ?? row.venue.toUpperCase()}
                      </Badge>
                    </TD>
                    <TD className="num text-right">{formatQty(row.qty)}</TD>
                    <TD className="num text-right">{formatUsd(row.unit_price_cents)}</TD>
                    <TD className="num text-right font-medium text-text">{formatUsd(row.gross_cents)}</TD>
                    <TD className="num max-w-[150px] truncate text-[10px] text-text3">
                      {row.buyer} → {row.seller}
                    </TD>
                  </TR>
                ))}
              </TBody>
            </Table>
          )}
          <h3 className="mt-4 mb-1.5 text-[10px] font-semibold tracking-wide text-text3 uppercase">
            Top flips
          </h3>
          {issue.top_flips.length === 0 ? (
            <EmptyNote text="No public flips were tracked this week." />
          ) : (
            <Table>
              <THead>
                <TR>
                  <TH>Handle</TH>
                  <TH>Item</TH>
                  <TH className="text-right">Qty</TH>
                  <TH className="text-right">Buy</TH>
                  <TH className="text-right">Sell</TH>
                  <TH className="text-right">Profit</TH>
                </TR>
              </THead>
              <TBody>
                {issue.top_flips.slice(0, 10).map((row, index_) => (
                  <TR key={`${row.handle}-${row.sku}-${index_}`}>
                    <TD className="num text-[11px] text-text2">{row.handle}</TD>
                    <TD
                      className="max-w-[160px] truncate text-[11px]"
                      title={itemDisplayName({ name: row.item_name, sku: row.sku })}
                    >
                      {itemDisplayName({ name: row.item_name, sku: row.sku })}
                    </TD>
                    <TD className="num text-right">{formatQty(row.qty)}</TD>
                    <TD className="num text-right">{formatUsd(row.buy_price_cents)}</TD>
                    <TD className="num text-right">{formatUsd(row.sell_price_cents)}</TD>
                    <TD
                      className={cn(
                        'num text-right font-medium',
                        row.profit_cents >= 0 ? 'text-profit' : 'text-loss',
                      )}
                    >
                      {formatSignedUsd(row.profit_cents)}
                    </TD>
                  </TR>
                ))}
              </TBody>
            </Table>
          )}
        </section>
    </>
  )
}
