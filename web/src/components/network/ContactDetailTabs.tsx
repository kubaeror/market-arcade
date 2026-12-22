import { Link } from 'react-router-dom'
import {
  ArrowUpRight,
  Award,
  CheckCircle2,
  Lock,
  Mail,
  MessageSquare,
  Route,
  ScrollText,
  Shield,
} from 'lucide-react'

import type {
  ContactDetail,
  ContactMessage,
  ExchangeOffer,
  PathView,
  QuestView,
} from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { consignmentEligible, contactServiceActions } from '../../lib/network'
import { offerStatusMeta, partnerKindLabel } from '../../lib/exchange'
import { questStatusMeta } from '../../lib/quests'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { buttonClasses } from '../ui/buttonClasses'
import { InlineError } from '../ui/States'

export function ContactProfileTab({
  contact,
  patronPath,
  pathsUnlocked,
  activePath,
  actionError,
  pathConfirmOpen,
  onDeclarePath,
  onClose,
}: {
  contact: ContactDetail
  patronPath: PathView | null
  pathsUnlocked: boolean
  activePath: string | null
  actionError: unknown
  pathConfirmOpen: boolean
  onDeclarePath: (path: PathView) => void
  onClose: () => void
}) {
  const nextPathLockChapter = 8
  return (
                  <div className="space-y-4">
                    <section className="rounded-xl border border-line bg-bg/40 p-4">
                      <h3 className="micro-label text-text3">Biography</h3>
                      <p className="mt-1.5 text-xs leading-relaxed text-text2">
                        {contact.bio || 'No biography on file.'}
                      </p>
                    </section>

                    <section className="space-y-2">
                      <h3 className="micro-label flex items-center gap-1.5 text-text3">
                        <Shield className="size-3.5" aria-hidden /> Service actions
                      </h3>
                      <div className="grid gap-2 sm:grid-cols-2">
                        {contactServiceActions(contact).map((action) => (
                          <Link
                            key={action.label}
                            to={action.to}
                            onClick={onClose}
                            className="group flex items-start justify-between gap-2 rounded-xl border border-line bg-bg/40 p-3 transition-colors hover:border-lavender-dim/35 hover:bg-lavender-dim/5"
                          >
                            <div>
                              <p className="font-display text-xs font-semibold text-text">{action.label}</p>
                              <p className="mt-0.5 text-[10px] leading-relaxed text-text3">{action.description}</p>
                            </div>
                            <ArrowUpRight className="size-4 shrink-0 text-text3 group-hover:text-lavender-dim" aria-hidden />
                          </Link>
                        ))}
                        {(contact.id === 'iris_chen' || contact.id === 'mira_okafor') && (
                          <div className="flex items-start justify-between gap-2 rounded-xl border border-line bg-bg/40 p-3">
                            <div>
                              <p className="font-display text-xs font-semibold text-text">Consignment</p>
                              <p className="mt-0.5 text-[10px] leading-relaxed text-text3">
                                {contact.id === 'iris_chen'
                                  ? 'Consign Collector Auctions at Iris Chen Trust L3 (Collector Circle).'
                                  : 'Consign Collector Auctions at Mira Okafor Trust L4 (Showcase Brokerage).'}
                              </p>
                            </div>
                            {consignmentEligible(contact) ? (
                              <Link
                                to="/exchange?tab=lots&lot=auctions"
                                onClick={onClose}
                                className={buttonClasses('secondary', 'xs')}
                              >
                                Open auctions
                              </Link>
                            ) : (
                              <Badge tone="warn" className="shrink-0 gap-1">
                                <Lock className="size-2.5" aria-hidden /> Locked
                              </Badge>
                            )}
                          </div>
                        )}
                      </div>
                    </section>

                    {patronPath && (
                      <section className="rounded-xl border border-lavender/25 bg-lavender/5 p-4">
                        <div className="flex flex-wrap items-start justify-between gap-3">
                          <div className="min-w-0">
                            <p className="micro-label flex items-center gap-1.5 text-lavender/80">
                              <Route className="size-3.5" aria-hidden /> Path patron
                            </p>
                            <h3 className="mt-1 font-display text-sm font-semibold text-text">{patronPath.name}</h3>
                            <p className="mt-1 max-w-xl text-[11px] leading-relaxed text-text2">
                              {patronPath.fantasy} Capstone: {patronPath.capstone_quest} · Reward title{' '}
                              {humanizeKey(patronPath.title_reward)}.
                            </p>
                          </div>
                          <div className="shrink-0">
                            {patronPath.active ? (
                              <Badge tone="profit" className="gap-1">
                                <CheckCircle2 className="size-3" aria-hidden /> Your declared path
                              </Badge>
                            ) : pathsUnlocked ? (
                              <Button
                                variant="primary"
                                size="sm"
                                leftIcon={<Award className="size-3.5" />}
                                onClick={() => {
                                  onDeclarePath(patronPath)
                                }}
                              >
                                {activePath ? 'Change path' : 'Declare path'}
                              </Button>
                            ) : (
                              <Button
                                variant="secondary"
                                size="sm"
                                disabled
                                leftIcon={<Lock className="size-3.5" />}
                                title={`Paths unlock at campaign chapter ${nextPathLockChapter}`}
                              >
                                Unlocks at chapter {nextPathLockChapter}
                              </Button>
                            )}
                          </div>
                        </div>
                        {!pathsUnlocked && (
                          <p className="mt-2 text-[10px] text-text3">
                            Reach campaign chapter {nextPathLockChapter} in The Vault Files to declare a path. Declaring is
                            free, and switching later preserves all trust, quests, flags and journal history.
                          </p>
                        )}
                        {actionError != null && !pathConfirmOpen && (
                          <div className="mt-2">
                            <InlineError error={actionError} />
                          </div>
                        )}
                      </section>
                    )}
                  </div>
  )
}

