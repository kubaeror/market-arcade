import { useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { CheckCircle2, Gift, Lock, RefreshCw, Sparkles, Ticket } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { armoryApi } from '../../api/endpoints'
import type { ArmoryOfferView, ArmoryRedeemResult, MarketItemSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { armoryOfferLimitLabel } from '../../lib/armory'
import { formatQty, formatUsd, formatWorldTime, humanizeKey, pluralize } from '../../lib/format'
import { instanceDisplayName, itemDisplayName, stackDisplayName } from '../../lib/skuDisplay'
import { invalidateArmory } from '../../lib/invalidation'
import { Badge, RarityPill } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Card } from '../ui/Card'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { ItemFrame } from '../ui/ItemFrame'
import { Modal } from '../ui/Modal'
import { EmptyState, InlineError } from '../ui/States'
import { SectionHeading } from '../ui/SectionHeading'
import { useToast } from '../ui/ToastContext'

export function ArmoryOffersGrid({
  offers,
  credits,
  lookup,
  refreshing = false,
  onRefresh,
  previewLeadDays,
}: {
  offers: ArmoryOfferView[]
  credits: number
  lookup: Map<string, MarketItemSummary>
  refreshing?: boolean
  onRefresh?: () => void
  previewLeadDays: number
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const [target, setTarget] = useState<ArmoryOfferView | null>(null)
  const [result, setResult] = useState<ArmoryRedeemResult | null>(null)
  const [actionError, setActionError] = useState<unknown>(null)

  const mutation = useMutation({
    mutationFn: async (offer: ArmoryOfferView) => armoryApi.redeem(offer.id),
    onSuccess: (redeemed) => {
      invalidateArmory(queryClient)
      setTarget(null)
      setActionError(null)
      setResult(redeemed)
      const offerName = offers.find((offer) => offer.id === redeemed.redemption.offer_id)?.name ?? redeemed.offer.name
      toast.success(
        `Redeemed ${redeemed.redemption.qty}× ${offerName} for ${redeemed.redemption.cost_credits} credits · ${formatQty(redeemed.credits_after)} credits left.`,
        'Armory redemption complete',
      )
    },
    onError: (error) => {
      setActionError(error)
      toast.error(errorMessage(error), 'Redemption failed')
    },
  })

  return (
    <section className="space-y-3" data-testid="armory-offers">
      <SectionHeading
        title="Rotation offers"
        icon={<Gift className="size-4" aria-hidden />}
        count={offers.length}
        subtitle={
          previewLeadDays > 0
            ? `Hana Sato’s EV scanner is active (preview lead ${previewLeadDays}d). Estimated FVM is shown per offer.`
            : 'Redeem Armory Credits for themed items. Estimated FVM is shown per offer; minted items lock on Market (available on Vault/Trade immediately).'
        }
        action={
          <div className="flex items-center gap-2">
            <Badge tone="info" className="gap-1">
              <Ticket className="size-3" aria-hidden /> {formatQty(credits)} credits available
            </Badge>
            {onRefresh && (
              <Button
                variant="ghost"
                size="sm"
                leftIcon={<RefreshCw className="size-3.5" />}
                onClick={onRefresh}
                loading={refreshing}
                aria-label="Refresh Armory offers"
              />
            )}
          </div>
        }
        className="flex-wrap"
      />

      {offers.length === 0 ? (
        <EmptyState
          icon={<Gift className="size-5" />}
          title="No Armory offers in this rotation"
          description="No Armory offers are loaded for this rotation."
        />
      ) : (
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3 2xl:grid-cols-4">
          {offers.map((offer) => {
            const detail = lookup.get(offer.sku)
            const rarityColor = detail?.rarity_color ?? '#8b8b8b'
            const name = detail?.name ?? offer.name
            const valuePerCredit =
              offer.cost_credits > 0 ? Math.round(offer.estimated_fvm_cents / offer.cost_credits) : null
            const limitReached = offer.remaining_limit < offer.qty
            const shortfall = offer.cost_credits - credits
            return (
              <Card
                key={offer.id}
                className={cn(
                  'group relative flex flex-col overflow-hidden p-2.5 transition-all duration-200',
                  offer.can_redeem ? 'hover:-translate-y-0.5 hover:border-lavender/35 hover:shadow-pop' : 'opacity-90',
                )}
                data-testid="armory-offer-card"
                data-offer={offer.id}
              >
                <ItemFrame
                  image={detail?.image}
                  alt={name}
                  color={rarityColor}
                  className="aspect-[4/3] rounded-inner"
                  imageClassName="p-3"
                >
                  <span className="absolute top-2 left-2">
                    <Badge tone="lavender" className="gap-1 px-2 py-0.5 text-micro">
                      <Sparkles className="size-3" aria-hidden /> {offer.theme}
                    </Badge>
                  </span>
                  <span className="num absolute top-2 right-2 rounded-inner border border-lavender/45 bg-black/75 px-2 py-0.5 text-micro font-bold text-lavender">
                    {offer.cost_credits} cr
                  </span>
                  {offer.qty > 1 && (
                    <span className="num absolute right-2 bottom-2 rounded-chip border border-line-strong bg-black/75 px-1.5 py-0.5 text-micro font-bold text-text">
                      ×{formatQty(offer.qty)}
                    </span>
                  )}
                  {offer.stackable && (
                    <span className="absolute bottom-2 left-2 rounded-chip border border-line-strong bg-black/70 px-1.5 py-0.5 text-micro text-text2">
                      Stackable
                    </span>
                  )}
                </ItemFrame>

                <div className="mt-2.5 flex flex-1 flex-col gap-2 px-0.5">
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <h3 className="line-clamp-2 font-display text-body-lg leading-snug font-semibold text-text">
                        {name}
                      </h3>
                      <p className="mt-0.5 truncate text-micro text-text3">
                        {itemDisplayName({ name: detail?.base_name, sku: offer.base_id })} · {humanizeKey(offer.category)}
                      </p>
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-1">
                    {detail ? (
                      <RarityPill label={detail.rarity_name} color={rarityColor} className="px-1.5 py-0 text-micro" />
                    ) : (
                      <Badge tone="outline" className="px-1.5 py-0 text-micro">
                        {humanizeKey(offer.rarity)}
                      </Badge>
                    )}
                    <Badge tone="info" className="px-1.5 py-0 text-micro">
                      EV est. {formatUsd(offer.estimated_fvm_cents)}
                    </Badge>
                    {valuePerCredit != null && (
                      <Badge tone="outline" className="px-1.5 py-0 text-micro">
                        {formatUsd(valuePerCredit)}/credit
                      </Badge>
                    )}
                  </div>

                  <div className="mt-auto space-y-2 border-t border-line pt-2">
                    <div className="flex items-center justify-between gap-2 text-micro text-text3">
                      <span>{armoryOfferLimitLabel(offer)}</span>
                      {offer.redeemed > 0 && (
                        <Badge tone="profit" className="px-1.5 py-0 text-micro">
                          {offer.redeemed} redeemed
                        </Badge>
                      )}
                    </div>
                    <p className="text-micro text-text2">
                      {offer.value_limit_reached
                        ? `Estimated value exceeds the current redemption cap (${formatUsd(offer.estimated_fvm_cents)}).`
                        : limitReached
                          ? `Redemption limit reached (${formatQty(offer.profile_limit)} total).`
                          : offer.affordable
                            ? `${pluralize(offer.remaining_limit, 'unit')} still redeemable this rotation.`
                            : `Need ${formatQty(shortfall)} more credit${shortfall === 1 ? '' : 's'}.`}
                    </p>
                    <Button
                      fullWidth
                      size="sm"
                      variant={offer.can_redeem ? 'primary' : 'secondary'}
                      disabled={!offer.can_redeem || mutation.isPending}
                      leftIcon={offer.affordable ? <Ticket className="size-3.5" /> : <Lock className="size-3.5" />}
                      onClick={() => {
                        setActionError(null)
                        setTarget(offer)
                      }}
                    >
                      {offer.can_redeem
                        ? `Redeem · ${offer.cost_credits} credits`
                        : offer.value_limit_reached
                          ? 'Value cap reached'
                          : offer.affordable
                            ? 'Limit reached'
                            : 'Not enough credits'}
                    </Button>
                  </div>
                </div>
              </Card>
            )
          })}
        </div>
      )}

      <ConfirmDialog
        open={target != null}
        onClose={() => {
          if (!mutation.isPending) {
            setTarget(null)
            setActionError(null)
          }
        }}
        title={target ? `Redeem ${itemDisplayName({ name: target.name, sku: target.sku })}?` : 'Redeem offer'}
        description="Credits are spent immediately and are non-refundable. The reward is minted with a Market lock (available on Vault/Trade immediately) and adds supply pressure to the live market."
        confirmLabel={target ? `Redeem · ${target.cost_credits} credits` : 'Redeem'}
        variant="primary"
        loading={mutation.isPending}
        onConfirm={() => {
          if (target) {
            setActionError(null)
            mutation.mutate(target)
          }
        }}
      >
        {target && (
          <div className="space-y-2 text-xs">
            <div className="flex justify-between">
              <span className="text-text3">Item</span>
              <span className="text-right font-semibold text-text">
                {itemDisplayName({ name: lookup.get(target.sku)?.name ?? target.name, sku: target.sku })} ×{formatQty(target.qty)}
              </span>
            </div>
            <div className="flex justify-between">
              <span className="text-text3">Rotation</span>
              <span className="text-text">
                #{target.rotation_index} · {target.theme}
              </span>
            </div>
            <div className="flex justify-between">
              <span className="text-text3">Credit cost</span>
              <span className="num font-semibold text-lavender">{formatQty(target.cost_credits)} credits</span>
            </div>
            <div className="flex justify-between">
              <span className="text-text3">Credits after</span>
              <span className="num text-text">{formatQty(Math.max(0, credits - target.cost_credits))}</span>
            </div>
            <div className="flex justify-between">
              <span className="text-text3">Estimated FVM</span>
              <span className="num text-text">{formatUsd(target.estimated_fvm_cents)}</span>
            </div>
            <div className="flex justify-between">
              <span className="text-text3">Remaining limit</span>
              <span className="num text-text2">{formatQty(target.remaining_limit)}</span>
            </div>
            <p className="rounded-control border border-line bg-bg/50 px-3 py-2 text-micro leading-relaxed text-text3">
              Minted items enter inventory with cost basis equal to FVM at receipt and a 6-game-hour Market
              lock (scaled by active trade-lock modifiers; available on Vault/Trade immediately). Supply and
              attention signals affect market pricing on later ticks.
            </p>
            {actionError != null && <InlineError error={actionError} />}
          </div>
        )}
      </ConfirmDialog>

      <Modal
        open={result != null}
        onClose={() => setResult(null)}
        title="Armory redemption complete"
        description="The reward was minted to your inventory with a Market lock (available on Vault/Trade immediately)."
        size="sm"
        footer={
          <Button variant="primary" onClick={() => setResult(null)}>
            Done
          </Button>
        }
      >
        {result && (
          <div className="space-y-3 text-xs">
            <div className="flex items-start gap-2.5 rounded-panel border border-profit/30 bg-profit/8 p-3">
              <CheckCircle2 className="mt-0.5 size-4 shrink-0 text-profit" aria-hidden />
              <div>
                <p className="font-display text-sm font-semibold text-text">
                  {itemDisplayName({ name: result.offer.name, sku: result.offer.sku })} ×{formatQty(result.redemption.qty)}
                </p>
                <p className="mt-0.5 text-micro text-text2">
                  Cost {formatQty(result.redemption.cost_credits)} credits · {formatQty(result.credits_after)} credits
                  left
                </p>
              </div>
            </div>
            <div className="space-y-1.5">
              <div className="flex justify-between">
                <span className="text-text3">Redemption</span>
                <span className="num text-text2">{result.redemption.id}</span>
              </div>
              <div className="flex justify-between">
                <span className="text-text3">Minted cost basis</span>
                <span className="num text-text">{formatUsd(result.cost_basis_cents)}</span>
              </div>
              <div className="flex justify-between">
                <span className="text-text3">Market unlock at</span>
                <span className="text-text">{formatWorldTime(result.redemption.unlock_at_ms)}</span>
              </div>
              {result.redemption.instance_id && (
                <div className="flex justify-between">
                  <span className="text-text3">Instance</span>
                  <span className="num text-text2" title={`Instance ID: ${result.redemption.instance_id}`}>
                    {instanceDisplayName(result.redemption.instance_id)}
                  </span>
                </div>
              )}
              {result.redemption.stack_id && (
                <div className="flex justify-between">
                  <span className="text-text3">Stack</span>
                  <span className="num text-text2" title={`Stack ID: ${result.redemption.stack_id}`}>
                    {stackDisplayName(result.redemption.stack_id)}
                  </span>
                </div>
              )}
            </div>
            <p className="text-micro text-text3">
              Find the reward in Inventory. It is locked on Market until the unlock time (usable on Vault/Trade immediately); redemption
              history is recorded in Armory history.
            </p>
          </div>
        )}
      </Modal>
    </section>
  )
}
