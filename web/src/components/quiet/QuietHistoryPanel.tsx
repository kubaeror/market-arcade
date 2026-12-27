import { useMemo } from 'react'
import { EyeOff, History, RefreshCw, ShieldAlert } from 'lucide-react'

import type { MarketItemSummary, QuietLedgerEntry } from '../../api/types'
import { shortRef } from '../../lib/actorLabels'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { cn } from '../../lib/cn'
import { formatSignedUsd, formatUsd, formatWorldTime } from '../../lib/format'
import { leakTierLabel, quietArchetypeLabel, quietInstanceLineLabels, quietPctLabel } from '../../lib/quiet'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

function lineList(
  entry: QuietLedgerEntry,
  side: 'give' | 'receive',
  lookup: ReadonlyMap<string, MarketItemSummary>,
): string {
  const stacks = side === 'give' ? entry.give_stacks : entry.receive_stacks
  const parts = [
    ...stacks.map((line) => `${itemDisplayName({ name: lookup.get(line.sku)?.name, sku: line.sku })} ×${line.qty}`),
    ...quietInstanceLineLabels(entry, side),
  ]
  return parts.length > 0 ? parts.join(', ') : 'No items'
}

export function QuietHistoryPanel({
  entries,
  loading,
  error,
  onRetry,
  refreshing = false,
}: {
  entries: QuietLedgerEntry[]
  loading: boolean
  error: unknown
  onRetry: () => void
  refreshing?: boolean
}) {
  const totalPnl = useMemo(
    () => entries.reduce((total, entry) => total + entry.realized_pnl_cents, 0),
    [entries],
  )
  const skus = useMemo(
    () => entries.flatMap((entry) => [...entry.give_stacks, ...entry.receive_stacks].map((line) => line.sku)),
    [entries],
  )
  const skuLookup = useSkuLookup(skus)
  if (loading) {
    return <SkeletonRows rows={5} label="Loading quiet ledger…" />
  }
  if (error) {
    return <ErrorState error={error} onRetry={onRetry} />
  }
  if (entries.length === 0) {
    return (
      <EmptyState
        icon={<History className="size-5" />}
        title="Your Quiet Ledger is empty"
        description="Settled Quiet trades are recorded here privately for your profile only. They never appear on the Global Tape, public API, newsroom or other profiles’ views."
      />
    )
  }

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="flex items-center gap-2 text-body-lg leading-relaxed text-text3">
          <EyeOff className="size-3.5 text-lavender" aria-hidden />
          Private Quiet Ledger · visible only to your profile. Realized P&amp;L total:{' '}
          <span className={cn('num font-semibold', totalPnl >= 0 ? 'text-profit' : 'text-loss')}>
            {formatSignedUsd(totalPnl)}
          </span>
        </p>
        <Button
          variant="ghost"
          size="sm"
          leftIcon={<RefreshCw className="size-3.5" />}
          onClick={onRetry}
          loading={refreshing}
        >
          Refresh history
        </Button>
      </div>

      <div className="panel-surface overflow-hidden">
        <Table>
          <THead>
            <TR>
              <TH>Time / deal</TH>
              <TH>Counterparty</TH>
              <TH>You gave</TH>
              <TH>You received</TH>
              <TH className="text-right">Cut</TH>
              <TH className="text-right">Top-ups</TH>
              <TH className="text-right">Realized P&amp;L</TH>
              <TH>Exposure</TH>
              <TH>Leak</TH>
            </TR>
          </THead>
          <TBody>
            {entries.map((entry) => (
              <TR key={entry.id}>
                <TD className="whitespace-nowrap">
                  <p className="text-body-lg text-text2">{formatWorldTime(entry.at_ms)}</p>
                  <p className="num text-micro text-text3" title={entry.deal_id}>
                    {shortRef(entry.deal_id)}
                  </p>
                </TD>
                <TD>
                  <p className="font-display text-xs font-semibold text-text">{entry.label}</p>
                  <p className="text-micro text-text3">{quietArchetypeLabel(entry.archetype)}</p>
                  <Badge tone={entry.initiator === 'profile' ? 'lavender' : 'info'} className="mt-1 text-micro">
                    {entry.initiator === 'profile' ? 'You initiated' : 'Counterparty'}
                  </Badge>
                </TD>
                <TD className="max-w-[190px] text-body-lg text-text2">
                  <p className="truncate" title={lineList(entry, 'give', skuLookup)}>
                    {lineList(entry, 'give', skuLookup)}
                  </p>
                  <p className="num mt-0.5 text-micro text-text3">
                    {formatUsd(entry.give_value_cents)} · {quietPctLabel(entry.give_pct_bps)} · FVM{' '}
                    {formatUsd(entry.give_fvm_cents)}
                  </p>
                </TD>
                <TD className="max-w-[190px] text-body-lg text-text2">
                  <p className="truncate" title={lineList(entry, 'receive', skuLookup)}>
                    {lineList(entry, 'receive', skuLookup)}
                  </p>
                  <p className="num mt-0.5 text-micro text-text3">
                    {formatUsd(entry.receive_value_cents)} · {quietPctLabel(entry.receive_pct_bps)} · FVM{' '}
                    {formatUsd(entry.receive_fvm_cents)}
                  </p>
                </TD>
                <TD className="num text-right text-text2">
                  {formatUsd(entry.cut_cents)}
                  <span className="block text-micro text-text3">{quietPctLabel(entry.cut_bps)}</span>
                </TD>
                <TD className="num text-right text-body-lg text-text2">
                  {entry.profile_topup_cents > 0 ? `+${formatUsd(entry.profile_topup_cents)}` : '—'}
                  {entry.counterparty_topup_cents > 0 && (
                    <span className="block text-lavender-dim">−{formatUsd(entry.counterparty_topup_cents)}</span>
                  )}
                  <span className="block text-micro text-text3">
                    basis {formatUsd(entry.received_cost_basis_cents)}
                  </span>
                  {entry.counterparty_label && entry.counterparty_balance_delta_cents != null && (
                    <span className="block text-micro text-text3" data-testid="quiet-ledger-counterparty">
                      {entry.counterparty_label} {formatSignedUsd(entry.counterparty_balance_delta_cents)}
                    </span>
                  )}
                </TD>
                <TD className={cn('num text-right font-semibold', entry.realized_pnl_cents >= 0 ? 'text-profit' : 'text-loss')}>
                  {formatSignedUsd(entry.realized_pnl_cents)}
                </TD>
                <TD className="num text-body-lg text-text2">
                  {entry.exposure_before} → {entry.exposure_after}
                </TD>
                <TD>
                  {entry.leaked ? (
                    <Badge tone={entry.leak_tier === 'expose' ? 'loss' : entry.leak_tier === 'whale_watch' ? 'warn' : 'lavender'} className="gap-1">
                      <ShieldAlert className="size-3" aria-hidden />
                      {leakTierLabel(entry.leak_tier)}
                    </Badge>
                  ) : (
                    <Badge tone="profit">Private</Badge>
                  )}
                </TD>
              </TR>
            ))}
          </TBody>
        </Table>
      </div>
      <p className="text-micro leading-relaxed text-text3">
        Leaked entries mark that a rumor, Whale Watch item or Exposé was generated after settlement. Quiet Ledger
        records are never exposed in public tape, other profiles’ queries, newsroom or SSE payloads.
      </p>
    </div>
  )
}
