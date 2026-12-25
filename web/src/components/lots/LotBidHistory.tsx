import { History } from 'lucide-react'

import type { LotBid, LotView } from '../../api/types'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { lotBidStatusLabel } from '../../lib/enumLabels'
import { formatUsd, formatWorldTime } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { bidderLabel } from './lotBidderLabel'

export function LotBidHistory({ lot, profileId, live }: { lot: LotView; profileId: string; live: boolean }) {
  const directory = useActorDirectory(profileId)
  return (
    <>
      <section className="space-y-2">
          <h3 className="flex items-center gap-1.5 font-display text-xs font-semibold text-text">
            <History className="size-3.5 text-text3" aria-hidden /> Bid history
          </h3>
          {lot.bids.length === 0 ? (
            <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-body-lg text-text3">
              No bids yet. {live ? 'Place the first bid to lead the auction.' : ''}
            </p>
          ) : (
            <div className="overflow-hidden rounded-card border border-line">
              <Table>
                <THead>
                  <TR>
                    <TH>Bidder</TH>
                    <TH className="text-right">Amount</TH>
                    <TH>Status</TH>
                    <TH>World time</TH>
                  </TR>
                </THead>
                <TBody>
                  {[...lot.bids].reverse().map((bid: LotBid) => (
                    <TR key={bid.id} className={bid.bidder_id === profileId ? 'bg-lavender-dim/5' : undefined}>
                      <TD className="text-text2">{bidderLabel(bid.bidder_id, profileId, { names: directory.names })}</TD>
                      <TD className="num text-right font-semibold text-text">{formatUsd(bid.amount_cents)}</TD>
                      <TD>
                        <Badge
                          tone={
                            bid.status === 'active' || bid.status === 'won'
                              ? 'profit'
                              : bid.status === 'outbid'
                                ? 'neutral'
                                : 'outline'
                          }
                        >
                          {lotBidStatusLabel(bid.status)}
                        </Badge>
                      </TD>
                      <TD className="whitespace-nowrap text-body-lg text-text3">{formatWorldTime(bid.at_ms)}</TD>
                    </TR>
                  ))}
                </TBody>
              </Table>
            </div>
          )}
      </section>
    </>
  )
}
