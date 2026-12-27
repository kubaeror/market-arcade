import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { Award, Crosshair, MessageSquare, Swords, Trophy } from 'lucide-react'

import type { ChallengeProgressView } from '../../api/types'
import { useCatalogNames } from '../../hooks/useCatalogNames'
import { useChallengeAction, useOfferChallenge, useRivals } from '../../hooks/portfolioQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { resolveSkuName } from '../../lib/itemNames'
import { cn } from '../../lib/cn'
import { isActiveAgentStatus } from '../../lib/agents'
import {
  formatDateTime,
  formatSignedUsd,
  formatUsd,
  humanizeKey,
} from '../../lib/format'
import { rivalryLabelTone, rivalrySummary } from '../../lib/league'
import { AgentStatusBadge } from '../agents/AgentStatusBadge'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { useToast } from '../ui/ToastContext'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { ChallengeCard } from './rivals/ChallengeCard'
import { ChallengePickerModal } from './rivals/ChallengePickerModal'
import { RivalCard } from './rivals/RivalCard'
import { RivalProfileModal } from './rivals/RivalProfileModal'
import { challengeError } from './rivals/rivalsShared'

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
  const activeRivalCount = useMemo(
    () => rivals.filter((rival) => isActiveAgentStatus(rival.status)).length,
    [rivals],
  )
  const formerRivalCount = rivals.length - activeRivalCount
  const sharedSkus = useMemo(
    () => rivals.flatMap((rival) => rival.ledger.shared_skus ?? []),
    [rivals],
  )
  const skuNames = useCatalogNames(sharedSkus)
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
        <SkeletonRows rows={8} label="Loading rivals…" />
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

  const npcRivalries = data?.npc_rivalries ?? []

  return (
    <div className="space-y-4">
      <section className="panel-surface overflow-hidden">
        <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2.5">
            <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-loss">
              <Swords className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Your rivals</h2>
              <p className="text-[11px] text-text3">
                <span>
                  {`${activeRivalCount} active rival firm${activeRivalCount === 1 ? '' : 's'}${
                    formerRivalCount > 0 ? ` · ${formerRivalCount} former` : ''
                  }`}
                </span>{' '}
                matched to your path
                {data?.path ? ` (${humanizeKey(data.path)})` : ''} · capital condition reflects only
                public observations
              </p>
            </div>
          </div>
          <Badge tone="lavender">
            {challenges.length} challenge{challenges.length === 1 ? '' : 's'}
          </Badge>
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
                  names={skuNames}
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
          <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender">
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
              description="Pick an active rival and press Challenge to send an optional 7-day contest. Declining is always allowed and challenges never block any mechanics."
            />
          ) : (
            <div className="grid gap-3 lg:grid-cols-2">
              {challenges.map((challenge) => (
                <ChallengeCard
                  key={challenge.id}
                  challenge={challenge}
                  rivalName={rivalNames.get(challenge.rival_id) ?? 'Rival firm'}
                  rivalHref={
                    rivalNames.has(challenge.rival_id)
                      ? `/directory/${encodeURIComponent(challenge.rival_id)}`
                      : undefined
                  }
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
          <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender-dim">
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
            <EmptyState
              title="Ledger empty"
              description="Rivalry contests and public shared-SKU stats will be recorded once rivals are assigned."
            />
          </div>
        ) : (
          <Table>
            <caption className="sr-only">Rivalry ledger for assigned public rivals</caption>
            <THead>
              <TR>
                <TH>Rival</TH>
                <TH>Status</TH>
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
                            <Link
                              to={`/directory/${encodeURIComponent(rival.firm_id)}`}
                              aria-label={`Open agent profile for ${rival.name}`}
                              className="hover:text-lavender-dim hover:underline"
                            >
                              {rival.name}
                            </Link>
                          </p>
                          <p className="truncate text-[10px] text-text3">
                            {rival.archetype_label}
                          </p>
                        </div>
                      </div>
                    </TD>
                    <TD>
                      <AgentStatusBadge status={rival.status} />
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
                            <Badge key={sku} tone="outline" mono className="text-micro" title={sku}>
                              {resolveSkuName(sku, skuNames)}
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
                    {rivalNames.has(message.rival_id) ? (
                      <Link
                        to={`/directory/${encodeURIComponent(message.rival_id)}`}
                        aria-label={`Open agent profile for ${
                          rivalNames.get(message.rival_id) ?? 'Rival firm'
                        }`}
                        className="hover:text-lavender-dim hover:underline"
                      >
                        {rivalNames.get(message.rival_id)}
                      </Link>
                    ) : (
                      'Rival firm'
                    )}
                    {message.read ? '' : ' · unread'}
                  </p>
                </li>
              ))}
            </ul>
          </div>
        )}
      </section>

      {npcRivalries.length > 0 && (
        <section className="panel-surface overflow-hidden">
          <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
            <div className="flex items-center gap-2.5">
              <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-warn">
                <Swords className="size-4" aria-hidden />
              </span>
              <div>
                <h2 className="font-display text-sm font-semibold text-text">Firm rivalries</h2>
                <p className="text-[11px] text-text3">
                  Public NPC-vs-NPC competition: shared SKU fills, volume, liquidity share and price
                  war pressure
                </p>
              </div>
            </div>
            {data?.npc_rivalry_stats && (
              <Badge tone="outline">
                {data.npc_rivalry_stats.active_pairs} active /{' '}
                {data.npc_rivalry_stats.total_pairs} pairs
              </Badge>
            )}
          </header>
          <ul className="grid gap-2 p-4 lg:grid-cols-2">
            {npcRivalries.slice(0, 8).map((rivalry) => (
              <li
                key={rivalry.key}
                className="rounded-card border border-line bg-bg/35 px-3 py-2.5 text-[11px]"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <p className="font-display text-xs font-semibold text-text">
                    <Link
                      to={`/directory/${encodeURIComponent(rivalry.firm_a)}`}
                      aria-label={`Open profile for ${rivalry.firm_a_name}`}
                      className="hover:text-lavender-dim"
                    >
                      {rivalry.firm_a_name}
                    </Link>{' '}
                    vs{' '}
                    <Link
                      to={`/directory/${encodeURIComponent(rivalry.firm_b)}`}
                      aria-label={`Open profile for ${rivalry.firm_b_name}`}
                      className="hover:text-lavender-dim"
                    >
                      {rivalry.firm_b_name}
                    </Link>
                  </p>
                  <Badge tone={rivalry.status === 'active' ? 'warn' : 'neutral'}>
                    {humanizeKey(rivalry.status)}
                  </Badge>
                </div>
                <p className="mt-1 text-text2">
                  {`${rivalry.a_fills} fills · ${rivalry.b_fills} fills · ${formatUsd(
                    rivalry.a_volume_cents,
                  )} / ${formatUsd(rivalry.b_volume_cents)}`}
                </p>
                <p className="mt-1 text-[10px] text-text3">
                  Shared SKUs:{' '}
                  {(rivalry.shared_sku_names.length > 0
                    ? rivalry.shared_sku_names
                    : rivalry.shared_skus.map((sku) => resolveSkuName(sku, skuNames))
                  )
                    .slice(0, 3)
                    .join(', ') || 'None yet'}{' '}
                  · intensity {(rivalry.intensity_bps / 100).toFixed(0)}% · price war{' '}
                  {rivalry.price_war_bps} bps
                </p>
              </li>
            ))}
          </ul>
        </section>
      )}

      <RivalProfileModal firmId={profileFirmId} onClose={() => setProfileFirmId(null)} />
      <ChallengePickerModal
        rivalId={challengeRivalId}
        rivalName={
          challengeRivalId ? (rivalNames.get(challengeRivalId) ?? 'Rival firm') : ''
        }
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
                  `Challenge offered to ${rivalNames.get(rivalId) ?? 'rival firm'}: ${result.challenge.name}.`,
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
