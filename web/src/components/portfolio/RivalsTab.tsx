import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import {
  ArrowRight,
  Award,
  CheckCircle2,
  Clock3,
  Crosshair,
  Eye,
  MessageSquare,
  Shield,
  Swords,
  Trophy,
  X,
} from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type {
  ChallengeProgressView,
  RivalChallengeTemplateView,
  RivalView,
} from '../../api/types'
import {
  useChallengeAction,
  useOfferChallenge,
  useRivalProfile,
  useRivals,
} from '../../hooks/portfolioQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import {
  formatDateTime,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import {
  capitalConditionLabel,
  capitalConditionTone,
  rivalryLabelTone,
  rivalrySummary,
} from '../../lib/league'
import { Avatar } from '../ui/Avatar'
import { Badge, type BadgeTone } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Countdown } from '../ui/Countdown'
import { Modal } from '../ui/Modal'
import { ProgressBar } from '../ui/ProgressBar'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { useToast } from '../ui/ToastContext'

const CHALLENGE_STATUS_TONE: Record<string, BadgeTone> = {
  offered: 'cyan',
  active: 'gold',
  completed: 'profit',
  claimed: 'profit',
  declined: 'neutral',
  expired: 'loss',
  failed: 'loss',
}

function challengeError(error: unknown): string {
  if (isApiError(error)) {
    if (error.code === 'challenge_limit') {
      const max = error.extra<number>('max')
      return `Challenge limit reached${max != null ? ` (max ${max})` : ''}. Claim, decline or finish an existing challenge first.`
    }
    if (error.code === 'challenge_not_available') {
      return 'That challenge is no longer available to accept, decline or claim.'
    }
    if (error.code === 'challenge_not_found') {
      return 'Challenge not found.'
    }
  }
  return errorMessage(error)
}

