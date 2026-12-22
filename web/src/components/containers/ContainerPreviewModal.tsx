import { AlertTriangle, KeyRound, Package, Sparkles } from 'lucide-react'

import type { ContainerPreviewResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import {
  formatDuration,
  formatPercentBps,
  formatQty,
  formatUsd,
  humanizeKey,
} from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { SkeletonRows } from '../ui/Skeleton'
import { ErrorState, InlineError } from '../ui/States'

function previewReasonLabel(preview: ContainerPreviewResponse): string {
  switch (preview.reason) {
    case 'missing_keys':
      return 'Not enough matching keys to open the requested quantity.'
    case 'insufficient_items':
      return 'Not enough containers owned for the requested quantity.'
    case 'invalid_qty':
      return `Requested quantity is outside this opening's bounds — at most ${formatQty(preview.max_bulk_open)} per request and ${formatQty(preview.max_opens)} openable now.`
    case 'collateral_locked':
      return 'Some containers or keys are locked as loan collateral and cannot be opened right now.'
    case 'container_not_openable':
      return 'This item is not an openable container.'
    default:
      return preview.reason ? preview.reason.replace(/_/g, ' ') : 'This opening cannot proceed right now.'
  }
}

/** Container opening preview: key requirements, EV, bulk bounds and odds table. */
export function ContainerPreviewModal({
  open,
  preview,
  loading,
  error,
  executeError,
  confirming,
  onClose,
  onRetry,
  onConfirm,
}: {
  open: boolean
  preview: ContainerPreviewResponse | null
  loading: boolean
  error: unknown
  executeError?: unknown
  confirming: boolean
  onClose: () => void
  onRetry: () => void
  onConfirm: () => void
}) {
  const displayName = preview ? itemDisplayName({ name: preview.name, sku: preview.sku, base_id: preview.container_id }) : null
  const keyDisplayName = preview?.requires_key
    ? itemDisplayName({ name: preview.key_name, sku: preview.key_sku })
    : null
  const odds = preview
    ? [...preview.odds].sort(
        (a, b) =>
          b.probability_bps - a.probability_bps || a.target_sku.localeCompare(b.target_sku),
      )
    : []
  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        preview ? (
          <span className="flex items-center gap-2">
            <Package className="size-4 text-lavender" aria-hidden /> Open {displayName}
          </span>
        ) : (
          'Container preview'
        )
      }
      description="Server-computed odds, key requirements and current-FVM expected value. Opening is atomic and irreversible."
      size="xl"
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={confirming}>
            Cancel
          </Button>
          <Button
            variant="primary"
            onClick={onConfirm}
            loading={confirming}
            disabled={!preview || !preview.can_open || loading}
          >
            {preview
              ? preview.can_open
                ? `Open ${preview.requested_qty} container${preview.requested_qty === 1 ? '' : 's'}`
                : 'Cannot open'
              : 'Open containers'}
          </Button>
        </>
      }
    >
      {loading && !preview ? (
        <SkeletonRows rows={8} />
      ) : error != null ? (
        <ErrorState error={error} title="Could not preview this opening" onRetry={onRetry} compact />
      ) : preview ? (
        <div className="space-y-4">
          {executeError != null && <InlineError error={executeError} />}

          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <Stat label="Containers owned" value={formatQty(preview.container_qty)} />
            <Stat
              label={preview.requires_key ? 'Matching keys' : 'Key requirement'}
              value={preview.requires_key ? `${formatQty(preview.key_qty)} owned` : 'Keyless'}
              tone={preview.requires_key && preview.key_qty < preview.requested_qty ? 'warn' : 'default'}
            />
            <Stat
              label="Requested opens"
              value={`${formatQty(preview.requested_qty)} / ${formatQty(preview.possible_opens)} possible`}
              tone="lavender"
            />
            <Stat
              label="Keys needed"
              value={preview.requires_key ? formatQty(preview.requested_qty) : '0'}
              tone={preview.requires_key ? 'warn' : 'default'}
            />
            <Stat label="EV per open" value={formatUsd(preview.ev_per_open_cents)} />
            <Stat label="EV total" value={formatUsd(preview.ev_total_cents)} tone="lavender" />
            <Stat label="Reward lock" value={formatDuration(preview.lock_ms)} />
            <Stat label="Big pull threshold" value={formatUsd(preview.big_pull_threshold_cents)} />
          </div>

          <div className="flex flex-wrap items-center gap-2 rounded-card border border-line bg-bg/40 px-3 py-2 text-[11px] text-text3">
            <span className="num">
              Max per request: <span className="text-text2">{formatQty(preview.max_bulk_open)}</span>
            </span>
            <span className="num">
              Max openable now: <span className="text-text2">{formatQty(preview.max_opens)}</span>
            </span>
            {preview.requires_key && (
              <span className="inline-flex items-center gap-1 text-text2">
                <KeyRound className="size-3.5 text-lavender" aria-hidden />
                Key:{' '}
                <span
                  className="text-lavender"
                  title={preview.key_sku ?? undefined}
                >
                  {keyDisplayName ?? 'Matching key'}
                </span>
              </span>
            )}
            {!preview.requires_key && (
              <span className="inline-flex items-center gap-1 text-lavender-dim">
                <Sparkles className="size-3.5" aria-hidden /> No key required
              </span>
            )}
          </div>

          {!preview.can_open && (
            <p
              className={cn(
                'flex items-start gap-2 rounded-card border border-loss/30 bg-loss/[0.05] p-3 text-xs text-loss',
              )}
            >
              <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
              <span>{previewReasonLabel(preview)}</span>
            </p>
          )}

          <div>
            <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
              <h3 className="micro-label text-text3">
                Odds by rarity &amp; outcome · {odds.length} outcom{odds.length === 1 ? 'e' : 'es'}
              </h3>
              <span className="text-[10px] text-text3">
                Probabilities sum to 100% · values use current FVM (StatTrak chance included in EV)
              </span>
            </div>
            <div className="max-h-[min(42vh,380px)] overflow-auto rounded-card border border-line">
              <table className="w-full text-[11px]">
                <thead className="sticky top-0 z-10 bg-raised/95 text-[9px] tracking-wide text-text3 uppercase backdrop-blur">
                  <tr>
                    <th className="px-2.5 py-2 text-left font-medium">Outcome</th>
                    <th className="px-2.5 py-2 text-left font-medium">Group</th>
                    <th className="px-2.5 py-2 text-right font-medium">Chance</th>
                    <th className="px-2.5 py-2 text-right font-medium">Est. value</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-line/70">
                  {odds.map((row, index) => (
                    <tr key={`${row.target_sku}-${index}`} className={row.is_rare_special ? 'bg-lavender/[0.035]' : ''}>
                      <td className="px-2.5 py-2">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span
                            className="font-medium text-text"
                            title={itemDisplayName({
                              display_name: row.target_name,
                              sku: row.target_sku,
                              base_id: row.base_id,
                            })}
                          >
                            {itemDisplayName({
                              display_name: row.target_name,
                              sku: row.target_sku,
                              base_id: row.base_id,
                            })}
                          </span>
                          {row.is_rare_special && (
                            <Badge tone="lavender" className="px-1.5 py-0 text-[9px]">
                              Rare special
                            </Badge>
                          )}
                        </div>
                        <span className="num block truncate text-[9px] text-text3" title={row.target_sku}>
                          {row.target_sku}
                        </span>
                      </td>
                      <td className="px-2.5 py-2 text-text2">
                        {row.is_rare_special ? 'Knife / Glove' : humanizeKey(row.group)}
                      </td>
                      <td className="num px-2.5 py-2 text-right text-text">
                        {formatPercentBps(row.probability_bps, { signed: false, decimals: 2 })}
                      </td>
                      <td className="px-2.5 py-2 text-right">
                        <span className="num text-text">{formatUsd(row.estimated_value_cents)}</span>
                        {row.stat_trak_chance_bps > 0 && (
                          <span className="num block text-[9px] text-lavender-dim">
                            ST {formatPercentBps(row.stat_trak_chance_bps, { signed: false, decimals: 1 })}
                            {row.estimated_stat_trak_value_cents != null
                              ? ` · ${formatUsd(row.estimated_stat_trak_value_cents)}`
                              : ''}
                          </span>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>

          <p className="text-[11px] leading-relaxed text-text3">
            EV is estimated from current FVM and does not guarantee any single result. Outcomes are
            minted with a {formatDuration(preview.lock_ms)} lock and inherit cost basis from the
            consumed containers{preview.requires_key ? ' and keys' : ''}.
          </p>
        </div>
      ) : null}
    </Modal>
  )
}

function Stat({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'lavender' | 'warn'
}) {
  return (
    <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'num mt-0.5 text-sm font-semibold',
          tone === 'lavender' ? 'text-lavender' : tone === 'warn' ? 'text-warn' : 'text-text',
        )}
      >
        {value}
      </p>
    </div>
  )
}