export function ContactPerksTab({ contact }: { contact: ContactDetail }) {
  return (
                  <section className="space-y-2">
                    <p className="text-[11px] text-text3">
                      Perks unlock automatically as trust rises. Active perks apply across the world and never lock
                      mechanics away.
                    </p>
                    <div className="overflow-hidden rounded-xl border border-line">
                      <div className="hidden grid-cols-[90px_minmax(0,1fr)_100px] gap-3 border-b border-line bg-bg/50 px-3 py-2 text-[10px] tracking-[0.12em] text-text3 uppercase sm:grid">
                        <span>Level</span>
                        <span>Perk</span>
                        <span className="text-right">Status</span>
                      </div>
                      <ul className="divide-y divide-line/70">
                        {[...contact.perks]
                          .sort((a, b) => a.level - b.level)
                          .map((perk) => (
                            <li
                              key={`${perk.level}-${perk.id}`}
                              className={cn(
                                'grid gap-2 px-3 py-3 sm:grid-cols-[90px_minmax(0,1fr)_100px] sm:gap-3',
                                perk.unlocked ? 'bg-profit/[0.03]' : 'opacity-80',
                              )}
                            >
                              <div className="flex items-center gap-1.5 sm:flex-col sm:items-start">
                                <Badge tone={perk.unlocked ? 'lavender-dim' : 'outline'}>L{perk.level}</Badge>
                                <span className="text-[10px] text-text3">Trust L{perk.level}</span>
                              </div>
                              <div className="min-w-0">
                                <p className="font-display text-xs font-semibold text-text">{perk.name}</p>
                                <p className="mt-0.5 text-[11px] leading-relaxed text-text2">{perk.description}</p>
                                <div className="mt-1.5 flex flex-wrap gap-1">
                                  {perk.feature_tags.map((tag) => (
                                    <Badge key={tag} tone="neutral" className="px-1.5 py-0 text-[9px] font-normal">
                                      {tag.replace(/_/g, ' ')}
                                    </Badge>
                                  ))}
                                  {perk.params.cut_bps != null && (
                                    <Badge tone="lavender" className="px-1.5 py-0 text-[9px]">
                                      cut {(perk.params.cut_bps / 100).toFixed(1)}%
                                    </Badge>
                                  )}
                                </div>
                              </div>
                              <div className="flex items-start sm:justify-end">
                                {perk.unlocked ? (
                                  <Badge tone="profit" className="gap-1">
                                    <CheckCircle2 className="size-3" aria-hidden /> Active
                                  </Badge>
                                ) : (
                                  <Badge tone="outline" className="gap-1">
                                    <Lock className="size-3" aria-hidden /> Locked
                                  </Badge>
                                )}
                              </div>
                            </li>
                          ))}
                      </ul>
                    </div>
                    <div className="flex flex-wrap gap-2 rounded-xl border border-line bg-bg/40 px-3 py-2 text-[10px] text-text3">
                      {contact.trust_thresholds.map((threshold) => (
                        <span key={threshold.level}>
                          L{threshold.level}: <span className="num text-text2">{threshold.xp_required}</span> XP
                        </span>
                      ))}
                      {contact.effective_perks.length > 0 && (
                        <span className="ml-auto text-profit">
                          {contact.effective_perks.length} effective perk(s) active from this contact
                        </span>
                      )}
                    </div>
                  </section>
  )
}