export function RivalsTab() {
  const rivalsQuery = useRivals(true)
  const worldNow = useWorldNow()
  const toast = useToast()
  const offerMutation = useOfferChallenge()
  const acceptMutation = useChallengeAction('accept')
  const declineMutation = useChallengeAction('decline')
  const claimMutation = useChallengeAction('claim')

  const [profileFirmId, setProfileFirmId] = useState<string | null>(null)
  const [challengeRivalId, setChallengeRivalId] = useState<string | null>(null)
  const [actionError, setActionError] = useState<unknown>(null)

  const data = rivalsQuery.data
  const rivals = useMemo(() => data?.rivals ?? [], [data?.rivals])
  const challenges = useMemo(() => {
    const list = [...(data?.challenges ?? [])]
    const order = (status: string) =>
      status === 'offered' ? 0 : status === 'active' ? 1 : status === 'completed' ? 2 : 3
    return list.sort((a, b) => order(a.status) - order(b.status) || b.created_at_ms - a.created_at_ms)
  }, [data?.challenges])
  const rivalNames = useMemo(
    () => new Map(rivals.map((rival) => [rival.firm_id, rival.name])),
    [rivals],
  )
  const pending =
    acceptMutation.isPending || declineMutation.isPending || claimMutation.isPending || offerMutation.isPending

  const runAction = (action: 'accept' | 'decline' | 'claim', challenge: ChallengeProgressView) => {
    if (pending) return
    const mutation =
      action === 'accept' ? acceptMutation : action === 'decline' ? declineMutation : claimMutation
    setActionError(null)
    mutation.mutate(challenge.id, {
      onSuccess: (result) => {
        if (action === 'claim') {
          const titles = result.titles && result.titles.length > 0 ? ` · titles: ${result.titles.join(', ')}` : ''
          toast.success(`Challenge claimed: ${challenge.name}${titles}.`, 'Challenge complete')
        } else if (action === 'accept') {
          toast.success(`Challenge accepted: ${challenge.name}. The 7-day window has started.`, 'Challenge active')
        } else {
          toast.info(`Declined challenge: ${challenge.name}. No penalty applied.`, 'Challenge declined')
        }
      },
      onError: (err) => {
        setActionError(err)
        toast.error(challengeError(err), 'Challenge action failed')
      },
    })
  }

  if (rivalsQuery.isLoading && !data) {
    return (
      <div className="panel-surface p-4">
        <SkeletonRows rows={8} />
      </div>
    )
  }
  if (rivalsQuery.isError && !data) {
    return (
      <ErrorState
        error={rivalsQuery.error}
        title="Rivals unavailable"
        onRetry={() => void rivalsQuery.refetch()}
      />
    )
  }

  return (
    <div className="space-y-4">
      <section className="panel-surface overflow-hidden">
        <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2.5">
            <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-loss">
              <Swords className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Your rivals</h2>
              <p className="text-[11px] text-text3">
                {rivals.length} active rival firm{rivals.length === 1 ? '' : 's'} matched to your path
                {data?.path ? ` (${humanizeKey(data.path)})` : ''} · capital condition reflects only
                public observations
              </p>
            </div>
          </div>
          <Badge tone="gold">{challenges.length} challenge{challenges.length === 1 ? '' : 's'}</Badge>
        </header>
        <div className="p-4">
          {rivals.length === 0 ? (
            <EmptyState
              icon={<Crosshair className="size-5" />}
              title="No rivals assigned yet"
              description="Rival firms are assigned from your path, activity and net-worth tier as you trade. Once assigned, their cards, shared SKUs, public moves and challenges appear here."
            />
          ) : (
            <div className="grid gap-3 lg:grid-cols-2 2xl:grid-cols-3">
              {rivals.map((rival) => (
                <RivalCard
                  key={rival.firm_id}
                  rival={rival}
                  onViewProfile={() => setProfileFirmId(rival.firm_id)}
                  onChallenge={() => setChallengeRivalId(rival.firm_id)}
                  hasActiveChallenge={challenges.some(
                    (challenge) =>
                      challenge.rival_id === rival.firm_id &&
                      ['offered', 'active', 'completed'].includes(challenge.status),
                  )}
                />
              ))}
            </div>
          )}
        </div>
      </section>

      <section className="panel-surface overflow-hidden">
        <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-gold">
            <Trophy className="size-4" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-sm font-semibold text-text">Challenges</h2>
            <p className="text-[11px] text-text3">
              7-day optional duels · no entry fee · sponsor rewards · max 3 open/active, one per rival
            </p>
          </div>
        </header>
        <div className="space-y-3 p-4">
          {actionError != null && (
            <div className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss">
              {challengeError(actionError)}
            </div>
          )}
          {challenges.length === 0 ? (
            <EmptyState
              icon={<Swords className="size-5" />}
              title="No challenges yet"
              description="Pick a rival and press Challenge to send an optional 7-day contest. Declining is always allowed and challenges never block any mechanics."
            />
          ) : (
            <div className="grid gap-3 lg:grid-cols-2">
              {challenges.map((challenge) => (
                <ChallengeCard
                  key={challenge.id}
                  challenge={challenge}
                  rivalName={rivalNames.get(challenge.rival_id) ?? challenge.rival_id}
                  worldNow={worldNow}
                  pending={pending}
                  onAccept={() => runAction('accept', challenge)}
                  onDecline={() => runAction('decline', challenge)}
                  onClaim={() => runAction('claim', challenge)}
                />
              ))}
            </div>
          )}
        </div>
      </section>

      <section className="panel-surface overflow-hidden">
        <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-cyan">
            <Award className="size-4" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-sm font-semibold text-text">Rivalry Ledger</h2>
            <p className="text-[11px] text-text3">
              Public arenas only: shared SKU tape volume, public P&L proxies, auction wins, Wanted
              posts and challenge records. Private orders, watchlists and Quiet Desk never appear.
            </p>
          </div>
        </header>
        {rivals.length === 0 ? (
          <div className="p-4">
            <EmptyState title="Ledger empty" description="Rivalry contests and public shared-SKU stats will be recorded once rivals are assigned." />
          </div>
        ) : (
          <Table>
            <THead>
              <TR>
                <TH>Rival</TH>
                <TH>Rivalry</TH>
                <TH>Contests</TH>
                <TH>Winner</TH>
                <TH className="text-right">Capital spent</TH>
                <TH className="text-right">Your public P/L</TH>
                <TH className="text-right">Rival public P/L</TH>
                <TH>Shared SKUs</TH>
              </TR>
            </THead>
            <TBody>
              {rivals.map((rival) => {
                const summary = rivalrySummary(rival.ledger)
                return (
                  <TR key={rival.firm_id}>
                    <TD>
                      <div className="flex items-center gap-2">
                        <Avatar
                          initials={rival.initials}
                          color={rival.avatar_color}
                          size="xs"
                          label={`${rival.name} avatar`}
                        />
                        <div className="min-w-0">
                          <p className="truncate font-display text-xs font-semibold text-text">
                            {rival.name}
                          </p>
                          <p className="truncate text-[10px] text-text3">{rival.archetype_label}</p>
                        </div>
                      </div>
                    </TD>
                    <TD>
                      <div className="flex flex-wrap items-center gap-1">
                        <Badge tone={rivalryLabelTone(rival.ledger.rivalry_label)}>
                          {rival.ledger.rivalry_label}
                        </Badge>
                        <span className="num text-[10px] text-text3">
                          score {rival.ledger.rivalry_score}
                        </span>
                      </div>
                    </TD>
                    <TD className="num">
                      {summary.contests} played · {summary.profileWins}W–{summary.rivalWins}L
                    </TD>
                    <TD>
                      <Badge
                        tone={
                          summary.leader === 'profile'
                            ? 'profit'
                            : summary.leader === 'rival'
                              ? 'loss'
                              : 'neutral'
                        }
                      >
                        {summary.leader === 'profile'
                          ? 'You lead'
                          : summary.leader === 'rival'
                            ? 'Rival leads'
                            : 'Even'}
                      </Badge>
                    </TD>
                    <TD className="num text-right">{formatUsd(summary.capitalSpentCents)}</TD>
                    <TD
                      className={cn(
                        'num text-right',
                        rival.ledger.profile_public_pnl_cents >= 0 ? 'text-profit' : 'text-loss',
                      )}
                    >
                      {formatSignedUsd(rival.ledger.profile_public_pnl_cents)}
                    </TD>
                    <TD
                      className={cn(
                        'num text-right',
                        rival.ledger.rival_public_pnl_cents >= 0 ? 'text-profit' : 'text-loss',
                      )}
                    >
                      {formatSignedUsd(rival.ledger.rival_public_pnl_cents)}
                    </TD>
                    <TD>
                      <div className="flex max-w-[200px] flex-wrap gap-1">
                        {rival.ledger.shared_skus.length === 0 ? (
                          <span className="text-[10px] text-text3">None yet</span>
                        ) : (
                          rival.ledger.shared_skus.slice(0, 3).map((sku) => (
                            <Badge key={sku} tone="outline" mono className="text-[9px]">
                              {sku}
                            </Badge>
                          ))
                        )}
                        {rival.ledger.shared_skus.length > 3 && (
                          <span className="num text-[10px] text-text3">
                            +{rival.ledger.shared_skus.length - 3}
                          </span>
                        )}
                      </div>
                    </TD>
                  </TR>
                )
              })}
            </TBody>
          </Table>
        )}
        {(data?.inbox ?? []).length > 0 && (
          <div className="border-t border-line p-4">
            <h3 className="mb-2 flex items-center gap-1.5 text-[10px] font-semibold tracking-wide text-text3 uppercase">
              <MessageSquare className="size-3.5" aria-hidden /> Rival inbox
            </h3>
            <ul className="grid gap-2 lg:grid-cols-2">
              {(data?.inbox ?? []).slice(0, 6).map((message) => (
                <li
                  key={message.id}
                  className="rounded-card border border-line bg-bg/35 px-3 py-2.5 text-xs"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <p className="font-display text-xs font-semibold text-text">{message.subject}</p>
                    <span className="num text-[10px] text-text3">
                      {formatDateTime(message.at_ms)}
                    </span>
                  </div>
                  <p className="mt-1 text-[11px] leading-relaxed text-text2">{message.body}</p>
                  <p className="mt-1 text-[10px] text-text3">
                    {rivalNames.get(message.rival_id) ?? message.rival_id}
                    {message.read ? '' : ' · unread'}
                  </p>
                </li>
              ))}
            </ul>
          </div>
        )}
      </section>

      <RivalProfileModal
        firmId={profileFirmId}
        onClose={() => setProfileFirmId(null)}
      />
      <ChallengePickerModal
        rivalId={challengeRivalId}
        rivalName={challengeRivalId ? rivalNames.get(challengeRivalId) ?? challengeRivalId : ''}
        templates={data?.templates ?? []}
        pending={offerMutation.isPending}
        onClose={() => setChallengeRivalId(null)}
        onOffer={(rivalId, templateId) => {
          setActionError(null)
          offerMutation.mutate(
            { rivalId, templateId },
            {
              onSuccess: (result) => {
                toast.success(
                  `Challenge offered to ${rivalNames.get(rivalId) ?? rivalId}: ${result.challenge.name}.`,
                  'Challenge offered',
                )
                setChallengeRivalId(null)
              },
              onError: (err) => {
                setActionError(err)
                toast.error(challengeError(err), 'Could not offer challenge')
                setChallengeRivalId(null)
              },
            },
          )
        }}
      />
    </div>
  )
}

