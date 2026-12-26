import { useMemo } from 'react'
import { Clock3, EyeOff, Radio, RefreshCw } from 'lucide-react'

import type { MarketItemSummary, QuietIndication } from '../../api/types'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { cn } from '../../lib/cn'
import { editionText, wearText } from '../../lib/enumLabels'
import { formatCountdown, formatQty, formatUsd } from '../../lib/format'
import { quietPctLabel } from '../../lib/quiet'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { ItemImage } from '../ui/ItemImage'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

export interface QuietIndicationsPanelProps {
  indications: QuietIndication[]
  loading: boolean
  error: unknown
  onRetry: () => void
  refreshing?: boolean
  nowMs: number
  onOpen: (indication: QuietIndication) => void
}

export function QuietIndicationsPanel({
  indications,
  loading,
  error,
  onRetry,
  refreshing = false,
  nowMs,
  onOpen,
}: QuietIndicationsPanelProps) {
  const uniqueSkus = useMemo(
    () => [...new Set(indications.map((item) => item.sku))].sort(),
    [indications],
  )
  const details = useSkuLookup(uniqueSkus)

  if (loading) {
    return <SkeletonRows rows={5} label="Loading quiet indications" />
  }
  if (error) {
    return <ErrorState error={error} onRetry={onRetry} />
  }

  const bids = indications.filter((item) => item.side === 'bid')
  const asks = indications.filter((item) => item.side === 'ask')

  if (indications.length === 0) {
    return (
      <EmptyState
        icon={<Radio className="size-5" />}
        title="No private indications this round"
        description="Cipher’s anonymous books refresh on a deterministic schedule. When a counterparty bids or asks, the indication appears here with its percentage of FVM and expiry."
        action={
          <Button variant="secondary" size="sm" onClick={onRetry} loading={refreshing}>
            Refresh indications
          </Button>
        }
      />
    )
  }

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="flex items-center gap-2 text-body-lg leading-relaxed text-text3">
          <EyeOff className="size-3.5 text-lavender" aria-hidden />
          Private indications are visible only to you. Accepting executes against the counterparty’s private book —
          no public print or market impact.
        </p>
        <Button
          variant="ghost"
          size="sm"
          leftIcon={<RefreshCw className="size-3.5" />}
          onClick={onRetry}
          loading={refreshing}
        >
          Refresh
        </Button>
      </div>

      <IndicationTable
        title="Quiet bids"
        subtitle="Anonymous buyers want to buy these units from you"
        tone="lavender"
        items={bids}
        details={details}
        nowMs={nowMs}
        actionLabel="Fulfill bid"
        emptyLabel="No private bids are active right now."
        onOpen={onOpen}
      />
      <IndicationTable
        title="Quiet asks"
        subtitle="Anonymous sellers offer these units to you"
        tone="lavender-dim"
        items={asks}
        details={details}
        nowMs={nowMs}
        actionLabel="Accept ask"
        emptyLabel="No private asks are active right now."
        onOpen={onOpen}
      />
    </div>
  )
}

function IndicationTable({
  title,
  subtitle,
  tone,
  items,
  details,
  nowMs,
  actionLabel,
  emptyLabel,
  onOpen,
}: {
  title: string
  subtitle: string
  tone: 'lavender' | 'lavender-dim'
  items: QuietIndication[]
  details: Map<string, MarketItemSummary>
  nowMs: number
  actionLabel: string
  emptyLabel: string
  onOpen: (indication: QuietIndication) => void
}) {
  return (
    <Panel
      tone={tone}
      title={
        <span className="flex items-center gap-2">
          <span
            className={cn(
              'size-2 rounded-full',
              tone === 'lavender'
                ? 'bg-lavender shadow-[0_0_8px_var(--color-lavender)]'
                : 'bg-lavender-dim shadow-[0_0_8px_var(--color-lavender-dim)]',
            )}
            aria-hidden
          />
          {title}
        </span>
      }
      subtitle={subtitle}
      action={
        <Badge tone={tone === 'lavender' ? 'lavender' : 'info'} className="num">
          {items.length}
        </Badge>
      }
      bodyClassName="p-0"
    >
      {items.length === 0 ? (
        <p className="px-4 py-6 text-center text-xs text-text3">{emptyLabel}</p>
      ) : (
        <Table>
          <THead>
            <TR>
              <TH>Item</TH>
              <TH className="text-right">Qty left</TH>
              <TH className="text-right">% FVM</TH>
              <TH className="text-right">Implied USD</TH>
              <TH>Expires</TH>
              <TH>Counterparty</TH>
              <TH className="text-right">Action</TH>
            </TR>
          </THead>
          <TBody>
            {items.map((indication) => {
              const detail = details.get(indication.sku)
              const impliedCents =
                detail != null ? Math.round((detail.fvm_cents * indication.pct_bps) / 10_000) : null
              const expired = indication.expires_at_ms <= nowMs
              const displayName = itemDisplayName({
                name: indication.display_name ?? detail?.name,
                sku: indication.sku,
              })
              return (
                <TR key={indication.id}>
                  <TD>
                    <div className="flex items-center gap-2.5">
                      <div
                        className="flex size-9 shrink-0 items-center justify-center overflow-hidden rounded-inner border border-line"
                        style={{
                          background: detail
                            ? `radial-gradient(circle at 50% 30%, ${detail.rarity_color}30, var(--color-canvas) 80%)`
                            : undefined,
                        }}
                      >
                        <ItemImage image={detail?.image} alt={displayName} className="size-full p-1" />
                      </div>
                      <div className="min-w-0">
                        <p
                          className="max-w-[220px] truncate text-xs font-semibold text-text"
                          title={displayName}
                        >
                          {displayName}
                        </p>
                        <p className="text-micro text-text3" title={indication.sku}>
                          {[
                            detail?.wear_name ?? wearText(detail?.wear ?? null),
                            detail?.edition && detail.edition !== 'normal'
                              ? editionText(detail.edition)
                              : null,
                            detail?.rarity_name,
                            indication.stackable ? 'Stackable' : 'Unique',
                          ]
                            .filter(Boolean)
                            .join(' · ')}
                        </p>
                      </div>
                    </div>
                  </TD>
                  <TD className="num text-right text-text2">{formatQty(indication.qty_remaining)}</TD>
                  <TD className="num text-right font-semibold text-text">{quietPctLabel(indication.pct_bps)}</TD>
                  <TD className="num text-right text-text2">
                    {impliedCents != null ? formatUsd(impliedCents) : '—'}
                    {detail && <span className="block text-micro text-text3">FVM {formatUsd(detail.fvm_cents)}</span>}
                  </TD>
                  <TD>
                    <span className={cn('num inline-flex items-center gap-1 text-body-lg', expired ? 'text-text3' : 'text-text2')}>
                      <Clock3 className="size-3" aria-hidden />
                      {expired ? 'Expired' : formatCountdown(indication.expires_at_ms - nowMs)}
                    </span>
                  </TD>
                  <TD>
                    <Badge tone="neutral" mono>
                      {indication.label}
                    </Badge>
                  </TD>
                  <TD className="text-right">
                    <Button
                      size="sm"
                      variant={tone === 'lavender' ? 'primary' : 'market'}
                      disabled={expired || indication.qty_remaining === 0}
                      onClick={() => onOpen(indication)}
                    >
                      {actionLabel}
                    </Button>
                  </TD>
                </TR>
              )
            })}
          </TBody>
        </Table>
      )}
    </Panel>
  )
}
