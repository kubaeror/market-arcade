import { ArrowRight, Play, Plus } from 'lucide-react'

import type { ProfileSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatDateTime, formatUsd } from '../../lib/format'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'

function difficultyTone(difficulty: ProfileSummary['difficulty']) {
  return difficulty === 'casual' ? 'profit' : difficulty === 'hardcore' ? 'loss' : 'gold'
}

export function ProfileCard({
  profile,
  isActive,
  pending,
  blocked,
  onPlay,
}: {
  profile: ProfileSummary
  isActive: boolean
  pending: boolean
  blocked: boolean
  onPlay: (profile: ProfileSummary) => void
}) {
  return (
    <article
      data-testid="profile-card"
      className={cn(
        'group relative flex flex-col overflow-hidden rounded-panel border bg-surface/85 p-5 shadow-card transition-all duration-200 hover:-translate-y-0.5 hover:shadow-pop',
        isActive ? 'border-gold/45' : 'border-line hover:border-line-strong',
      )}
    >
      {isActive && (
        <div
          className="pointer-events-none absolute inset-x-0 top-0 h-px bg-gradient-to-r from-transparent via-gold to-transparent"
          aria-hidden
        />
      )}
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 items-center gap-3">
          <span
            className="relative flex size-14 shrink-0 items-center justify-center rounded-full text-lg font-bold text-white shadow-pop"
            style={{ backgroundColor: profile.avatar.color }}
            aria-hidden
          >
            {profile.avatar.initials}
            {isActive && (
              <span className="absolute -right-0.5 -bottom-0.5 flex size-4 items-center justify-center rounded-full border-2 border-surface bg-profit">
                <span className="size-1.5 animate-pulse-soft rounded-full bg-[#04211f]" />
              </span>
            )}
          </span>
          <div className="min-w-0">
            <h3 className="truncate font-display text-lg font-bold tracking-tight text-text">
              {profile.name}
            </h3>
            <div className="mt-1 flex flex-wrap items-center gap-1.5">
              <Badge tone={difficultyTone(profile.difficulty)}>{profile.difficulty}</Badge>
              {isActive && (
                <Badge tone="gold" dot>
                  Session live
                </Badge>
              )}
            </div>
          </div>
        </div>
      </div>

      <dl className="mt-4 grid grid-cols-2 gap-2">
        <div className="rounded-card border border-line bg-bg/45 px-3 py-2">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">Net worth</dt>
          <dd className="num mt-0.5 text-base font-semibold text-gold">
            {formatUsd(profile.net_worth_cents)}
          </dd>
        </div>
        <div className="rounded-card border border-line bg-bg/45 px-3 py-2">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">Last active</dt>
          <dd className="mt-0.5 text-[11px] text-text2">
            {profile.last_played_at_ms
              ? formatDateTime(profile.last_played_at_ms)
              : 'Never played'}
          </dd>
        </div>
      </dl>

      <div className="mt-4 flex items-center justify-between gap-2">
        <span className="num text-[10px] text-text3">
          Created {formatDateTime(profile.created_at_ms)}
        </span>
        <Button
          variant="primary"
          loading={pending}
          disabled={blocked && !pending}
          onClick={() => onPlay(profile)}
          leftIcon={<Play className="size-4" />}
          rightIcon={<ArrowRight className="size-4" />}
        >
          {isActive ? 'Resume' : 'Play'}
        </Button>
      </div>
    </article>
  )
}

export function NewProfileCard({
  disabled,
  activeSession,
  onClick,
}: {
  disabled: boolean
  activeSession: boolean
  onClick: () => void
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      title={
        activeSession
          ? 'End the active session or switch profiles before creating a new profile.'
          : 'Create a new trader profile'
      }
      className={cn(
        'group flex min-h-[224px] flex-col items-center justify-center gap-3 rounded-panel border border-dashed p-5 text-center transition-all',
        disabled
          ? 'cursor-not-allowed border-line bg-surface/30 opacity-55'
          : 'border-cyan/35 bg-cyan/[0.025] hover:-translate-y-0.5 hover:border-cyan/60 hover:bg-cyan/[0.05] hover:shadow-pop',
      )}
    >
      <span
        className={cn(
          'flex size-14 items-center justify-center rounded-full border transition-colors',
          disabled
            ? 'border-line bg-raised text-text3'
            : 'border-cyan/35 bg-cyan/10 text-cyan group-hover:bg-cyan/15',
        )}
      >
        <Plus className="size-6" aria-hidden />
      </span>
      <span>
        <span className="block font-display text-sm font-semibold text-text">New profile</span>
        <span className="mt-1 block max-w-[220px] text-[11px] leading-relaxed text-text3">
          {activeSession
            ? 'End the active session first — only one profile can play at a time.'
            : 'Pick a name, avatar color and difficulty from Casual to Hardcore.'}
        </span>
      </span>
    </button>
  )
}