function RivalCard({
  rival,
  onViewProfile,
  onChallenge,
  hasActiveChallenge,
}: {
  rival: RivalView
  onViewProfile: () => void
  onChallenge: () => void
  hasActiveChallenge: boolean
}) {
  const latestMessage = rival.messages[rival.messages.length - 1]
  const ledger = rival.ledger
  return (
    <article className="card-surface flex flex-col overflow-hidden">
      <div className="flex items-start gap-3 border-b border-line/70 p-3.5">
        <Avatar
          initials={rival.initials}
          color={rival.avatar_color}
          size="md"
          label={`${rival.name} avatar`}
        />
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-1.5">
            <h3 className="truncate font-display text-sm font-semibold text-text">{rival.name}</h3>
            <Badge tone="neutral">{rival.archetype_label}</Badge>
          </div>
          <p className="text-[11px] text-text3">
            {rival.spokesperson} · {rival.tagline}
          </p>
          <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
            <Badge tone={capitalConditionTone(rival.capital_condition)}>
              Capital: {capitalConditionLabel(rival.capital_condition)}
            </Badge>
            <Badge tone={rivalryLabelTone(ledger.rivalry_label)}>
              Rivalry: {ledger.rivalry_label}
            </Badge>
          </div>
        </div>
      </div>
      <div className="flex flex-1 flex-col gap-3 p-3.5">
        <p className="line-clamp-2 text-[11px] leading-relaxed text-text2">{rival.bio}</p>
        <div className="grid grid-cols-3 gap-2 text-[10px]">
          <div className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
            <p className="text-[8px] tracking-wide text-text3 uppercase">Public prints</p>
            <p className="num mt-0.5 text-xs font-semibold text-text">{rival.public_prints}</p>
          </div>
          <div className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
            <p className="text-[8px] tracking-wide text-text3 uppercase">Tape volume</p>
            <p className="num mt-0.5 text-xs font-semibold text-text">{formatUsd(rival.public_volume_cents)}</p>
          </div>
          <div className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
            <p className="text-[8px] tracking-wide text-text3 uppercase">Rivalry score</p>
            <p className="num mt-0.5 text-xs font-semibold text-text">{ledger.rivalry_score}</p>
          </div>
        </div>
        <div>
          <p className="mb-1 text-[9px] tracking-wide text-text3 uppercase">Shared SKUs</p>
          <div className="flex flex-wrap gap-1">
            {ledger.shared_skus.length === 0 ? (
              <span className="text-[10px] text-text3">No overlapping tape activity yet.</span>
            ) : (
              ledger.shared_skus.slice(0, 4).map((sku) => (
                <Badge key={sku} tone="outline" mono className="text-[9px]">
                  {sku}
                </Badge>
              ))
            )}
            {ledger.shared_skus.length > 4 && (
              <span className="num text-[10px] text-text3">+{ledger.shared_skus.length - 4}</span>
            )}
          </div>
        </div>
        <div className="rounded-lg border border-line bg-bg/35 px-2.5 py-2 text-[11px]">
          <p className="text-[9px] tracking-wide text-text3 uppercase">Recent move</p>
          <p className="mt-0.5 leading-snug text-text2">
            {latestMessage
              ? latestMessage.subject
              : ledger.first_shared_move
                ? `First shared tape move: ${ledger.first_shared_move}`
                : 'Watching the tape for a shared opportunity.'}
          </p>
        </div>
        <div className="mt-auto flex flex-wrap gap-2 pt-1">
          <Button
            variant="secondary"
            size="sm"
            onClick={onViewProfile}
            leftIcon={<Eye className="size-3.5" />}
          >
            View profile
          </Button>
          <Button
            variant="primary"
            size="sm"
            onClick={onChallenge}
            disabled={hasActiveChallenge}
            title={hasActiveChallenge ? 'Finish or decline the current challenge with this rival first' : undefined}
            leftIcon={<Swords className="size-3.5" />}
          >
            Challenge
          </Button>
        </div>
      </div>
    </article>
  )
}

