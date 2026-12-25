import { useMemo } from 'react'
import { Link } from 'react-router-dom'
import { ArrowDownLeft, ArrowUpRight, Mail, MessageSquare, Shield } from 'lucide-react'

import type {
  ContactDetail,
  ContactMessage,
  ExchangeOffer,
  InventoryItem,
} from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { shortRef } from '../../lib/actorLabels'
import { cn } from '../../lib/cn'
import { formatUsd, formatWorldTime, pluralize } from '../../lib/format'
import { offerStatusMeta, partnerKindLabel } from '../../lib/exchange'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { buttonClasses } from '../ui/buttonClasses'
import { InlineError } from '../ui/States'
import { OfferLinesGrid, type OfferItemLookups } from '../exchange/OfferCard'

export function ContactInboxTab({
  contact,
  messages,
  readError,
  openContactOffers,
  contactOffers,
  offersLoading,
  markReadPendingId,
  onMarkRead,
  onClose,
}: {
  contact: ContactDetail
  messages: ContactMessage[]
  readError: unknown
  openContactOffers: ExchangeOffer[]
  contactOffers: ExchangeOffer[]
  offersLoading: boolean
  markReadPendingId: number | undefined
  onMarkRead: (message: ContactMessage) => void
  onClose: () => void
}) {
  const inventoryQuery = useInventoryList({ group_by: 'none' })
  const offerSkus = useMemo(() => {
    const skus = new Set<string>()
    for (const offer of openContactOffers) {
      for (const line of [...offer.profile_gives_stacks, ...offer.profile_receives_stacks]) {
        if (line.sku) {
          skus.add(line.sku)
        }
      }
    }
    return [...skus]
  }, [openContactOffers])
  const skuLookup = useSkuLookup(offerSkus)
  const lookups = useMemo<OfferItemLookups>(() => {
    const inventoryById = new Map<string, InventoryItem>()
    const inventoryBySku = new Map<string, InventoryItem>()
    for (const item of inventoryQuery.data?.items ?? []) {
      const id = item.instance_id ?? item.id
      if (id) {
        inventoryById.set(id, item)
      }
      if (item.sku && !inventoryBySku.has(item.sku)) {
        inventoryBySku.set(item.sku, item)
      }
    }
    return { inventoryById, inventoryBySku, skuLookup }
  }, [inventoryQuery.data?.items, skuLookup])

  return (
    <div className="space-y-4">
      <section className="space-y-2">
        <h3 className="micro-label flex items-center gap-1.5 text-text3">
          <MessageSquare className="size-3.5" aria-hidden /> Messages from {contact.name}
        </h3>
        {readError != null && <InlineError error={readError} />}
        {messages.length === 0 ? (
          <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-body-lg text-text3">
            No messages from {contact.name} yet. Milestones, offers and quest updates arrive here.
          </p>
        ) : (
          <ul className="space-y-2">
            {messages.map((message) => (
              <li
                key={message.id}
                className={cn(
                  'rounded-card border p-3',
                  message.read ? 'border-line bg-bg/40' : 'border-lavender-dim/30 bg-lavender-dim/5',
                )}
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div>
                    <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-text">
                      {!message.read && <span className="size-1.5 rounded-full bg-lavender-dim" aria-hidden />}
                      {message.subject}
                    </p>
                    <p className="mt-0.5 text-micro text-text3">
                      {formatWorldTime(message.world_time_ms)} · message #{message.id}
                    </p>
                  </div>
                  {!message.read && (
                    <Button
                      variant="secondary"
                      size="xs"
                      leftIcon={<Mail className="size-3" />}
                      loading={markReadPendingId === message.id}
                      onClick={() => onMarkRead(message)}
                    >
                      Mark read
                    </Button>
                  )}
                </div>
                <p className="mt-2 text-body-lg leading-relaxed whitespace-pre-line text-text2">
                  {message.body}
                </p>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="space-y-2">
        <div className="flex items-center justify-between gap-2">
          <h3 className="micro-label flex items-center gap-1.5 text-text3">
            <Shield className="size-3.5" aria-hidden /> Exchange offers with this contact
          </h3>
          <Link
            to="/exchange?tab=offers"
            onClick={onClose}
            className={buttonClasses('secondary', 'xs')}
          >
            Open inbox
          </Link>
        </div>
        {offersLoading ? (
          <p className="text-body-lg text-text3">Loading offers…</p>
        ) : openContactOffers.length === 0 ? (
          <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-body-lg text-text3">
            No open Exchange offers with {contact.name} right now.
            {contactOffers.length > 0
              ? ` ${pluralize(contactOffers.length, 'closed offer')} ${contactOffers.length === 1 ? 'remains' : 'remain'} in your history.`
              : ' Build one in the Exchange trade builder.'}
          </p>
        ) : (
          <ul className="grid gap-2 lg:grid-cols-2">
            {openContactOffers.map((offer) => {
              const status = offerStatusMeta(offer.status)
              return (
                <li
                  key={offer.id}
                  className="space-y-2 rounded-card border border-line bg-surface/65 p-3"
                  data-testid="contact-offer-card"
                >
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="min-w-0">
                      <p className="flex flex-wrap items-center gap-1.5 text-xs font-semibold text-text">
                        <span className="num" title={offer.id}>
                          Offer {shortRef(offer.id)}
                        </span>
                        <Badge tone={status.tone}>{status.label}</Badge>
                        <Badge tone="outline">{partnerKindLabel('contact')}</Badge>
                      </p>
                      <p className="text-body-lg text-text3">Expires {formatWorldTime(offer.expires_at_ms)}</p>
                    </div>
                    <Badge tone="lavender">
                      {offer.counter_profile_topup_cents != null && offer.status === 'countered'
                        ? `Counter asks +${formatUsd(offer.counter_profile_topup_cents)}`
                        : 'Open in inbox'}
                    </Badge>
                  </div>
                  <div className="grid gap-2 sm:grid-cols-2">
                    <div className="rounded-card border border-line bg-bg/50 p-2">
                      <p className="mb-1.5 flex items-center justify-between gap-2 text-micro text-text3">
                        <span className="micro-label flex items-center gap-1">
                          <ArrowUpRight className="size-3 text-loss" aria-hidden /> You give
                        </span>
                        <span className="num text-body-lg text-text2">
                          {formatUsd(offer.profile_gives_value_cents)}
                        </span>
                      </p>
                      <OfferLinesGrid
                        instances={offer.profile_gives_instances}
                        stacks={offer.profile_gives_stacks}
                        lookups={lookups}
                        emptyLabel="No items"
                      />
                    </div>
                    <div className="rounded-card border border-line bg-bg/50 p-2">
                      <p className="mb-1.5 flex items-center justify-between gap-2 text-micro text-text3">
                        <span className="micro-label flex items-center gap-1">
                          <ArrowDownLeft className="size-3 text-profit" aria-hidden /> You receive
                        </span>
                        <span className="num text-body-lg text-text2">
                          {formatUsd(offer.partner_gives_value_cents)}
                        </span>
                      </p>
                      <OfferLinesGrid
                        instances={offer.profile_receives_instances}
                        stacks={offer.profile_receives_stacks}
                        lookups={lookups}
                        emptyLabel="No items"
                      />
                    </div>
                  </div>
                </li>
              )
            })}
          </ul>
        )}
      </section>
    </div>
  )
}
