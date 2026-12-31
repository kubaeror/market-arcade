import { Award, ShieldCheck } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionLabel } from '../../lib/catalogFacets'
import { formatSignedUsd, formatUsd } from '../../lib/format'
import { instanceDisplayName, stackDisplayName } from '../../lib/skuDisplay'
import { certificateTierLabel } from '../../lib/vault'
import { NON_TRADABLE_REASON, NOT_TRADABLE_LABEL } from '../../lib/tradability'
import { Badge } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'
import { RarityBar } from '../ui/RarityBar'
import type { InstanceDetailDerived } from './useInstanceDetailDrawer'

export function InstanceDetailSummary({
  entry,
  isInstance,
  isStack,
  tradable,
  derived,
}: {
  entry: InventoryItem
  isInstance: boolean
  isStack: boolean
  tradable: boolean
  derived: InstanceDetailDerived
}) {
  const { displayName, pnlPositive, pnlNegative, cert } = derived

  return (
    <div
      className="relative flex flex-col gap-3 overflow-hidden rounded-panel border border-line p-3 sm:flex-row sm:items-center"
      style={{
        background: `radial-gradient(80% 140% at 8% 0%, ${entry.rarity_color}20 0%, transparent 60%), var(--color-canvas)`,
      }}
    >
      <div
        className="relative flex h-28 w-full shrink-0 items-center justify-center overflow-hidden rounded-xl border border-line sm:w-36"
        style={{
          background: `radial-gradient(100% 100% at 50% 0%, ${entry.rarity_color}26, var(--color-hero-to) 72%)`,
        }}
      >
        <ItemImage
          image={entry.image}
          alt={displayName}
          className="size-full p-2"
          glowColor={entry.rarity_color}
        />
        {isStack && (
          <span className="num absolute top-1.5 right-1.5 rounded-md border border-lavender/45 bg-black/70 px-1.5 py-0.5 text-micro font-bold text-lavender">
            ×{entry.qty}
          </span>
        )}
        <RarityBar color={entry.rarity_color} className="absolute inset-x-0 bottom-0" />
      </div>
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-1.5">
          <Badge tone="neutral">{entry.category_name}</Badge>
          <Badge tone={entry.provenance_eligible ? 'info' : 'neutral'}>
            <ShieldCheck className="size-3" aria-hidden />
            {entry.provenance_eligible ? 'Pedigree eligible' : 'Standard item'}
          </Badge>
          {cert && (
            <Badge tone="profit">
              <Award className="size-3" aria-hidden /> {certificateTierLabel(cert.tier)}
            </Badge>
          )}
          {!tradable && (
            <Badge tone="neutral" title={NON_TRADABLE_REASON}>
              {NOT_TRADABLE_LABEL}
            </Badge>
          )}
          {entry.is_container && (
            <Badge tone="lavender">Container</Badge>
          )}
        </div>
        <p className="mt-1.5 text-micro text-text3">
          {isInstance
            ? `${editionLabel(entry.edition) ?? 'Unique instance'} · ${instanceDisplayName(entry.instance_id ?? entry.id)}`
            : `${stackDisplayName(entry.stack_id ?? entry.id)} · ${entry.qty} unit${entry.qty === 1 ? '' : 's'}`}
        </p>
        <div className="mt-2 grid grid-cols-2 gap-x-4 gap-y-1.5 text-micro sm:grid-cols-4">
          <div>
            <p className="text-micro tracking-wide text-text3 uppercase">Unit FVM</p>
            <p className="num text-text">{formatUsd(entry.unit_value_cents)}</p>
          </div>
          <div>
            <p className="text-micro tracking-wide text-text3 uppercase">Total value</p>
            <p className="num font-semibold text-text">{formatUsd(entry.value_cents)}</p>
          </div>
          <div>
            <p className="text-micro tracking-wide text-text3 uppercase">Cost basis</p>
            <p className="num text-text2">{formatUsd(entry.cost_basis_cents)}</p>
          </div>
          <div>
            <p className="text-micro tracking-wide text-text3 uppercase">Unrealized P&amp;L</p>
            <p
              className={cn(
                'num font-semibold',
                pnlPositive ? 'text-profit' : pnlNegative ? 'text-loss' : 'text-text2',
              )}
            >
              {formatSignedUsd(entry.pnl_cents)}
            </p>
          </div>
        </div>
      </div>
    </div>
  )
}
