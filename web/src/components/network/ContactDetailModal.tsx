import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'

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
import { humanizeKey } from '../../lib/format'
import { invalidateProgression } from '../../lib/invalidation'
import { clampTrustLevel, trustPips, trustProgress } from '../../lib/network'
import { ContactInboxTab } from './ContactInboxTab'
import { ContactPerksTab } from './ContactPerksTab'
import { ContactProfileTab } from './ContactProfileTab'
import { ContactQuestlineTab } from './ContactQuestlineTab'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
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
                      {contact.nickname && <Badge tone="lavender">“{contact.nickname}”</Badge>}
                      <Badge tone={contact.unlocked ? 'lavender-dim' : 'warn'} className="gap-1">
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
                        <Badge key={pathId} tone="lavender">
                          Patron of {humanizeKey(pathId)}
                        </Badge>
                      ))}
                      {contact.ally_of.map((pathId) => (
                        <Badge key={pathId} tone="lavender-dim">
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
                        className={cn('h-2 flex-1 rounded-full', pip === 'filled' ? 'bg-lavender-dim' : 'bg-white/10')}
                        aria-hidden
                      />
                    ))}
                  </div>
                  <ProgressBar
                    value={contact.unlocked ? trustProgress(contact).percent : 0}
                    max={100}
                    tone="lavender-dim"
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
              <ContactProfileTab
                contact={contact}
                patronPath={patronPath}
                pathsUnlocked={pathsUnlocked}
                activePath={activePath}
                actionError={actionError}
                pathConfirmOpen={pathConfirm != null}
                onDeclarePath={(path) => {
                  setActionError(null)
                  setPathConfirm(path)
                }}
                onClose={onClose}
              />
            )}

            {tab === 'perks' && <ContactPerksTab contact={contact} />}

            {tab === 'questline' && (
              <ContactQuestlineTab contact={contact} quests={quests} onClose={onClose} />
            )}

            {tab === 'inbox' && (
              <ContactInboxTab
                contact={contact}
                messages={messages}
                readError={readError}
                openContactOffers={openContactOffers}
                contactOffers={contactOffers}
                offersLoading={offersQuery.isLoading}
                markReadPendingId={
                  markReadMutation.isPending ? markReadMutation.variables?.id : undefined
                }
                onMarkRead={(message) => markReadMutation.mutate(message)}
                onClose={onClose}
              />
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
