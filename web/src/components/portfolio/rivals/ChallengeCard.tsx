import { Link } from 'react-router-dom'
import { CheckCircle2, Clock3, Trophy, X } from 'lucide-react'

import type { ChallengeProgressView } from '../../../api/types'
import { formatUsd, formatWorldTime, humanizeKey } from '../../../lib/format'
import { Badge } from '../../ui/Badge'
import { Button } from '../../ui/Button'
import { Countdown } from '../../ui/Countdown'
import { ProgressBar } from '../../ui/ProgressBar'
import { CHALLENGE_STATUS_TONE } from './rivalsShared'

export function ChallengeCard({
  challenge,
  rivalName,
  rivalHref,
  worldNow,
  pending,
  onAccept,
  onDecline,
  onClaim,
}: {
  challenge: ChallengeProgressView
  rivalName: string
  rivalHref?: string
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
            vs{' '}
            {rivalHref ? (
              <Link
                to={rivalHref}
                aria-label={`Open agent profile for ${rivalName}`}
                className="hover:text-lavender-dim hover:underline"
              >
                {rivalName}
              </Link>
            ) : (
              rivalName
            )}{' '}
            · sponsor {challenge.sponsor || 'House'}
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
            {humanizeKey(challenge.objective_kind)} · target {challenge.target_count}
          </span>
          <span className="num text-text2">{(challenge.progress_bps / 100).toFixed(0)}%</span>
        </div>
        <ProgressBar
          value={Math.min(10_000, Math.max(0, challenge.progress_bps))}
          max={10_000}
          tone={challenge.status === 'completed' || challenge.status === 'claimed' ? 'profit' : 'lavender'}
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
          <Badge key={index} tone="lavender" className="text-micro">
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
