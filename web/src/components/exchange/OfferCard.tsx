import { ArrowDownLeft, ArrowUpRight, Clock3, MessageSquare, ShieldCheck } from 'lucide-react'

import type {
  ExchangeOffer,
  InventoryItem,
  MarketItemSummary,
  OfferInstanceSummary,
  PartnerInfo,
} from '../../api/types'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { shortRef } from '../../lib/actorLabels'
import { cn } from '../../lib/cn'
import {
  offerCanAccept,
  offerExpiryDuration,
  offerStatusMeta,
  partnerKindLabel,
  partnerModelMeta,
} from '../../lib/exchange'
import { formatRateBps, formatSignedUsd, formatUsd, pluralWord } from '../../lib/format'
import { instanceDisplayName, isRawItemId, itemDisplayName } from '../../lib/skuDisplay'
import { tradeVariantLine } from '../../lib/trade'
import { lockAriaLabel, lockShortLabel } from '../../lib/locks'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Card } from '../ui/Card'
import { ItemImage } from '../ui/ItemImage'
import { Tooltip } from '../ui/Tooltip'
import { PartnerAvatar } from './PartnerSelector'

export interface OfferItemLookups {
  inventoryById?: Map<string, InventoryItem>
  inventoryBySku?: Map<string, InventoryItem>
  skuLookup?: Map<string, MarketItemSummary>
}

export interface OfferItemTileProps {
  label: string
  qty: number
  image?: string | null
  rarityColor?: string | null
  rarityName?: string | null
  variant?: string | null
  lockLabel?: string | null
  lockTitle?: string | null
}

/** Compact CS.MONEY-style item tile shared by offer cards and contact inbox. */
export function OfferItemTile({
  label,
  qty,
  image,
  rarityColor,
  rarityName,
  variant,
  lockLabel,
  lockTitle,
}: OfferItemTileProps) {
  const glow = rarityColor ? `${rarityColor}2e` : 'rgb(129 126 143 / 0.14)'
  return (
    <article
      className="min-w-0 rounded-card border border-line bg-surface/70 p-1.5"
      data-testid="offer-item-tile"
    >
      <div
        className="relative flex aspect-[4/3] w-full items-center justify-center overflow-hidden rounded-inner border border-line/70"
        style={{
          background: `radial-gradient(90% 80% at 50% 35%, ${glow}, var(--color-canvas) 82%)`,
        }}
      >
        <ItemImage image={image ?? undefined} alt={label} className="size-full p-1" />
        <span className="num absolute right-1 bottom-1 rounded-chip border border-line bg-canvas/90 px-1 text-micro leading-4 font-semibold text-text">
          ×{qty}
        </span>
      </div>
      <p
        className="mt-1 line-clamp-2 min-h-[2.2em] text-micro leading-tight font-semibold text-text"
        title={label}
      >
        {label}
      </p>
      {(rarityName || variant) && (
        <p className="num mt-0.5 truncate text-micro text-text3">
          {[rarityName, variant].filter(Boolean).join(' · ')}
        </p>
      )}
      {lockLabel && (
        <p
          className="mt-0.5 truncate text-micro font-semibold text-warn"
          title={lockTitle ?? undefined}
          aria-label={lockTitle ?? lockLabel}
        >
          {lockLabel}
        </p>
      )}
    </article>
  )
}

