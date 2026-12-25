import type { Dispatch, SetStateAction } from 'react'

import type { JournalStats } from '../../lib/journal'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatSignedUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { SectionHeading } from '../ui/SectionHeading'
import { InlineEmpty } from '../ui/States'

export function JournalTagStatsPanel({
  stats,
  tagFilter,
  onTagSelect,
}: {
  stats: { overall: JournalStats; byTag: JournalStats[] }
  tagFilter: string
  onTagSelect: Dispatch<SetStateAction<string>>
}) {
  return (
          <section className="panel-surface overflow-hidden">
            <header className="border-b border-line px-4 py-3">
              <SectionHeading
                size="sm"
                title="Stats by tag"
                subtitle="Win rate, P&amp;L and ROI computed from filtered entries with reported results"
              />
            </header>
            <div className="p-3.5">
              {stats.byTag.length === 0 ? (
                <InlineEmpty className="rounded-card border border-dashed border-line py-4">
                  No tagged entries match these filters yet. Open an entry to add your first strategy
                  tag.
                </InlineEmpty>
              ) : (
                <ul className="space-y-2">
                  {stats.byTag.map((tag) => (
                    <li
                      key={tag.tag}
                      className={cn(
                        'rounded-card border px-3 py-2.5 text-micro',
                        tagFilter.toLowerCase() === tag.tag.toLowerCase()
                          ? 'border-lavender-dim/40 bg-lavender-dim/[0.05]'
                          : 'border-line bg-bg/35',
                      )}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <button
                          type="button"
                          onClick={() =>
                            onTagSelect((current) =>
                              current.toLowerCase() === tag.tag.toLowerCase()
                                ? 'all'
                                : tag.tag === 'untagged'
                                  ? 'untagged'
                                  : tag.tag,
                            )
                          }
                          className="font-display text-xs font-semibold text-text hover:text-lavender-dim"
                        >
                          {tag.tag === 'untagged' ? 'Untagged' : tag.tag}
                        </button>
                        <Badge tone="neutral" mono>
                          {tag.count}
                        </Badge>
                      </div>
                      <div className="mt-1.5 grid grid-cols-3 gap-1.5 text-micro">
                        <div>
                          <p className="text-text3">Win rate</p>
                          <p className="num font-medium text-text">
                            {tag.winRateBps != null
                              ? formatPercentBps(tag.winRateBps, { signed: false, decimals: 0 })
                              : '—'}
                          </p>
                        </div>
                        <div>
                          <p className="text-text3">P&amp;L</p>
                          <p
                            className={cn(
                              'num font-medium',
                              tag.pnlCents >= 0 ? 'text-profit' : 'text-loss',
                            )}
                          >
                            {tag.resolvedCount > 0 ? formatSignedUsd(tag.pnlCents) : '—'}
                          </p>
                        </div>
                        <div>
                          <p className="text-text3">ROI</p>
                          <p className="num font-medium text-text">
                            {tag.roiBps != null ? formatPercentBps(tag.roiBps) : '—'}
                          </p>
                        </div>
                      </div>
                    </li>
                  ))}
                </ul>
              )}
              <p className="mt-2.5 text-micro leading-relaxed text-text3">
                Public tape prints expose price and value but not realized cost basis; realized P&amp;L
                is reported where the API provides it (for example private Quiet Desk settlements).
                Entries without reported P&amp;L still count toward activity and tag totals.
              </p>
            </div>
          </section>
  )
}
