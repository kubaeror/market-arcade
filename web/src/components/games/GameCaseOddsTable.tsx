import type { GameCaseDropView } from '../../api/games'
import { formatPercentBps, formatUsd, humanizeKey } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'

export interface GameCaseOddsTableProps {
  entries: GameCaseDropView[]
  lookup?: ReadonlyMap<string, { name: string; image: string }>
}

/** Explicit case drop table with names/images and probability sum. Odds are
 * rendered exactly as provided by the server — no client-side odds math. */
export function GameCaseOddsTable({ entries, lookup }: GameCaseOddsTableProps) {
  const totalBps = entries.reduce((sum, entry) => sum + entry.probability_bps, 0)

  return (
    <div className="min-w-0 overflow-x-auto rounded-panel border border-line bg-surface">
      <table className="w-full min-w-[560px] border-collapse text-left text-xs">
        <caption className="sr-only">Explicit case drop table and odds</caption>
        <thead className="border-b border-line bg-raised/40 text-[10px] tracking-wide text-text3 uppercase">
          <tr>
            <th scope="col" className="px-3 py-2 font-semibold">Item</th>
            <th scope="col" className="px-3 py-2 font-semibold">Category</th>
            <th scope="col" className="px-3 py-2 text-right font-semibold">Odds</th>
            <th scope="col" className="px-3 py-2 text-right font-semibold">Expected value</th>
            <th scope="col" className="px-3 py-2 text-right font-semibold">Live value</th>
          </tr>
        </thead>
        <tbody>
          {entries.map((entry) => {
            const resolved = lookup?.get(entry.sku)
            const image = resolved?.image ?? entry.image
            const name = itemDisplayName({
              name: resolved?.name ?? entry.name,
              sku: entry.sku,
            })
            return (
              <tr
                key={entry.sku}
                data-testid="game-odds-row"
                data-sku={entry.sku}
                data-top-tier={entry.is_top_tier ? 'true' : 'false'}
                className="border-b border-line/60 last:border-b-0"
              >
                <td className="px-3 py-2">
                  <div className="flex min-w-0 items-center gap-2.5">
                    <span className="flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line bg-bg/60">
                      <ItemImage image={image} alt={name} className="size-full p-1" />
                    </span>
                    <div className="min-w-0">
                      <p className="truncate text-xs font-semibold text-text" title={name}>
                        {name}
                      </p>
                      <p className="num truncate text-[10px] text-text3" title={entry.sku}>
                        {entry.sku}
                      </p>
                    </div>
                  </div>
                </td>
                <td className="px-3 py-2">
                  <div className="flex flex-wrap items-center gap-1">
                    <Badge tone="neutral">{humanizeKey(entry.category)}</Badge>
                    {entry.is_top_tier && <Badge tone="lavender">Top tier</Badge>}
                    {entry.stackable && <Badge tone="outline">Stackable</Badge>}
                  </div>
                </td>
                <td className="num px-3 py-2 text-right font-semibold text-text">
                  {formatPercentBps(entry.probability_bps, { signed: false })}
                </td>
                <td className="num px-3 py-2 text-right text-text2">
                  {formatUsd(entry.expected_intrinsic_value_cents)}
                </td>
                <td className="num px-3 py-2 text-right text-text2">
                  {formatUsd(entry.live_intrinsic_value_cents)}
                </td>
              </tr>
            )
          })}
        </tbody>
        <tfoot className="border-t border-line bg-raised/30">
          <tr>
            <td colSpan={2} className="px-3 py-2 text-[11px] font-semibold text-text2">
              Total probability (server table)
            </td>
            <td
              data-testid="game-odds-total"
              className="num px-3 py-2 text-right font-bold text-text"
            >
              {formatPercentBps(totalBps, { signed: false })}
            </td>
            <td colSpan={2} className="num px-3 py-2 text-right text-[10px] text-text3">
              {totalBps} bps
            </td>
          </tr>
        </tfoot>
      </table>
    </div>
  )
}
