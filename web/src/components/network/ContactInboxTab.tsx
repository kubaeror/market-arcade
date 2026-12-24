import { Link } from 'react-router-dom'
import { Mail, MessageSquare, Shield } from 'lucide-react'

import type { ContactDetail, ContactMessage, ExchangeOffer } from '../../api/types'
import { shortRef } from '../../lib/actorLabels'
import { cn } from '../../lib/cn'
import { formatUsd, formatWorldTime, pluralize } from '../../lib/format'
import { offerStatusMeta, partnerKindLabel } from '../../lib/exchange'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { buttonClasses } from '../ui/buttonClasses'
import { InlineError } from '../ui/States'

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
  return (
                  <div className="space-y-4">
                    <section className="space-y-2">
                      <h3 className="micro-label flex items-center gap-1.5 text-text3">
                        <MessageSquare className="size-3.5" aria-hidden /> Messages from {contact.name}
                      </h3>
                      {readError != null && <InlineError error={readError} />}
                      {messages.length === 0 ? (
                        <p className="rounded-xl border border-dashed border-line px-3 py-5 text-center text-[11px] text-text3">
                          No messages from {contact.name} yet. Milestones, offers and quest updates arrive here.
                        </p>
                      ) : (
                        <ul className="space-y-2">
                          {messages.map((message) => (
                            <li
                              key={message.id}
                              className={cn(
                                'rounded-xl border p-3',
                                message.read ? 'border-line bg-bg/40' : 'border-lavender-dim/30 bg-lavender-dim/5',
                              )}
                            >
                              <div className="flex flex-wrap items-start justify-between gap-2">
                                <div>
                                  <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-text">
                                    {!message.read && <span className="size-1.5 rounded-full bg-lavender-dim" aria-hidden />}
                                    {message.subject}
                                  </p>
                                  <p className="mt-0.5 text-[10px] text-text3">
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
                              <p className="mt-2 text-[11px] leading-relaxed whitespace-pre-line text-text2">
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
                        <p className="text-[11px] text-text3">Loading offers…</p>
                      ) : openContactOffers.length === 0 ? (
                        <p className="rounded-xl border border-dashed border-line px-3 py-5 text-center text-[11px] text-text3">
                          No open Exchange offers with {contact.name} right now.
                          {contactOffers.length > 0
                            ? ` ${pluralize(contactOffers.length, 'closed offer')} ${contactOffers.length === 1 ? 'remains' : 'remain'} in your history.`
                            : ' Build one in the Exchange trade builder.'}
                        </p>
                      ) : (
                        <ul className="space-y-2">
                          {openContactOffers.map((offer) => {
                            const status = offerStatusMeta(offer.status)
                            return (
                              <li
                                key={offer.id}
                                className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-line bg-bg/40 px-3 py-2"
                              >
                                <div>
                                  <p className="flex items-center gap-1.5 text-xs font-semibold text-text">
                                    <span className="num" title={offer.id}>
                                      Offer {shortRef(offer.id)}
                                    </span>
                                    <Badge tone={status.tone}>{status.label}</Badge>
                                    <Badge tone="outline">{partnerKindLabel('contact')}</Badge>
                                  </p>
                                  <p className="num mt-0.5 text-[10px] text-text3">
                                    You give {formatUsd(offer.profile_gives_value_cents)} → receive{' '}
                                    {formatUsd(offer.partner_gives_value_cents)}
                                  </p>
                                </div>
                                <Badge tone="lavender">
                                  {offer.counter_profile_topup_cents != null && offer.status === 'countered'
                                    ? `Counter asks +${formatUsd(offer.counter_profile_topup_cents)}`
                                    : 'Open in inbox'}
                                </Badge>
                              </li>
                            )
                          })}
                        </ul>
                      )}
                    </section>
                  </div>
  )
}
