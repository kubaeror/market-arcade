import { Radio } from 'lucide-react'

import type { TapeEntry } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd, formatWorldTime } from '../../lib/format'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { VENUE_LABEL, VENUE_TONE } from '../../lib/news'
import { resolveSkuName, type SkuNameSource } from '../../lib/itemNames'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { SkeletonRows } from '../ui/Skeleton'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

export function ReplayPrintsPanel({
  activeSku,
  printsLoading,
  snapshotPrints,
  names,
}: {
  activeSku: string | null
  printsLoading: boolean
  snapshotPrints: TapeEntry[]
  names?: SkuNameSource
}) {
  const directory = useActorDirectory()
  const activeSkuName = activeSku ? resolveSkuName(activeSku, names) : null
  return (
                    <Panel
                      title="Tape prints at or before cursor"
                      subtitle={`${snapshotPrints.length} public print${snapshotPrints.length === 1 ? '' : 's'}${activeSku ? ` for ${activeSkuName}` : ''}`}
                      icon={<Radio className="size-4" aria-hidden />}
                    >
                      {printsLoading ? (
                        <SkeletonRows rows={5} label="Loading replay prints…" />
                      ) : snapshotPrints.length === 0 ? (
                        <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                          {activeSku
                            ? 'No recorded tape prints for this SKU at or before the cursor. Scrub forward or check the tape tab.'
                            : 'Select a market-linked event to load its tape prints.'}
                        </p>
                      ) : (
                        <Table>
                          <THead>
                            <TR>
                              <TH>Time</TH>
                              <TH>Venue</TH>
                              <TH>Qty</TH>
                              <TH className="text-right">Price</TH>
                              <TH className="text-right">Value</TH>
                              <TH>Buyer → Seller</TH>
                            </TR>
                          </THead>
                          <TBody>
                            {snapshotPrints.slice(0, 80).map((entry) => (
                              <TR key={entry.id} className={cn(entry.big_print && 'bg-lavender/[0.055]')}>
                                <TD className="num whitespace-nowrap text-[10px] text-text3">
                                  {formatWorldTime(entry.world_time_ms)}
                                </TD>
                                <TD>
                                  <div className="flex flex-wrap items-center gap-1">
                                    <Badge tone={VENUE_TONE[entry.venue] ?? 'neutral'} className="text-micro">
                                      {VENUE_LABEL[entry.venue] ?? entry.venue.toUpperCase()}
                                    </Badge>
                                    {entry.big_print && (
                                      <Badge tone="lavender" className="text-micro font-bold">
                                        BIG
                                      </Badge>
                                    )}
                                  </div>
                                </TD>
                                <TD className="num">{formatQty(entry.qty)}</TD>
                                <TD className="num text-right">{formatUsd(entry.unit_price_cents)}</TD>
                                <TD className="num text-right font-medium">{formatUsd(entry.gross_cents)}</TD>
                                <TD className="num max-w-[150px] truncate text-[10px] text-text3">
                                  <span title={entry.buyer_id}>{directory.label(entry.buyer_id, 'Trader')}</span> →{' '}
                                  <span title={entry.seller_id}>{directory.label(entry.seller_id, 'Trader')}</span>
                                </TD>
                              </TR>
                            ))}
                          </TBody>
                        </Table>
                      )}
                    </Panel>
  )
}
