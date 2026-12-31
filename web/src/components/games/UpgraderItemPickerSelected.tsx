import type { UpgradeInputSummary } from '../../api/games'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import type {
  StakeEntry,
  UpgraderStakeSelection,
} from './useUpgraderItemPicker'

export function UpgraderItemPickerSelected({
  value,
  entries,
  entryByKey,
  inputSummaries,
  disabled,
  selectedCount,
  totalUnits,
  removeSelected,
}: {
  value: UpgraderStakeSelection
  entries: StakeEntry[]
  entryByKey: Map<string, StakeEntry>
  inputSummaries?: UpgradeInputSummary[]
  disabled: boolean
  selectedCount: number
  totalUnits: number
  removeSelected: (kind: 'instance' | 'stack', idOrSku: string) => void
}) {
  return (
    <div
      data-testid="upgrader-selected-stake"
      className="games-stake-tray space-y-2 p-3"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-[11px] font-semibold text-text2">
          Selected stake
          {selectedCount > 0 && (
            <span className="num ml-1.5 text-[10px] font-normal text-text3">
              {totalUnits} selected unit{totalUnits === 1 ? '' : 's'}
            </span>
          )}
        </p>
      </div>
      {selectedCount === 0 ? (
        <p className="text-xs text-text3">No stake selected.</p>
      ) : (
        <ul className="space-y-1.5">
          {value.instance_ids.map((instanceId) => {
            const entry =
              entries.find(
                (candidate) =>
                  candidate.kind === 'instance' && candidate.itemId === instanceId,
              ) ?? entryByKey.get(`instance:${instanceId}`)
            const item = entry?.item
            const name = entry?.name ?? itemDisplayName({ sku: item?.sku ?? instanceId })
            const summary = inputSummaries?.find(
              (input) => input.kind === 'instance' && input.item_id === instanceId,
            )
            const unitValue = summary?.unit_intrinsic_value_cents ?? entry?.unitValueCents ?? 0
            const totalValue = summary?.total_intrinsic_value_cents ?? unitValue
            return (
              <li
                key={`instance:${instanceId}`}
                data-testid="upgrader-selected-line"
                className="games-stake-line flex flex-wrap items-center justify-between gap-2 px-2.5 py-1.5 text-xs"
              >
                <span className="min-w-0">
                  <span className="block truncate font-semibold text-text">{name}</span>
                  <span className="num text-[10px] text-text3">
                    qty 1 · unit {formatUsd(unitValue)} · total {formatUsd(totalValue)}
                  </span>
                </span>
                <button
                  type="button"
                  aria-label={`Remove ${name} from stake`}
                  disabled={disabled}
                  onClick={() => removeSelected('instance', instanceId)}
                  className="games-stake-remove rounded px-1.5 py-1 text-xs disabled:opacity-40"
                >
                  ×
                </button>
              </li>
            )
          })}
          {value.stacks.map((input) => {
            const entry = entryByKey.get(`stack:${input.sku}`)
            const name = entry?.name ?? itemDisplayName({ sku: input.sku })
            const matchingSummaries =
              inputSummaries?.filter(
                (summary) => summary.kind === 'stack' && summary.sku === input.sku,
              ) ?? []
            const unitValue =
              matchingSummaries[0]?.unit_intrinsic_value_cents ?? entry?.unitValueCents ?? 0
            const totalValue =
              matchingSummaries.length > 0
                ? matchingSummaries.reduce(
                    (sum, summary) => sum + summary.total_intrinsic_value_cents,
                    0,
                  )
                : unitValue * input.qty
            return (
              <li
                key={`stack:${input.sku}`}
                data-testid="upgrader-selected-line"
                className="games-stake-line flex flex-wrap items-center justify-between gap-2 px-2.5 py-1.5 text-xs"
              >
                <span className="min-w-0">
                  <span className="block truncate font-semibold text-text">{name}</span>
                  <span className="num text-[10px] text-text3">
                    ×{input.qty} · unit {formatUsd(unitValue)} · total {formatUsd(totalValue)}
                  </span>
                </span>
                <button
                  type="button"
                  aria-label={`Remove ${name} from stake`}
                  disabled={disabled}
                  onClick={() => removeSelected('stack', input.sku)}
                  className="games-stake-remove rounded px-1.5 py-1 text-xs disabled:opacity-40"
                >
                  ×
                </button>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
