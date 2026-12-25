import type { TapeEntry } from '../../api/types'
import { venueLabel } from '../../lib/enumLabels'
import { formatUsd, formatWorldTime } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { PrintTags } from '../market/PrintTags'
import { Panel } from '../ui/Card'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

export function VaultRecentTradesPanel({ trades }: { trades: TapeEntry[] }) {
  return (
          <Panel
            title="Recent public prints"
            subtitle="VAULT730 retail, buyback and other public tape entries for this SKU"
          >
            {trades.length === 0 ? (
              <p className="text-xs text-text3">
                No public prints for this SKU yet. The first retail sale or buyback will print to the
                Global Tape.
              </p>
            ) : (
              <Table compact>
                <THead>
                  <TR>
                    <TH className="px-2 py-1.5 font-medium">World time</TH>
                    <TH className="px-2 py-1.5 font-medium">Venue</TH>
                    <TH className="px-2 py-1.5 text-right font-medium">Qty</TH>
                    <TH className="px-2 py-1.5 text-right font-medium">Unit price</TH>
                    <TH className="px-2 py-1.5 text-right font-medium">Gross</TH>
                  </TR>
                </THead>
                <TBody>
                  {trades.map((trade) => (
                    <TR key={trade.id}>
                      <TD className="num px-2 py-1.5 text-text3">
                        {formatWorldTime(trade.world_time_ms)}
                      </TD>
                      <TD className="px-2 py-1.5">
                        <span className="flex flex-wrap items-center gap-1">
                          <Badge tone={trade.venue === 'vault_retail' ? 'lavender' : trade.venue === 'vault_buyback' ? 'info' : 'neutral'}>
                            {venueLabel(trade.venue)}
                          </Badge>
                          <PrintTags side={trade.side} relatedIds={trade.related_ids} />
                        </span>
                      </TD>
                      <TD className="num px-2 py-1.5 text-right text-text2">{trade.qty}</TD>
                      <TD className="num px-2 py-1.5 text-right text-text">
                        {formatUsd(trade.unit_price_cents)}
                      </TD>
                      <TD className="num px-2 py-1.5 text-right text-text2">
                        {formatUsd(trade.gross_cents)}
                      </TD>
                    </TR>
                  ))}
                </TBody>
              </Table>
            )}
          </Panel>
  )
}