function ChallengeCard({
  challenge,
  rivalName,
  worldNow,
  pending,
  onAccept,
  onDecline,
  onClaim,
}: {
  challenge: ChallengeProgressView
  rivalName: string
  worldNow: number
  pending: boolean
  onAccept: () => void
  onDecline: () => void
  onClaim: () => void
}) {
  const isOffered = challenge.status === 'offered'
  const isActive = challenge.status === 'active'
  const canDecline = isOffered
  return (
    <article className="flex flex-col rounded-card border border-line bg-bg/35 p-3.5">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <p className="font-display text-sm font-semibold text-text">{challenge.name}</p>
          <p className="text-[11px] text-text3">
            vs {rivalName} · sponsor {challenge.sponsor || 'House'}
          </p>
        </div>
        <Badge tone={CHALLENGE_STATUS_TONE[challenge.status] ?? 'neutral'} dot>
          {humanizeKey(challenge.status)}
        </Badge>
      </div>
      <p className="mt-1.5 text-[11px] leading-relaxed text-text2">{challenge.description}</p>
      <div className="mt-2.5 space-y-1.5">
        <div className="flex items-center justify-between gap-2 text-[10px] text-text3">
          <span className="capitalize">
            {challenge.objective_kind.replace(/_/g, ' ')} · target {challenge.target_count}
          </span>
          <span className="num text-text2">{(challenge.progress_bps / 100).toFixed(0)}%</span>
        </div>
        <ProgressBar
          value={Math.min(10_000, Math.max(0, challenge.progress_bps))}
          max={10_000}
          tone={challenge.status === 'completed' || challenge.status === 'claimed' ? 'profit' : 'gold'}
          size="sm"
        />
        <div className="flex flex-wrap items-center justify-between gap-2 text-[10px] text-text3">
          <span className="num">
            You {challenge.current_value.toLocaleString()} / {challenge.required_value.toLocaleString()} · rival{' '}
            {challenge.rival_progress_value.toLocaleString()}
          </span>
          {challenge.ends_at_ms != null && (isActive || isOffered) && (
            <span className="inline-flex items-center gap-1">
              <Clock3 className="size-3" aria-hidden />
              {challenge.ends_at_ms > worldNow ? (
                <Countdown targetMs={challenge.ends_at_ms} nowMs={worldNow} />
              ) : (
                'Window ended'
              )}
            </span>
          )}
        </div>
      </div>
      <div className="mt-2.5 flex flex-wrap gap-1.5">
        {challenge.rewards.map((reward, index) => (
          <Badge key={index} tone="gold" className="text-[9px]">
            {reward.kind === 'cash' && reward.amount_cents != null
              ? `${formatUsd(reward.amount_cents)} ${reward.wallet ?? ''}`
              : reward.title_id
                ? `Title: ${humanizeKey(reward.title_id)}`
                : reward.note ?? humanizeKey(reward.kind)}
          </Badge>
        ))}
        {challenge.ends_at_ms != null && isOffered && challenge.created_at_ms > 0 && (
          <span className="num text-[10px] text-text3">
            offered {formatWorldTime(challenge.created_at_ms)}
          </span>
        )}
      </div>
      <div className="mt-auto flex flex-wrap gap-2 pt-3">
        {isOffered && challenge.can_accept && (
          <Button
            variant="primary"
            size="sm"
            onClick={onAccept}
            disabled={pending || !challenge.can_accept}
            leftIcon={<CheckCircle2 className="size-3.5" />}
          >
            Accept
          </Button>
        )}
        {canDecline && (
          <Button
            variant="secondary"
            size="sm"
            onClick={onDecline}
            disabled={pending}
            leftIcon={<X className="size-3.5" />}
          >
            Decline
          </Button>
        )}
        {challenge.can_claim && (
          <Button
            variant="primary"
            size="sm"
            onClick={onClaim}
            disabled={pending}
            leftIcon={<Trophy className="size-3.5" />}
          >
            Claim reward
          </Button>
        )}
        {challenge.status === 'offered' && !challenge.can_accept && !canDecline && (
          <span className="text-[11px] text-text3">Offer is expiring — refresh the page.</span>
        )}
        {isActive && !challenge.can_claim && (
          <span className="text-[11px] text-text3">
            In progress — claim unlocks once you beat the target.
          </span>
        )}
      </div>
    </article>
  )
}

