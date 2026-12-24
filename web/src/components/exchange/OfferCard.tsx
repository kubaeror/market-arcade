import { ArrowDownLeft, ArrowUpRight, Clock3, MessageSquare, ShieldCheck } from 'lucide-react'

import type { ExchangeOffer, PartnerInfo } from '../../api/types'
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
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Card } from '../ui/Card'
import { Tooltip } from '../ui/Tooltip'
import { PartnerAvatar } from './PartnerSelector'

export interface OfferCardProps {
  offer: ExchangeOffer
  profileId: string
  partner: PartnerInfo | undefined
  incoming: boolean
  worldTimeMs: number
  busy?: boolean
  inventoryNames?: Map<string, string>
  onAccept?: (offer: ExchangeOffer) => void
  onDecline?: (offer: ExchangeOffer) => void
  onCounter?: (offer: ExchangeOffer) => void
  onCancel?: (offer: ExchangeOffer) => void
}

function LineList({
  instances,
  stacks,
  inventoryNames,
  emptyLabel,
}: {
  instances: string[]
  stacks: Array<{ sku: string; qty: number }>
  inventoryNames: Map<string, string>
  emptyLabel: string
}) {
  if (instances.length === 0 && stacks.length === 0) {
    return <p className="text-body-lg text-text3">{emptyLabel}</p>
  }
  return (
    <ul className="space-y-1 text-body-lg">
      {instances.map((id) => {
        const knownName = inventoryNames.get(id)
        const label = knownName && !isRawItemId(knownName) ? knownName : instanceDisplayName(id)
        return (
          <li key={id} className="flex items-center justify-between gap-2">
            <span className="truncate text-text2" title={label}>
              {label}
            </span>
            <span className="num shrink-0 text-micro text-text3">×1</span>
          </li>
        )
      })}
      {stacks.map((line) => (
        <li key={line.sku} className="flex items-center justify-between gap-2">
          <span className="truncate text-text2" title={itemDisplayName({ name: inventoryNames.get(line.sku), sku: line.sku })}>
            {itemDisplayName({ name: inventoryNames.get(line.sku), sku: line.sku })}
          </span>
          <span className="num shrink-0 text-micro text-text3">×{line.qty}</span>
        </li>
      ))}
    </ul>
  )
}

export function OfferCard({
  offer,
  profileId,
  partner,
  incoming,
  worldTimeMs,
  busy = false,
  inventoryNames,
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

  return (
    <Card className={cn('space-y-3', incoming && open && 'border-lavender-dim/25')} data-testid="offer-card">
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
              <Badge tone={incoming ? 'lavender-dim' : 'lavender'}>{incoming ? 'Incoming' : 'Outgoing'}</Badge>
              <Badge tone={status.tone}>{status.label}</Badge>
            </div>
            <p className="mt-0.5 text-micro text-text3">
              <span className="num" title={offer.id}>
                {shortRef(offer.id)}
              </span>{' '}
              · {partner ? partnerKindLabel(partner.kind) : 'Partner'} · {modelMeta.label}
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
        <div className="text-right">
          <p className="num text-sm font-semibold text-text">
            {formatUsd(giveValue)}
            <span className="mx-1 text-text3">→</span>
            {formatUsd(receiveValue)}
          </p>
          <p className="text-micro text-text3">Partner value: you give → you receive</p>
        </div>
      </header>

      <div className="grid gap-2 sm:grid-cols-2">
        <div className="rounded-card border border-line bg-bg/50 p-3">
          <div className="mb-2 flex items-center justify-between">
            <span className="micro-label flex items-center gap-1 text-text3">
              <ArrowUpRight className="size-3 text-loss" aria-hidden /> You give
            </span>
            <span className="num text-body-lg text-text2">{formatUsd(giveValue)}</span>
          </div>
          <LineList
            instances={giveInstances}
            stacks={giveStacks}
            inventoryNames={names}
            emptyLabel="No items — Vault top-up only"
          />
          {effectiveTopup > 0 && (
            <p className="num mt-2 text-body-lg text-lavender">+ {formatUsd(effectiveTopup)} Vault top-up</p>
          )}
        </div>
        <div className="rounded-card border border-line bg-bg/50 p-3">
          <div className="mb-2 flex items-center justify-between">
            <span className="micro-label flex items-center gap-1 text-text3">
              <ArrowDownLeft className="size-3 text-profit" aria-hidden /> You receive
            </span>
            <span className="num text-body-lg text-text2">{formatUsd(receiveValue)}</span>
          </div>
          <LineList
            instances={receiveInstances}
            stacks={receiveStacks}
            inventoryNames={names}
            emptyLabel="No items — partner top-up only"
          />
          {theirTopup > 0 && (
            <p className="num mt-2 text-body-lg text-lavender-dim">+ {formatUsd(theirTopup)} partner top-up</p>
          )}
        </div>
      </div>

      <div className="flex flex-wrap items-center justify-between gap-2 text-body-lg text-text3">
        <span>
          Commission {formatUsd(offer.commission_cents)} ·{' '}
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
