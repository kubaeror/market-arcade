import type { PromoView, VaultItemDetail } from '../../api/types'
import { VaultDetailHeroHeader } from './VaultDetailHeroHeader'
import { VaultDetailHeroMedia } from './VaultDetailHeroMedia'
import { VaultDetailHeroOwnership } from './VaultDetailHeroOwnership'
import { VaultDetailHeroPromo } from './VaultDetailHeroPromo'
import { VaultDetailHeroPurchase } from './VaultDetailHeroPurchase'
import { VaultDetailHeroStats } from './VaultDetailHeroStats'
import { VaultDetailVariants } from './VaultDetailVariants'
import { buildVaultDetailHeroView } from './vaultDetailHeroModel'

export function VaultDetailHero({
  detail,
  promo,
  promoProgress,
  discount,
  variantLine,
  worldTimeMs,
  watched,
  watchPending,
  onToggleWatch,
  orderable,
  effectiveQty,
  onQtyChange,
  onAddStackToCart,
  onBuyStackNow,
  ownedUnits,
  sellDisabledReason,
  onOpenSell,
  blocked,
  onNotifyWatch,
}: {
  detail: VaultItemDetail
  promo: PromoView | null
  promoProgress: number
  discount: number
  variantLine: string
  worldTimeMs: number
  watched: boolean
  watchPending: boolean
  onToggleWatch: (sku: string, next: boolean) => void
  orderable: number
  effectiveQty: number
  onQtyChange: (qty: number) => void
  onAddStackToCart: () => void
  onBuyStackNow: () => void
  ownedUnits: number
  sellDisabledReason: string | null
  onOpenSell: () => void
  blocked: boolean
  onNotifyWatch: () => void
}) {
  const {
    soldOut,
    displayName,
    tradable,
    activePromo,
    effectivePromoUnits,
    promoText,
    promoLabel,
    promoHasUnits,
    limited,
    bulkPurchasable,
    offerPricing,
    floats,
  } = buildVaultDetailHeroView({ detail, promo, blocked, orderable })
  return (
    <section
      className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card"
      style={{
        background: `radial-gradient(70% 110% at 8% 0%, ${detail.rarity_color}1c 0%, transparent 55%), var(--color-surface)`,
      }}
    >
      <div className="relative grid gap-4 p-4 md:grid-cols-[minmax(220px,300px)_minmax(0,1fr)] md:p-5">
        <VaultDetailHeroMedia
          detail={detail}
          displayName={displayName}
          activePromo={activePromo}
          promoHasUnits={promoHasUnits}
          discount={discount}
        />

        <div className="flex min-w-0 flex-col">
          <VaultDetailHeroHeader
            detail={detail}
            displayName={displayName}
            variantLine={variantLine}
            tradable={tradable}
            floats={floats}
            watched={watched}
            watchPending={watchPending}
            onToggleWatch={onToggleWatch}
          />

          <VaultDetailHeroStats
            detail={detail}
            soldOut={soldOut}
            offerPricing={offerPricing}
            discount={discount}
            tradable={tradable}
          />

          <VaultDetailHeroPromo
            detail={detail}
            activePromo={activePromo}
            effectivePromoUnits={effectivePromoUnits}
            promoText={promoText}
            promoLabel={promoLabel}
            promoHasUnits={promoHasUnits}
            promoProgress={promoProgress}
            worldTimeMs={worldTimeMs}
          />

          <VaultDetailHeroPurchase
            detail={detail}
            tradable={tradable}
            bulkPurchasable={bulkPurchasable}
            soldOut={soldOut}
            orderable={orderable}
            effectiveQty={effectiveQty}
            displayName={displayName}
            onQtyChange={onQtyChange}
            onAddStackToCart={onAddStackToCart}
            onBuyStackNow={onBuyStackNow}
          />

          <VaultDetailHeroOwnership
            detail={detail}
            ownedUnits={ownedUnits}
            sellDisabledReason={sellDisabledReason}
            onOpenSell={onOpenSell}
            blocked={blocked}
            tradable={tradable}
            watchPending={watchPending}
            watched={watched}
            onNotifyWatch={onNotifyWatch}
            limited={limited}
          />
        </div>
      </div>

      <VaultDetailVariants detail={detail} />
    </section>
  )
}