export function OfferLinesGrid({
  instances,
  stacks,
  inventoryNames,
  lookups,
  instanceDetails,
  emptyLabel,
  worldTimeMs = 0,
}: {
  instances: string[]
  stacks: Array<{ sku: string; qty: number }>
  inventoryNames?: Map<string, string>
  lookups?: OfferItemLookups
  instanceDetails?: Map<string, OfferInstanceSummary>
  emptyLabel: string
  worldTimeMs?: number
}) {
  if (instances.length === 0 && stacks.length === 0) {
    return <p className="text-body-lg text-text3">{emptyLabel}</p>
  }
  const names = inventoryNames ?? new Map<string, string>()
  const tiles: OfferItemTileProps[] = []
  for (const id of instances) {
    const inventoryItem = lookups?.inventoryById?.get(id)
    const detail = instanceDetails?.get(id)
    const knownName = names.get(id)
    const label =
      inventoryItem != null
        ? itemDisplayName({
            name: inventoryItem.name,
            base_name: inventoryItem.base_name,
            sku: inventoryItem.sku,
          })
        : detail != null
          ? itemDisplayName({ display_name: detail.display_name, sku: detail.sku })
          : knownName && !isRawItemId(knownName)
            ? knownName
            : instanceDisplayName(id)
    const variantSource = inventoryItem ?? detail
    const variant = variantSource
      ? tradeVariantLine({
          kind: inventoryItem?.kind ?? 'instance',
          edition: variantSource.edition,
          wear: variantSource.wear,
          float_micro: variantSource.float_micro,
          qty: 1,
        })
      : null
    tiles.push({
      label,
      qty: 1,
      image: inventoryItem?.image ?? detail?.image,
      rarityColor: inventoryItem?.rarity_color ?? detail?.rarity_color,
      rarityName: inventoryItem?.rarity_name ?? detail?.rarity_name,
      variant: variant && !variant.startsWith('×') ? variant : null,
      lockLabel: inventoryItem ? lockShortLabel(inventoryItem, worldTimeMs) : null,
      lockTitle: inventoryItem ? lockAriaLabel(inventoryItem, worldTimeMs) : null,
    })
  }
  for (const line of stacks) {
    const inventoryItem = lookups?.inventoryBySku?.get(line.sku)
    const summary = lookups?.skuLookup?.get(line.sku)
    const label = itemDisplayName({
      name: summary?.name ?? inventoryItem?.name ?? names.get(line.sku),
      base_name: summary?.base_name ?? inventoryItem?.base_name,
      sku: line.sku,
    })
    tiles.push({
      label,
      qty: line.qty,
      image: summary?.image ?? inventoryItem?.image,
      rarityColor: summary?.rarity_color ?? inventoryItem?.rarity_color,
      rarityName: summary?.rarity_name ?? inventoryItem?.rarity_name,
      variant: null,
      lockLabel: inventoryItem ? lockShortLabel(inventoryItem, worldTimeMs) : null,
      lockTitle: inventoryItem ? lockAriaLabel(inventoryItem, worldTimeMs) : null,
    })
  }
  return (
    <div className="grid grid-cols-2 gap-1.5">
      {tiles.map((tile, index) => (
        <OfferItemTile
          key={`${tile.label}:${tile.qty}:${index}`}
          label={tile.label}
          qty={tile.qty}
          image={tile.image}
          rarityColor={tile.rarityColor}
          rarityName={tile.rarityName}
          variant={tile.variant}
          lockLabel={tile.lockLabel}
          lockTitle={tile.lockTitle}
        />
      ))}
    </div>
  )
}

export interface OfferCardProps {
  offer: ExchangeOffer
  profileId: string
  partner: PartnerInfo | undefined
  incoming: boolean
  worldTimeMs: number
  busy?: boolean
  inventoryNames?: Map<string, string>
  lookups?: OfferItemLookups
  onAccept?: (offer: ExchangeOffer) => void
  onDecline?: (offer: ExchangeOffer) => void
  onCounter?: (offer: ExchangeOffer) => void
  onCancel?: (offer: ExchangeOffer) => void
}