export function ContactQuestlineTab({
  contact,
  quests,
  onClose,
}: {
  contact: ContactDetail
  quests: QuestView[]
  onClose: () => void
}) {
  return (
                  <section className="space-y-2">
                    <p className="flex items-center gap-1.5 text-[11px] text-text3">
                      <ScrollText className="size-3.5" aria-hidden />
                      Contact questline missions currently in your pool. Unlock trust milestones and journal entries by
                      completing them.
                    </p>
                    {quests.length === 0 ? (
                      <div className="rounded-xl border border-dashed border-line-strong px-4 py-8 text-center text-xs text-text3">
                        {contact.unlocked
                          ? 'No questline missions are in your current pool yet — advance The Vault Files or check back after the next world tick.'
                          : `${contact.name} joins your network through the campaign or alternative milestones. Their questline appears once unlocked.`}
                      </div>
                    ) : (
                      <ul className="space-y-2">
                        {quests.map((quest) => {
                          const status = questStatusMeta(quest.status)
                          const objective = quest.objectives[0]
                          return (
                            <li key={quest.id} className="rounded-xl border border-line bg-bg/40 p-3">
                              <div className="flex flex-wrap items-start justify-between gap-2">
                                <div>
                                  <div className="flex flex-wrap items-center gap-1.5">
                                    <p className="font-display text-xs font-semibold text-text">{quest.title}</p>
                                    <Badge tone="outline">
                                      {quest.milestone === 0 || quest.milestone == null
                                        ? 'Intro'
                                        : `Milestone ${quest.milestone}`}
                                    </Badge>
                                    <Badge tone={status.tone}>{status.label}</Badge>
                                  </div>
                                  <p className="mt-1 max-w-2xl text-[11px] leading-relaxed text-text2">
                                    {quest.description}
                                  </p>
                                  {objective && (
                                    <p className="mt-1 text-[10px] text-text3">
                                      {objective.description ?? objective.kind}:{' '}
                                      <span className="num text-text2">
                                        {objective.current_count}/{objective.target_count}
                                        {objective.target_value_cents
                                          ? ` · ${formatUsd(objective.current_value_cents)} / ${formatUsd(objective.target_value_cents)}`
                                          : ''}
                                      </span>
                                    </p>
                                  )}
                                </div>
                                <Link
                                  to="/quests?tab=contacts"
                                  onClick={onClose}
                                  className={buttonClasses('secondary', 'xs')}
                                >
                                  Open quests
                                </Link>
                              </div>
                            </li>
                          )
                        })}
                      </ul>
                    )}
                  </section>
  )
}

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
                            ? ` ${contactOffers.length} closed offer(s) remain in your history.`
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
                                    {offer.id}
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
