import { ShieldCheck, Sparkles } from 'lucide-react'

import type { ShopCatalogItem, VaultInstanceSummary } from '../../api/types'
import { useVaultItemDetail } from '../../hooks/vaultQueries'
import { cn } from '../../lib/cn'
import { wearLabel } from '../../lib/enumLabels'
import { floatView } from '../../lib/floatView'
import { formatFloatMicro, formatUsd } from '../../lib/format'
import { shortRef } from '../../lib/actorLabels'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { FloatBadges } from '../ui/FloatBadges'
import { ItemImage } from '../ui/ItemImage'
import { Modal } from '../ui/Modal'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, InlineError } from '../ui/States'

export interface ShopInstancePickerProps {
  open: boolean
  item: ShopCatalogItem | null
  selectedInstanceId?: string | null
  onSelect: (item: ShopCatalogItem, instance: VaultInstanceSummary) => void
  onRemove: () => void
  onClose: () => void
}

/**
 * Picks a concrete house retail `instance_id` for a unique (non-stackable)
 * VAULT730 Shop SKU from `GET /api/vault/items/{sku}` `instances[]`, showing
 * float/pattern/price; per-instance price is authoritative on preview/execute.
 */
export function ShopInstancePicker({
  open,
  item,
  selectedInstanceId,
  onSelect,
  onRemove,
  onClose,
}: ShopInstancePickerProps) {
  const detailQuery = useVaultItemDetail(open && item ? item.sku : undefined)
  const detail = detailQuery.data
  const displayName = item
    ? itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
    : 'Shop item'
  const instances = detail?.instances ?? []

  return (
    <Modal
      open={open && item != null}
      onClose={onClose}
      title={`Choose instance — ${displayName}`}
      description="Pick a concrete house retail instance. Float, pattern and the exact per-instance price are confirmed by the server preview."
      size="lg"
      className="motion-reduce:animate-none"
      footer={
        <div className="flex w-full items-center justify-between gap-2">
          {selectedInstanceId ? (
            <Button
              variant="secondary"
              size="sm"
              onClick={() => {
                onRemove()
                onClose()
              }}
            >
              Remove from trade
            </Button>
          ) : (
            <span className="text-micro text-text3">Select one instance to add to the trade.</span>
          )}
          <Button variant="ghost" size="sm" onClick={onClose}>
            Close
          </Button>
        </div>
      }
    >
      <div className="space-y-2.5" data-testid="shop-instance-picker">
        {detailQuery.isLoading && !detail ? (
          <SkeletonRows rows={4} label="Loading shop instances" />
        ) : detailQuery.isError && !detail ? (
          <InlineError
            error={detailQuery.error}
            onRetry={() => void detailQuery.refetch()}
          />
        ) : instances.length === 0 ? (
          <EmptyState
            title="No instances available"
            description="No available house retail instances are in stock for this SKU right now. Check back later or pick a different shop item."
            className="py-8"
          />
        ) : (
          <div className="space-y-2">
            {instances.map((instance) => {
              const selected = instance.id === selectedInstanceId
              const variant = [
                wearLabel(instance.wear),
                instance.edition && instance.edition !== 'normal' ? instance.edition : null,
              ]
                .filter(Boolean)
                .join(' · ')
              const cert = instance.provenance.certificate
              const floats = floatView({
                floatless: instance.floatless,
                float_micro: instance.float_micro,
                float_percentile_bps: instance.float_percentile_bps,
                float_tier: instance.float_tier,
                float_badges: instance.float_badges,
              })
              return (
                <article
                  key={instance.id}
                  data-testid="shop-instance-row"
                  data-instance-id={instance.id}
                  className={cn(
                    'flex flex-col gap-3 rounded-card border bg-bg/35 p-3 sm:flex-row sm:items-center',
                    selected ? 'border-purple/60' : 'border-line',
                  )}
                >
                  <div
                    className="relative flex h-20 w-full shrink-0 items-center justify-center overflow-hidden rounded-inner border border-line sm:w-28"
                    style={{
                      background: `radial-gradient(100% 100% at 50% 0%, ${item?.rarity_color ?? detail?.rarity_color ?? 'rgb(139 139 139)'}26, var(--color-hero-to) 72%)`,
                    }}
                  >
                    <ItemImage
                      image={detail?.image ?? item?.image ?? ''}
                      alt={displayName}
                      className="size-full p-1.5"
                      glowColor={item?.rarity_color}
                    />
                    {floats.float_micro != null && (
                      <span className="num absolute bottom-1 left-1 rounded border border-line bg-black/65 px-1 text-micro text-text2">
                        {formatFloatMicro(floats.float_micro)}
                      </span>
                    )}
                  </div>

                  <div className="min-w-0 flex-1 space-y-1.5">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="text-xs font-semibold text-text">
                        {variant || detail?.base_name || displayName}
                      </span>
                      {instance.pattern_label && (
                        <Badge tone={instance.pattern_tier ? 'lavender' : 'neutral'}>
                          <Sparkles className="size-2.5" aria-hidden /> {instance.pattern_label}
                        </Badge>
                      )}
                      {instance.promo_id && <Badge tone="lavender">Promo price</Badge>}
                      {instance.provenance.eligible && (
                        <Badge tone="info">
                          <ShieldCheck className="size-2.5" aria-hidden /> Pedigree
                        </Badge>
                      )}
                      {cert && <Badge tone="profit">Certified</Badge>}
                      {selected && <Badge tone="profit">Selected</Badge>}
                    </div>
                    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-micro text-text3">
                      {floats.float_micro != null && (
                        <span className="num">
                          Float{' '}
                          <span className="text-text2">{formatFloatMicro(floats.float_micro)}</span>
                        </span>
                      )}
                      <span>
                        Wear <span className="text-text2">{wearLabel(instance.wear) ?? '—'}</span>
                      </span>
                      <span>
                        Pattern seed{' '}
                        <span className="num text-text2">{instance.pattern_seed ?? '—'}</span>
                      </span>
                    </div>
                    <FloatBadges
                      badges={floats.float_badges}
                      tier={floats.float_tier}
                      testId="shop-instance-float-badges"
                    />
                  </div>

                  <div className="flex shrink-0 flex-col items-end gap-1.5">
                    <p className="num text-base font-bold text-white" data-testid="shop-instance-price">
                      {formatUsd(instance.sale_cents)}
                    </p>
                    <p className="num text-micro text-text3">
                      Ref {formatUsd(item?.reference_price_cents ?? detail?.reference_price_cents ?? 0)}
                    </p>
                    <Button
                      variant={selected ? 'secondary' : 'primary'}
                      size="sm"
                      disabled={selected}
                      onClick={() => {
                        if (item) {
                          onSelect(item, instance)
                          onClose()
                        }
                      }}
                      aria-label={
                        selected
                          ? `Selected ${displayName} instance ${shortRef(instance.id)}`
                          : `Select ${displayName} instance ${shortRef(instance.id)}`
                      }
                    >
                      {selected ? 'Selected' : 'Select instance'}
                    </Button>
                  </div>
                </article>
              )
            })}
          </div>
        )}

        {detailQuery.isError && detail && (
          <InlineError error={detailQuery.error} onRetry={() => void detailQuery.refetch()} />
        )}
      </div>
    </Modal>
  )
}