function ChallengePickerModal({
  rivalId,
  rivalName,
  templates,
  pending,
  onClose,
  onOffer,
}: {
  rivalId: string | null
  rivalName: string
  templates: RivalChallengeTemplateView[]
  pending: boolean
  onClose: () => void
  onOffer: (rivalId: string, templateId: string) => void
}) {
  const [templateId, setTemplateId] = useState<string | null>(null)
  return (
    <Modal
      open={Boolean(rivalId)}
      onClose={onClose}
      title={`Challenge ${rivalName}`}
      description="Pick a 7-day contest template. No entry fee; sponsored rewards are paid on a verified claim. Declining is always allowed."
      size="md"
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={pending}>
            Cancel
          </Button>
          <Button
            variant="primary"
            onClick={() => {
              if (rivalId && templateId) {
                onOffer(rivalId, templateId)
              }
            }}
            disabled={!templateId || pending}
            loading={pending}
            leftIcon={<Swords className="size-4" />}
          >
            Send challenge
          </Button>
        </>
      }
    >
      <div className="space-y-2">
        {templates.map((template) => {
          const selected = template.id === templateId
          return (
            <button
              key={template.id}
              type="button"
              onClick={() => setTemplateId(template.id)}
              aria-pressed={selected}
              className={cn(
                'w-full rounded-card border p-3 text-left transition-colors',
                selected
                  ? 'border-gold/50 bg-gold/[0.06]'
                  : 'border-line bg-bg/35 hover:border-line-strong',
              )}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="font-display text-xs font-semibold text-text">{template.name}</p>
                <div className="flex items-center gap-1.5">
                  <Badge tone="neutral">{template.duration_days}d</Badge>
                  <Badge tone="gold">{humanizeKey(template.objective_kind)}</Badge>
                </div>
              </div>
              <p className="mt-1 text-[11px] leading-relaxed text-text2">{template.description}</p>
              <p className="mt-1 text-[10px] text-text3">
                Target {template.target_count} · sponsor {template.sponsor || 'House'}
              </p>
            </button>
          )
        })}
        {templates.length === 0 && (
          <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
            No challenge templates are configured in this world.
          </p>
        )}
      </div>
    </Modal>
  )
}

