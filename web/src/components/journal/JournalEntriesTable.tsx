import { Link } from 'react-router-dom'
import { ArrowRight, BookOpen, Edit3, Lock, Search } from 'lucide-react'

import { useSkuLookup } from '../../hooks/useSkuLookup'
import { cn } from '../../lib/cn'
import { itemDisplayName } from '../../lib/skuDisplay'
import type { JournalEntryView } from '../../lib/journal'
import {
  formatDateTime,
  formatQty,
  formatSignedUsd,
  formatUsd,
} from '../../lib/format'
import { VENUE_LABEL, VENUE_TONE } from '../../lib/news'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { buttonClasses } from '../ui/buttonClasses'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

export function JournalEntriesTable({
  filtered,
  entriesCount,
  loading,
  anyError,
  loadError,
  onRetry,
  onEdit,
  onResetFilters,
}: {
  filtered: JournalEntryView[]
  entriesCount: number
  loading: boolean
  anyError: boolean
  loadError: unknown
  onRetry: () => void
  onEdit: (entryId: string) => void
  onResetFilters: () => void
}) {
  const lookupSkus = filtered.map((entry) => entry.sku)
  const lookup = useSkuLookup(lookupSkus)
  return (
          <section className="panel-surface overflow-hidden">
            <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
              <div>
                <h2 className="font-display text-sm font-semibold text-text">Trade entries</h2>
                <p className="text-[11px] text-text3">
                  {filtered.length} entr{filtered.length === 1 ? 'y' : 'ies'} in view · click edit to
                  add tags, notes and thesis
                </p>
              </div>
              <Link
                to="/replay"
                className="inline-flex items-center gap-1 text-[11px] text-lavender-dim hover:underline"
              >
                Open Tape Replay <ArrowRight className="size-3" aria-hidden />
              </Link>
            </header>

            {loading ? (
              <div className="p-4">
                <SkeletonRows rows={8} />
              </div>
            ) : anyError ? (
              <div className="p-4">
                <ErrorState
                  error={loadError}
                  title="Journal data unavailable"
                  onRetry={onRetry}
                  compact
                />
              </div>
            ) : entriesCount === 0 ? (
              <div className="p-4">
                <EmptyState
                  icon={<BookOpen className="size-5" />}
                  title="No trades to journal yet"
                  description="Once your profile fills an order on Market, VAULT730, Exchange for Wanted, Lot House or settles a Quiet Desk deal, the trade appears here automatically with its tags and notes."
                  action={
                    <Link to="/market" className={buttonClasses('market', 'sm')}>
                      Open Market <ArrowRight className="size-3.5" aria-hidden />
                    </Link>
                  }
                />
              </div>
            ) : filtered.length === 0 ? (
              <div className="p-4">
                <EmptyState
                  icon={<Search className="size-5" />}
                  title="No journal entries match these filters"
                  description="Try clearing the tag, venue, date range or search filters to see your full trade history."
                  action={
                    <Button variant="secondary" size="sm" onClick={onResetFilters}>
                      Clear filters
                    </Button>
                  }
                />
              </div>
            ) : (
              <Table>
                <THead>
                  <TR>
                    <TH>Time</TH>
                    <TH>Venue</TH>
                    <TH>Item / deal</TH>
                    <TH>Side</TH>
                    <TH className="text-right">Qty</TH>
                    <TH className="text-right">Price</TH>
                    <TH className="text-right">Value</TH>
                    <TH className="text-right">P&amp;L</TH>
                    <TH>Tags &amp; notes</TH>
                    <TH className="text-right">Edit</TH>
                  </TR>
                </THead>
                <TBody>
                  {filtered.map((entry) => {
                    const isQuiet = entry.venue === 'quiet'
                    return (
                      <TR key={entry.id}>
                        <TD className="num whitespace-nowrap text-[11px] text-text3">
                          {formatDateTime(entry.atMs)}
                        </TD>
                        <TD>
                          <Badge tone={VENUE_TONE[entry.venue] ?? 'neutral'} className="text-micro">
                            {VENUE_LABEL[entry.venue] ?? entry.venue.toUpperCase()}
                          </Badge>
                          {entry.isPrivate && (
                            <span className="mt-1 flex items-center gap-1 text-micro text-text3">
                              <Lock className="size-2.5" aria-hidden /> private
                            </span>
                          )}
                        </TD>
                        <TD>
                          <div className="min-w-0">
                            {isQuiet ? (
                              <span className="block max-w-[220px] truncate text-xs font-medium text-text">
                                {entry.summary}
                              </span>
                            ) : (
                              <Link
                                to={`/market/${encodeURIComponent(entry.sku)}`}
                                className="block max-w-[220px] truncate text-xs font-medium text-text hover:text-lavender-dim"
                                title={`${itemDisplayName({ name: lookup.get(entry.sku)?.name, sku: entry.sku })} · ${entry.sku}`}
                              >
                                {itemDisplayName({ name: lookup.get(entry.sku)?.name, sku: entry.sku })}
                              </Link>
                            )}
                            <span className="num block max-w-[220px] truncate text-micro text-text3">
                              {entry.id}
                            </span>
                          </div>
                        </TD>
                        <TD>
                          <Badge
                            tone={
                              entry.side === 'buy'
                                ? 'lavender-dim'
                                : entry.side === 'sell'
                                  ? 'lavender'
                                  : 'neutral'
                            }
                            className="text-micro uppercase"
                          >
                            {entry.side}
                          </Badge>
                        </TD>
                        <TD className="num text-right">{formatQty(entry.qty)}</TD>
                        <TD className="num text-right">
                          {entry.priceCents != null ? formatUsd(entry.priceCents) : '—'}
                        </TD>
                        <TD className="num text-right">
                          {entry.valueCents != null ? formatUsd(entry.valueCents) : '—'}
                        </TD>
                        <TD
                          className={cn(
                            'num text-right',
                            entry.pnlCents == null
                              ? 'text-text3'
                              : entry.pnlCents >= 0
                                ? 'text-profit'
                                : 'text-loss',
                          )}
                        >
                          {entry.pnlCents != null ? formatSignedUsd(entry.pnlCents) : '—'}
                        </TD>
                        <TD>
                          <div className="flex max-w-[230px] flex-wrap gap-1">
                            {entry.tags.length === 0 && !entry.note && !entry.thesis ? (
                              <span className="text-[10px] text-text3">No annotations</span>
                            ) : (
                              <>
                                {entry.tags.slice(0, 3).map((tag) => (
                                  <Badge key={tag} tone="lavender-dim" className="px-1.5 py-0 text-micro">
                                    {tag}
                                  </Badge>
                                ))}
                                {entry.tags.length > 3 && (
                                  <span className="num text-[10px] text-text3">+{entry.tags.length - 3}</span>
                                )}
                                {entry.note && (
                                  <span className="block w-full truncate text-[10px] text-text2">
                                    {entry.note}
                                  </span>
                                )}
                                {entry.thesis && !entry.note && (
                                  <span className="block w-full truncate text-[10px] text-text3">
                                    Thesis: {entry.thesis}
                                  </span>
                                )}
                              </>
                            )}
                          </div>
                        </TD>
                        <TD className="text-right">
                          <div className="flex items-center justify-end gap-1">
                            <Button
                              variant="secondary"
                              size="xs"
                              onClick={() => onEdit(entry.id)}
                              leftIcon={<Edit3 className="size-3" />}
                            >
                              Edit
                            </Button>
                            {!isQuiet && (
                              <Link
                                to={`/replay?sku=${encodeURIComponent(entry.sku)}&at=${entry.atMs}`}
                                className="inline-flex h-7 items-center rounded-lg border border-line px-2 text-[10px] font-semibold text-lavender-dim hover:border-lavender-dim/40 hover:bg-lavender-dim/10"
                                title="Replay this trade on the tape timeline"
                              >
                                Replay
                              </Link>
                            )}
                          </div>
                        </TD>
                      </TR>
                    )
                  })}
                </TBody>
              </Table>
            )}
          </section>
  )
}
