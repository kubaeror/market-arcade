import type { TapeEntry } from '../../api/types'
import { venueLabel } from '../../lib/enumLabels'
import { formatUsd, formatWorldTime } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'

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
              <div className="overflow-x-auto">
                <table className="w-full text-[11px]">
                  <thead className="text-micro tracking-wide text-text3 uppercase">
                    <tr className="border-b border-line">
                      <th className="px-2 py-1.5 text-left font-medium">World time</th>
                      <th className="px-2 py-1.5 text-left font-medium">Venue</th>
                      <th className="px-2 py-1.5 text-right font-medium">Qty</th>
                      <th className="px-2 py-1.5 text-right font-medium">Unit price</th>
                      <th className="px-2 py-1.5 text-right font-medium">Gross</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-line/70">
                    {trades.map((trade) => (
                      <tr key={trade.id}>
                        <td className="num px-2 py-1.5 text-text3">
                          {formatWorldTime(trade.world_time_ms)}
                        </td>
                        <td className="px-2 py-1.5">
                          <Badge tone={trade.venue === 'vault_retail' ? 'lavender' : trade.venue === 'vault_buyback' ? 'lavender-dim' : 'neutral'}>
                            {venueLabel(trade.venue)}
                          </Badge>
                        </td>
                        <td className="num px-2 py-1.5 text-right text-text2">{trade.qty}</td>
                        <td className="num px-2 py-1.5 text-right text-text">
                          {formatUsd(trade.unit_price_cents)}
                        </td>
                        <td className="num px-2 py-1.5 text-right text-text2">
                          {formatUsd(trade.gross_cents)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Panel>
  )
}
