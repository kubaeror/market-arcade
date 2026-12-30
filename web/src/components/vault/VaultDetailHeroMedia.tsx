import { ShieldCheck } from 'lucide-react'

import type { PromoView, VaultItemDetail } from '../../api/types'
import { formatDiscountBps } from '../../lib/format'
import { Badge, RarityPill } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'
import { RarityBar } from '../ui/RarityBar'

interface VaultDetailHeroMediaProps {
  detail: VaultItemDetail
  displayName: string
  activePromo: PromoView | null
  promoHasUnits: boolean
  discount: number
}

export function VaultDetailHeroMedia({
  detail,
  displayName,
  activePromo,
  promoHasUnits,
  discount,
}: VaultDetailHeroMediaProps) {
  return (
    <div
      className="relative flex aspect-square items-center justify-center overflow-hidden rounded-card border border-line"
      style={{
        background: `radial-gradient(90% 90% at 50% 35%, ${detail.rarity_color}26 0%, var(--color-canvas) 72%)`,
      }}
    >
      <ItemImage
        image={detail.image}
        alt={displayName}
        className="size-full p-6"
        glowColor={detail.rarity_color}
        eager
      />
      {activePromo && promoHasUnits && (
        <span className="num absolute top-3 left-3 inline-flex items-center gap-1 rounded-md bg-lavender px-2 py-1 text-xs font-extrabold text-on-accent shadow-sm">
          PROMO {formatDiscountBps(activePromo.discount_bps)}
        </span>
      )}
      {!activePromo && discount > 0 && (
        <span className="num absolute top-3 left-3 rounded-md bg-mint px-2 py-1 text-xs font-extrabold text-on-mint shadow-sm">
          {formatDiscountBps(discount)} vs Steam
        </span>
      )}
      <div className="absolute inset-x-3 bottom-3 flex items-end justify-between gap-2">
        <RarityPill label={detail.rarity_name} color={detail.rarity_color} />
        {detail.provenance_eligible && (
          <Badge tone="lavender">
            <ShieldCheck className="size-3" aria-hidden /> Pedigree eligible
          </Badge>
        )}
      </div>
      <RarityBar color={detail.rarity_color} className="absolute inset-x-0 bottom-0" />
    </div>
  )
}