export function OfferCard({
  offer,
  profileId,
  partner,
  incoming,
  worldTimeMs,
  busy = false,
  inventoryNames,
  lookups,
  onAccept,
  onDecline,
  onCounter,
  onCancel,
}: OfferCardProps) {
  const status = offerStatusMeta(offer.status)
  const directory = useActorDirectory(profileId)
  const swapped = offer.partner_id === `profile_${profileId}` && offer.profile_id !== profileId
  const giveInstances = swapped ? offer.profile_receives_instances : offer.profile_gives_instances
  const giveStacks = swapped ? offer.profile_receives_stacks : offer.profile_gives_stacks
  const receiveInstances = swapped ? offer.profile_gives_instances : offer.profile_receives_instances
  const receiveStacks = swapped ? offer.profile_gives_stacks : offer.profile_receives_stacks
  const giveValue = swapped ? offer.partner_gives_value_cents : offer.profile_gives_value_cents
  const receiveValue = swapped ? offer.profile_gives_value_cents : offer.partner_gives_value_cents
  const myTopup = swapped ? offer.partner_topup_cents : offer.profile_topup_cents
  const theirTopup = swapped ? offer.profile_topup_cents : offer.partner_topup_cents
  const canAccept = offerCanAccept(offer, profileId)
  const canCounter =
    (offer.status === 'pending' || offer.status === 'countered') &&
    (canAccept || (offer.status === 'pending' && offer.initiator === 'profile' && offer.profile_id === profileId))
  const canDecline = (offer.status === 'pending' || offer.status === 'countered') && canAccept
  const canCancel =
    offer.status === 'pending' && offer.initiator === 'profile' && offer.profile_id === profileId
  const open = offer.status === 'pending' || offer.status === 'countered'
  const expired = open && offer.expires_at_ms <= worldTimeMs
  const partnerName =
    partner?.name ??
    directory.label(swapped ? offer.profile_id : offer.partner_id, 'Trader')
  const modelMeta = partnerModelMeta(offer.model)
  const effectiveTopup =
    offer.status === 'countered' && !swapped
      ? offer.counter_profile_topup_cents ?? offer.profile_topup_cents
      : myTopup
  const names = inventoryNames ?? new Map<string, string>()
  const instanceDetails = new Map(
    (offer.instance_details ?? []).map((detail) => [detail.instance_id, detail]),
  )

  return (
    <Card
      className={cn(
        'space-y-3 transition-colors',
        incoming && open && 'border-lavender-dim/30',
      )}
      data-testid="offer-card"
    >
      <header className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex min-w-0 items-start gap-2.5">
          <PartnerAvatar
            partner={
              partner ?? {
                id: offer.partner_id,
                actor_id: offer.partner_actor,
                kind: 'bot',
                model: offer.model,
                contact: null,
                profile_id: null,
                unlocked: true,
                name: partnerName,
                margin_bps: 0,
                counter_max_shortfall_bps: 0,
                vault_balance_cents: 0,
                inventory_positions: 0,
              }
            }
          />
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-1.5">
              <h3 className="font-display text-sm font-semibold text-text">{partnerName}</h3>
              <Badge tone={incoming ? 'info' : 'lavender'}>{incoming ? 'Incoming' : 'Outgoing'}</Badge>
              <Badge tone={status.tone}>{status.label}</Badge>
            </div>
            <p className="mt-0.5 text-micro text-text3">
              <span className="num" title={offer.id}>
                {shortRef(offer.id)}
              </span>{' '}
              · {partner ? partnerKindLabel(partner.kind) : partnerKindLabel(offer.model === 'profile' ? 'profile' : 'partner')}{' '}
              · {modelMeta.label}
            </p>
            <p className="mt-1 flex items-center gap-1 text-micro text-text3">
              <Clock3 className="size-3" aria-hidden />
              {open ? (
                expired ? (
                  <span className="text-warn">Expired — awaiting world tick cleanup</span>
                ) : (
                  <>
                    Expires in <span className="num text-text2">{offerExpiryDuration(offer.expires_at_ms, worldTimeMs)}</span>
                  </>
                )
              ) : (
                <span>Closed</span>
              )}
            </p>
          </div>
        </div>
        <div className="min-w-0 text-right">
          <p className="num text-sm font-semibold text-text">
            {formatUsd(giveValue)}
            <span className="mx-1 text-text3">→</span>
            {formatUsd(receiveValue)}
          </p>
          <p className="text-micro text-text3">Partner value: you give → you receive</p>
        </div>
      </header>

      <div className="grid gap-2 sm:grid-cols-2">
        <section className="rounded-card border border-line bg-bg/50 p-2.5" aria-label="You give">
          <div className="mb-2 flex items-center justify-between gap-2">
            <span className="micro-label flex items-center gap-1 text-text3">
              <ArrowUpRight className="size-3 text-loss" aria-hidden /> You give
            </span>
            <span className="num text-body-lg text-text2">{formatUsd(giveValue)}</span>
          </div>
          <OfferLinesGrid
            instances={giveInstances}
            stacks={giveStacks}
            inventoryNames={names}
            lookups={lookups}
            instanceDetails={instanceDetails}
            emptyLabel="No items — Vault top-up only"
            worldTimeMs={worldTimeMs}
          />
          {effectiveTopup > 0 && (
            <p className="num mt-2 text-body-lg text-lavender">+ {formatUsd(effectiveTopup)} Vault top-up</p>
          )}
        </section>
        <section className="rounded-card border border-line bg-bg/50 p-2.5" aria-label="You receive">
          <div className="mb-2 flex items-center justify-between gap-2">
            <span className="micro-label flex items-center gap-1 text-text3">
              <ArrowDownLeft className="size-3 text-profit" aria-hidden /> You receive
            </span>
            <span className="num text-body-lg text-text2">{formatUsd(receiveValue)}</span>
          </div>
          <OfferLinesGrid
            instances={receiveInstances}
            stacks={receiveStacks}
            inventoryNames={names}
            lookups={lookups}
            instanceDetails={instanceDetails}
            emptyLabel="No items — partner top-up only"
            worldTimeMs={worldTimeMs}
          />
          {theirTopup > 0 && (
            <p className="num mt-2 text-body-lg text-lavender-dim">+ {formatUsd(theirTopup)} partner top-up</p>
          )}
        </section>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 text-body-lg text-text3">
        <span>
          Exchange commission {formatUsd(offer.commission_cents)} ·{' '}
          <Tooltip content="Exchange commission is charged in Vault Balance on the received-side item gross.">
            <span className="cursor-help underline decoration-dotted">rate {formatRateBps(offer.commission_bps, 1)}</span>
          </Tooltip>
        </span>
        {offer.status === 'countered' && !swapped && offer.counter_profile_topup_cents != null && (
          <Badge tone="lavender">
            Counter asks for +{formatUsd(offer.counter_profile_topup_cents)} Vault top-up
          </Badge>
        )}
      </div>

      {offer.message && (
        <p className="flex items-start gap-2 rounded-control border border-line bg-bg/50 px-3 py-2 text-body-lg leading-relaxed text-text2">
          <MessageSquare className="mt-0.5 size-3.5 shrink-0 text-text3" aria-hidden />
          {offer.message}
        </p>
      )}
      {offer.decline_reason && (
        <p className="rounded-control border border-loss/25 bg-loss/6 px-3 py-2 text-body-lg text-loss">
          {offer.decline_reason}
        </p>
      )}
      {offer.settlement && (
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1 rounded-control border border-profit/25 bg-profit/6 px-3 py-2 text-body-lg">
          <span className="inline-flex items-center gap-1 text-profit">
            <ShieldCheck className="size-3.5" aria-hidden /> Settled
          </span>
          <span className="text-text2">
            Realized P&amp;L{' '}
            <span className={cn('num', offer.settlement.realized_pnl_cents >= 0 ? 'text-profit' : 'text-loss')}>
              {formatSignedUsd(offer.settlement.realized_pnl_cents)}
            </span>
          </span>
          <span className="text-text3">Received basis {formatUsd(offer.settlement.received_cost_basis_cents)}</span>
          {offer.settlement.profile_balance_delta_cents != null && (
            <span className="text-text2" data-testid="exchange-settlement-profile-delta">
              Your Vault{' '}
              <span className={cn('num', offer.settlement.profile_balance_delta_cents >= 0 ? 'text-profit' : 'text-loss')}>
                {formatSignedUsd(offer.settlement.profile_balance_delta_cents)}
              </span>
            </span>
          )}
          {offer.settlement.counterparty_label && offer.settlement.counterparty_balance_delta_cents != null && (
            <span className="text-text2" data-testid="exchange-settlement-counterparty">
              {offer.settlement.counterparty_label} Vault{' '}
              <span className={cn('num', offer.settlement.counterparty_balance_delta_cents >= 0 ? 'text-profit' : 'text-loss')}>
                {formatSignedUsd(offer.settlement.counterparty_balance_delta_cents)}
              </span>
            </span>
          )}
          <span className="num text-text3">{offer.settlement.tape_ids.length} public {pluralWord(offer.settlement.tape_ids.length, 'print')}</span>
        </div>
      )}

      {(canAccept || canCounter || canDecline || canCancel) && !expired && (
        <footer className="flex flex-wrap items-center justify-end gap-2 border-t border-line pt-3">
          {canCancel && (
            <Button variant="ghost" size="sm" disabled={busy} onClick={() => onCancel?.(offer)}>
              Cancel offer
            </Button>
          )}
          {canDecline && (
            <Button variant="danger" size="sm" disabled={busy} onClick={() => onDecline?.(offer)}>
              Decline
            </Button>
          )}
          {canCounter && (
            <Button variant="secondary" size="sm" disabled={busy} onClick={() => onCounter?.(offer)}>
              Counter
            </Button>
          )}
          {canAccept && (
            <Button variant="success" size="sm" disabled={busy} onClick={() => onAccept?.(offer)}>
              {offer.status === 'countered' ? 'Accept counter' : 'Accept offer'}
            </Button>
          )}
        </footer>
      )}
    </Card>
  )
}
