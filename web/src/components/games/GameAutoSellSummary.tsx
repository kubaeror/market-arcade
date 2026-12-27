import type { GameAutoSellResult } from '../../api/games'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'

export interface GameAutoSellSummaryProps {
  autoSell?: GameAutoSellResult | null
  nameForSku?: (sku: string) => string | undefined
  className?: string
}

function groupName(
  group: { sku: string; display_name?: string | null },
  nameForSku?: (sku: string) => string | undefined,
): string {
  return itemDisplayName({
    display_name: group.display_name,
    name: nameForSku?.(group.sku),
    sku: group.sku,
  })
}

/** Server-authoritative summary of outcomes automatically sold after result
 * creation via the explicit saved opt-in threshold preference. */
export function GameAutoSellSummary({
  autoSell,
  nameForSku,
  className,
}: GameAutoSellSummaryProps) {
  if (!autoSell) {
    return null
  }
  return (
    <section
      data-testid="game-auto-sell-summary"
      aria-label="Auto-sell summary"
      className={`games-panel rounded-card border border-line bg-bg/40 px-3 py-2 text-xs ${className ?? ''}`}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="font-display text-xs font-semibold text-text">Auto-sell applied</h3>
        <Badge tone="outline" data-tone="outline" className="games-chip">
          opt-in · below {formatUsd(autoSell.threshold_cents)}
        </Badge>
      </div>
      <p className="mt-1 text-[10px] text-text3">
        Saved opt-in preference sold eligible groups strictly below the threshold to VAULT after
        result creation. Protected groups stay unsold.
      </p>
      {autoSell.sold_groups.length > 0 ? (
        <ul className="mt-2 space-y-1">
          {autoSell.sold_groups.map((group) => (
            <li
              key={`sold:${group.sku}`}
              data-testid="game-auto-sell-sold-group"
              data-sku={group.sku}
              className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-profit/25 bg-profit/8 px-2.5 py-1.5"
            >
              <span className="min-w-0 truncate font-semibold text-text">
                {groupName(group, nameForSku)} ×{group.qty}
              </span>
              <span className="num shrink-0 font-semibold text-profit">
                +{formatUsd(group.proceeds_cents)}
              </span>
            </li>
          ))}
        </ul>
      ) : (
        <p className="mt-2 text-[11px] text-text3">No groups were sold.</p>
      )}
      {autoSell.skipped_groups.length > 0 && (
        <div className="mt-2 space-y-1">
          <p className="text-[10px] font-semibold tracking-wide text-text3 uppercase">
            Skipped / protected
          </p>
          <ul className="space-y-1">
            {autoSell.skipped_groups.map((group) => (
              <li
                key={`skipped:${group.sku}:${group.reason}`}
                data-testid="game-auto-sell-skipped-group"
                data-sku={group.sku}
                data-reason={group.reason}
                className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-warn/25 bg-warn/8 px-2.5 py-1.5"
              >
                <span className="min-w-0 truncate text-text2">
                  {groupName(group, nameForSku)} ×{group.qty}
                </span>
                <span className="num shrink-0 text-[10px] text-warn">{group.reason}</span>
              </li>
            ))}
          </ul>
        </div>
      )}
      <p className="num mt-2 text-[11px] text-text2">
        Total proceeds {formatUsd(autoSell.total_proceeds_cents)} · Vault balance after{' '}
        {formatUsd(autoSell.wallet_vault_after_cents)}
      </p>
    </section>
  )
}
