import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { useMutation, useQueryClient } from '@tanstack/react-query'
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

import { errorMessage } from '../../api/client'
import { contactsApi, questsApi } from '../../api/endpoints'
import type {
  CampaignProgress,
  ContactMessage,
  PathView,
  QuestView,
} from '../../api/types'
import { useContactDetail } from '../../hooks/progressionQueries'
import { useExchangeOffers } from '../../hooks/venueQueries'
import { cn } from '../../lib/cn'
import { formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { invalidateProgression } from '../../lib/invalidation'
import {
  clampTrustLevel,
  consignmentEligible,
  contactServiceActions,
  trustPips,
  trustProgress,
} from '../../lib/network'
import { offerStatusMeta, partnerKindLabel } from '../../lib/exchange'
import { questStatusMeta } from '../../lib/quests'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { Button, buttonClasses } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Modal } from '../ui/Modal'
import { ProgressBar } from '../ui/ProgressBar'
import { InlineError } from '../ui/States'
import { Tabs } from '../ui/Tabs'
import { useToast } from '../ui/ToastContext'

type DetailTab = 'profile' | 'perks' | 'questline' | 'inbox'

export function ContactDetailModal({
  contactId,
  open,
  onClose,
  paths,
  campaign,
  activePath,
  contactQuests,
}: {
  contactId: string | null
  open: boolean
  onClose: () => void
  paths: PathView[]
  campaign: CampaignProgress | null
  activePath: string | null
  contactQuests: QuestView[]
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const detailQuery = useContactDetail(open ? contactId : null)
  const offersQuery = useExchangeOffers('all', open)
  const [tab, setTab] = useState<DetailTab>('profile')
  const [pathConfirm, setPathConfirm] = useState<PathView | null>(null)
  const [actionError, setActionError] = useState<unknown>(null)
  const [readError, setReadError] = useState<unknown>(null)

  const contact = detailQuery.data
  const messages = useMemo<ContactMessage[]>(() => contact?.messages ?? [], [contact])
  const quests = useMemo(() => {
    if (!contact) {
      return []
    }
    return contactQuests
      .filter((quest) => quest.contact_questline === contact.id || quest.giver === contact.id)
      .sort((a, b) => (a.milestone ?? 99) - (b.milestone ?? 99))
  }, [contact, contactQuests])
  const contactOffers = useMemo(
    () =>
      (offersQuery.data?.items ?? []).filter((offer) => offer.partner_id === `contact_${contact?.id}`),
    [offersQuery.data?.items, contact?.id],
  )
  const openContactOffers = contactOffers.filter(
    (offer) => offer.status === 'pending' || offer.status === 'countered',
  )

  const markReadMutation = useMutation({
    mutationFn: async (message: ContactMessage) => {
      if (!contact) {
        throw new Error('No contact selected')
      }
      return contactsApi.markMessageRead(contact.id, message.id)
    },
    onSuccess: () => {
      if (contactId) {
        void queryClient.invalidateQueries({ queryKey: ['contacts', contactId] })
      }
      void queryClient.invalidateQueries({ queryKey: ['contacts'] })
      setReadError(null)
    },
    onError: (error) => {
      setReadError(error)
      toast.error(errorMessage(error), 'Could not mark message read')
    },
  })

  const declarePathMutation = useMutation({
    mutationFn: async (path: PathView) => questsApi.declarePath(path.id),
    onSuccess: (path) => {
      invalidateProgression(queryClient)
      setPathConfirm(null)
      setActionError(null)
      toast.success(
        `You are now on ${path.name}. Trust, quests, flags, contacts and journal history are preserved.`,
        activePath ? 'Path changed' : 'Path declared',
      )
    },
    onError: (error, path) => {
      setActionError(error)
      toast.error(errorMessage(error), `Could not declare ${path.name}`)
    },
  })

  const patronPath = contact
    ? paths.find((path) => path.patrons.includes(contact.id)) ?? null
    : null
  const pathsUnlocked = campaign?.paths_unlocked ?? false
  const nextPathLockChapter = 8

  if (!contactId) {
    return null
  }

  return (
    <>
      <Modal
        open={open}
        onClose={() => {
          if (!declarePathMutation.isPending) {
            setPathConfirm(null)
            onClose()
          }
        }}
        title={contact?.name ?? 'Contact profile'}
        description={contact ? `${contact.role} · ${contact.firm}` : undefined}
        size="xl"
        footer={
          <Button variant="secondary" onClick={onClose}>
            Close
          </Button>
        }
      >
        {detailQuery.isLoading ? (
          <p className="py-10 text-center text-xs text-text3">Loading contact profile…</p>
        ) : detailQuery.isError ? (
          <InlineError error={detailQuery.error} onRetry={() => void detailQuery.refetch()} />
        ) : !contact ? (
          <p className="py-10 text-center text-xs text-text3">Contact not found.</p>
        ) : (
          <div className="space-y-4">
            <header className="relative overflow-hidden rounded-2xl border border-line bg-bg/50 p-4">
              <div
                aria-hidden
                className="pointer-events-none absolute inset-0 opacity-60"
                style={{
                  background: `radial-gradient(70% 120% at 5% 0%, ${contact.avatar.color}55, transparent 62%), linear-gradient(120deg, transparent 40%, ${contact.avatar.accent}12)`,
                }}
              />
              <div className="relative flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
                <div className="flex items-start gap-3.5">
                  <Avatar
                    initials={contact.avatar.initials}
                    color={contact.avatar.color}
                    accent={contact.avatar.accent}
                    size="xl"
                    label={contact.name}
                  />
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <h2 className="font-display text-lg leading-tight font-bold tracking-tight text-text">
                        {contact.name}
                      </h2>
                      {contact.nickname && <Badge tone="gold">“{contact.nickname}”</Badge>}
                      <Badge tone={contact.unlocked ? 'cyan' : 'warn'} className="gap-1">
                        {contact.unlocked ? `Trust L${contact.level}` : 'Locked'}
                      </Badge>
                    </div>
                    <p className="mt-1 text-xs text-text2">{contact.role}</p>
                    <p className="mt-0.5 text-[11px] text-text3">
                      {contact.firm}
                      {contact.protected ? ' · Protected house contact' : ''}
                    </p>
                    <div className="mt-2 flex flex-wrap gap-1.5">
                      {contact.patron_of.map((pathId) => (
                        <Badge key={pathId} tone="gold">
                          Patron of {humanizeKey(pathId)}
                        </Badge>
                      ))}
                      {contact.ally_of.map((pathId) => (
                        <Badge key={pathId} tone="cyan">
                          Ally of {humanizeKey(pathId)}
                        </Badge>
                      ))}
                    </div>
                    {contact.voice?.greeting && (
                      <p className="mt-2 max-w-xl text-[11px] leading-relaxed text-text2 italic">
                        “{contact.voice.greeting}”
                      </p>
                    )}
                  </div>
                </div>
                <div className="min-w-[200px] space-y-2 rounded-xl border border-line bg-surface/70 p-3">
                  <div className="flex items-center justify-between text-[11px]">
                    <span className="micro-label text-text3">Trust progress</span>
                    <span className="num text-text2">{trustProgress(contact).label}</span>
                  </div>
                  <div className="flex items-center gap-1" aria-label={`Trust level ${clampTrustLevel(contact.level)} of 5`}>
                    {trustPips(contact.level).map((pip, index) => (
                      <span
                        key={index}
                        className={cn('h-2 flex-1 rounded-full', pip === 'filled' ? 'bg-cyan' : 'bg-white/10')}
                        aria-hidden
                      />
                    ))}
                  </div>
                  <ProgressBar
                    value={contact.unlocked ? trustProgress(contact).percent : 0}
                    max={100}
                    tone="cyan"
                    size="xs"
                  />
                  <p className="text-[10px] leading-relaxed text-text3">
                    {contact.unlocked
                      ? contact.level >= 5
                        ? 'Maximum trust reached — all perks are active.'
                        : `Earn trust through ${contact.name.split(' ')[0]}’s questline, Exchange activity and services.`
                      : `Not in your network yet. Progress The Vault Files campaign or contact milestones to unlock ${contact.name.split(' ')[0]}.`}
                  </p>
                </div>
              </div>
            </header>

            <Tabs
              items={[
                { id: 'profile' as const, label: 'Profile & services' },
                { id: 'perks' as const, label: 'Perks L1–L5', count: contact.perks.length },
                { id: 'questline' as const, label: 'Questline', count: quests.length },
                { id: 'inbox' as const, label: 'Messages & offers', count: contact.unread_count + openContactOffers.length },
              ]}
              value={tab}
              onChange={setTab}
              variant="pills"
              ariaLabel="Contact detail sections"
            />

            {tab === 'profile' && (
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
                        className="group flex items-start justify-between gap-2 rounded-xl border border-line bg-bg/40 p-3 transition-colors hover:border-cyan/35 hover:bg-cyan/5"
                      >
                        <div>
                          <p className="font-display text-xs font-semibold text-text">{action.label}</p>
                          <p className="mt-0.5 text-[10px] leading-relaxed text-text3">{action.description}</p>
                        </div>
                        <ArrowUpRight className="size-4 shrink-0 text-text3 group-hover:text-cyan" aria-hidden />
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
                  <section className="rounded-xl border border-gold/25 bg-gold/5 p-4">
                    <div className="flex flex-wrap items-start justify-between gap-3">
                      <div className="min-w-0">
                        <p className="micro-label flex items-center gap-1.5 text-gold/80">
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
                              setActionError(null)
                              setPathConfirm(patronPath)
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
                    {actionError != null && !pathConfirm && (
                      <div className="mt-2">
                        <InlineError error={actionError} />
                      </div>
                    )}
                  </section>
                )}
              </div>
            )}

            {tab === 'perks' && (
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
                            <Badge tone={perk.unlocked ? 'cyan' : 'outline'}>L{perk.level}</Badge>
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
                                <Badge tone="gold" className="px-1.5 py-0 text-[9px]">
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
            )}

            {tab === 'questline' && (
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
            )}

            {tab === 'inbox' && (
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
                            message.read ? 'border-line bg-bg/40' : 'border-cyan/30 bg-cyan/5',
                          )}
                        >
                          <div className="flex flex-wrap items-start justify-between gap-2">
                            <div>
                              <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-text">
                                {!message.read && <span className="size-1.5 rounded-full bg-cyan" aria-hidden />}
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
                                loading={markReadMutation.isPending && markReadMutation.variables?.id === message.id}
                                onClick={() => markReadMutation.mutate(message)}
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
                  {offersQuery.isLoading ? (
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
                            <Badge tone="gold">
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
            )}
          </div>
        )}
      </Modal>

      <ConfirmDialog
        open={pathConfirm != null}
        onClose={() => {
          if (!declarePathMutation.isPending) {
            setPathConfirm(null)
          }
        }}
        title={activePath ? `Change path to ${pathConfirm?.name ?? ''}?` : `Declare ${pathConfirm?.name ?? ''} as your path?`}
        description="Declaring or switching a path is free and never resets your progress."
        confirmLabel={activePath ? 'Change path' : 'Declare path'}
        variant="primary"
        loading={declarePathMutation.isPending}
        onConfirm={() => {
          if (pathConfirm) {
            setActionError(null)
            declarePathMutation.mutate(pathConfirm)
          }
        }}
      >
        {pathConfirm && (
          <div className="space-y-2 text-xs leading-relaxed text-text2">
            <p>
              <span className="font-semibold text-text">What is preserved:</span> all contact trust, completed and
              active quests, flags, unlocks, inventory, balances and The Vault Files journal history.
            </p>
            <p>
              <span className="font-semibold text-text">What changes:</span> campaign chapters 13–16 and the path job
              board follow <span className="text-text">{pathConfirm.name}</span>. Patrons:{' '}
              {pathConfirm.patrons.map(humanizeKey).join(', ')}. Capstone: {pathConfirm.capstone_quest}.
            </p>
            <p className="text-[11px] text-text3">{pathConfirm.fantasy}</p>
            {actionError != null && <InlineError error={actionError} />}
          </div>
        )}
      </ConfirmDialog>
    </>
  )
}
