import type { VaultItemDetail } from '../../api/types'
import { editionLabel } from '../../lib/catalogFacets'
import { wearText } from '../../lib/enumLabels'
import {
  formatFloatMicro,
  humanizeKey,
} from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  NON_TRADABLE_REASON,
  NOT_TRADABLE_LABEL,
} from '../../lib/tradability'
import { Badge, RarityPill } from '../ui/Badge'
import { FloatBadges } from '../ui/FloatBadges'
import { WatchlistButton } from '../market/WatchlistButton'
import { IntakeStateBadge } from './IntakeParts'
import type { VaultDetailHeroView } from './vaultDetailHeroModel'

interface VaultDetailHeroHeaderProps {
  detail: VaultItemDetail
  displayName: string
  variantLine: string
  tradable: boolean
  floats: VaultDetailHeroView['floats']
  watched: boolean
  watchPending: boolean
  onToggleWatch: (sku: string, next: boolean) => void
}

export function VaultDetailHeroHeader({
  detail,
  displayName,
  variantLine,
  tradable,
  floats,
  watched,
  watchPending,
  onToggleWatch,
}: VaultDetailHeroHeaderProps) {
  return (
    <>
      <div className="flex flex-wrap items-center gap-2">
        <RarityPill label={detail.rarity_name} color={detail.rarity_color} />
        <Badge tone="neutral">{detail.category_name}</Badge>
        {detail.collection_name && <Badge tone="outline">{detail.collection_name}</Badge>}
        {tradable && (
          <>
            <IntakeStateBadge state={detail.intake_state} scope="SKU" />
            <IntakeStateBadge state={detail.category_state} scope="Category" />
          </>
        )}
        {!tradable && (
          <Badge tone="neutral" title={NON_TRADABLE_REASON}>
            {NOT_TRADABLE_LABEL}
          </Badge>
        )}
        <Badge
          tone={
            detail.demand_label === 'heating'
              ? 'profit'
              : detail.demand_label === 'cooling'
                ? 'loss'
                : 'info'
          }
        >
          Demand {humanizeKey(detail.demand_label)}
        </Badge>
        {tradable && detail.quote.buyback_suspended && <Badge tone="loss">Buyback suspended</Badge>}
      </div>

      <div className="mt-2 flex items-start justify-between gap-3">
        <div className="min-w-0">
          <h1
            className="text-[22px] leading-tight font-bold tracking-tight text-white md:text-[28px]"
            title={displayName}
          >
            {displayName}
          </h1>
          {variantLine && <p className="mt-1 text-xs text-text2">{variantLine}</p>}
          <div className="mt-2 flex flex-wrap items-center gap-1.5 text-micro text-text3">
            {(detail.preview_wear ?? detail.wear) && (
              <span className="rounded-md border border-line bg-canvas/60 px-1.5 py-0.5">
                Wear <span className="text-text2">{wearText(detail.preview_wear ?? detail.wear) ?? '—'}</span>
              </span>
            )}
            {floats.float_micro != null && (
              <span className="num rounded-md border border-line bg-canvas/60 px-1.5 py-0.5">
                Float <span className="text-text2">{formatFloatMicro(floats.float_micro)}</span>
              </span>
            )}
            <FloatBadges
              badges={floats.float_badges}
              tier={floats.float_tier}
              testId="vault-detail-float-badges"
            />
            {(detail.preview_edition ?? detail.edition) && (
              <span className="rounded-md border border-line bg-canvas/60 px-1.5 py-0.5">
                Edition{' '}
                <span className="text-text2">
                  {editionLabel(detail.preview_edition ?? detail.edition) ??
                    (detail.preview_edition ?? detail.edition)}
                </span>
              </span>
            )}
            {(detail.preview_stickers?.length ?? 0) > 0 && (
              <span className="inline-flex items-center gap-1 rounded-md border border-line bg-canvas/60 px-1.5 py-0.5">
                {(detail.preview_stickers ?? []).slice(0, 5).map((sticker) => (
                  <span
                    key={`${sticker.slot}:${sticker.sticker_sku}`}
                    title={itemDisplayName({ name: sticker.name, sku: sticker.sticker_sku })}
                  >
                    {sticker.image ? (
                      <img
                        src={`/images/${encodeURIComponent(sticker.image)}`}
                        alt=""
                        loading="lazy"
                        className="size-4 object-contain"
                      />
                    ) : (
                      <span className="text-micro">S</span>
                    )}
                  </span>
                ))}
              </span>
            )}
          </div>
        </div>
        <WatchlistButton
          sku={detail.sku}
          displayName={displayName}
          watched={watched}
          pending={watchPending}
          onToggle={onToggleWatch}
          withLabel
          size="md"
        />
      </div>
    </>
  )
}