function RivalProfileModal({
  firmId,
  onClose,
}: {
  firmId: string | null
  onClose: () => void
}) {
  const profileQuery = useRivalProfile(firmId)
  const profile = profileQuery.data
  return (
    <Modal
      open={Boolean(firmId)}
      onClose={onClose}
      size="lg"
      title={profile ? profile.firm.name : 'Rival profile'}
      description={profile ? `${profile.firm.spokesperson} · ${profile.firm.tagline}` : undefined}
      footer={
        <Button variant="secondary" size="sm" onClick={onClose}>
          Close
        </Button>
      }
    >
      {profileQuery.isLoading && !profile ? (
        <SkeletonRows rows={8} />
      ) : profileQuery.isError || !profile ? (
        <ErrorState
          error={profileQuery.error ?? new Error('Rival profile unavailable')}
          title="Rival profile unavailable"
          onRetry={() => void profileQuery.refetch()}
          compact
        />
      ) : (
        <div className="space-y-4">
          <div className="flex items-start gap-3">
            <Avatar
              initials={profile.firm.initials}
              color={profile.firm.avatar_color}
              size="lg"
              label={`${profile.firm.name} avatar`}
            />
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-1.5">
                <h3 className="font-display text-lg font-bold text-text">{profile.firm.name}</h3>
                <Badge tone="neutral">{profile.firm.archetype_label}</Badge>
                <Badge tone={capitalConditionTone(profile.firm.capital_condition)}>
                  Capital: {capitalConditionLabel(profile.firm.capital_condition)}
                </Badge>
                <Badge tone={rivalryLabelTone(profile.firm.ledger.rivalry_label)}>
                  {profile.firm.ledger.rivalry_label}
                </Badge>
              </div>
              <p className="mt-1.5 text-xs leading-relaxed text-text2">{profile.firm.bio}</p>
              <div className="mt-2 flex flex-wrap gap-1.5">
                {profile.firm.home_categories.map((category) => (
                  <Badge key={category} tone="cyan">
                    {humanizeKey(category)}
                  </Badge>
                ))}
                <Badge tone="outline">Risk {humanizeKey(profile.firm.risk_profile)}</Badge>
              </div>
            </div>
          </div>

          <div className="grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-4">
            <ProfileStat label="Public prints" value={String(profile.firm.public_prints)} />
            <ProfileStat label="Public volume" value={formatUsd(profile.firm.public_volume_cents)} />
            <ProfileStat
              label="Profile vs rival P/L"
              value={`${formatSignedUsd(profile.firm.ledger.profile_public_pnl_cents)} / ${formatSignedUsd(profile.firm.ledger.rival_public_pnl_cents)}`}
            />
            <ProfileStat
              label="Challenges"
              value={`${profile.firm.ledger.challenges_won}W / ${profile.firm.ledger.challenges_played}`}
            />
          </div>

          <div>
            <p className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
              <Shield className="size-3.5" aria-hidden /> Recent public prints
            </p>
            {profile.recent_public_prints.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
                No public prints from this firm yet.
              </p>
            ) : (
              <Table>
                <THead>
                  <TR>
                    <TH>Time</TH>
                    <TH>SKU</TH>
                    <TH>Venue</TH>
                    <TH className="text-right">Qty</TH>
                    <TH className="text-right">Price</TH>
                    <TH className="text-right">Value</TH>
                  </TR>
                </THead>
                <TBody>
                  {profile.recent_public_prints.slice(0, 8).map((print) => (
                    <TR key={print.id}>
                      <TD className="num whitespace-nowrap text-[10px] text-text3">
                        {formatWorldTime(print.world_time_ms)}
                      </TD>
                      <TD className="max-w-[180px] truncate text-[11px]">{print.sku}</TD>
                      <TD className="text-[11px] capitalize">{print.venue.replace(/_/g, ' ')}</TD>
                      <TD className="num text-right">{print.qty}</TD>
                      <TD className="num text-right">{formatUsd(print.unit_price_cents)}</TD>
                      <TD className="num text-right font-medium">{formatUsd(print.gross_cents)}</TD>
                    </TR>
                  ))}
                </TBody>
              </Table>
            )}
          </div>

          <div>
            <p className="micro-label mb-1.5 flex items-center gap-1.5 text-text3">
              <MessageSquare className="size-3.5" aria-hidden /> Rival inbox messages
            </p>
            {profile.firm.messages.length === 0 ? (
              <p className="text-[11px] text-text3">No messages from this rival yet.</p>
            ) : (
              <ul className="space-y-1.5">
                {profile.firm.messages.slice(-4).reverse().map((message) => (
                  <li
                    key={message.id}
                    className="rounded-card border border-line bg-bg/35 px-3 py-2 text-[11px]"
                  >
                    <p className="font-medium text-text">{message.subject}</p>
                    <p className="mt-0.5 text-text2">{message.body}</p>
                  </li>
                ))}
              </ul>
            )}
          </div>

          <Link
            to="/news?tab=tape"
            onClick={onClose}
            className="inline-flex items-center gap-1 text-[11px] text-cyan hover:underline"
          >
            Open Global Tape <ArrowRight className="size-3" aria-hidden />
          </Link>
        </div>
      )}
    </Modal>
  )
}

function ProfileStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-xs font-semibold text-text">{value}</p>
    </div>
  )
}
