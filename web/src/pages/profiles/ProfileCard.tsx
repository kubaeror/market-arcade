import { ArrowRight, Play, Plus } from 'lucide-react'

import type { ProfileSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { difficultyLabel } from '../../lib/enumLabels'
import { formatDateTime, formatUsd } from '../../lib/format'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'

function difficultyTone(difficulty: ProfileSummary['difficulty']) {
  return difficulty === 'casual' ? 'profit' : difficulty === 'hardcore' ? 'loss' : 'brand'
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
        'group relative flex flex-col overflow-hidden rounded-card border bg-surface p-4 shadow-card transition-all duration-200 hover:-translate-y-0.5 hover:shadow-pop',
        isActive ? 'border-purple/55' : 'border-line hover:border-line-strong',
      )}
    >
      {isActive && (
        <div
          className="pointer-events-none absolute inset-x-0 top-0 h-px bg-gradient-to-r from-transparent via-lavender-dim to-transparent"
          aria-hidden
        />
      )}
      <div className="flex items-start gap-3">
        <span
          className="relative flex size-12 shrink-0 items-center justify-center rounded-full text-base font-bold text-white shadow-pop"
          style={{ backgroundColor: profile.avatar.color }}
          aria-hidden
        >
          {profile.avatar.initials}
          {isActive && (
            <span className="absolute -right-0.5 -bottom-0.5 flex size-4 items-center justify-center rounded-full border-2 border-surface bg-mint">
              <span className="size-1.5 animate-pulse-soft rounded-full bg-[#100f14]" />
            </span>
          )}
        </span>
        <div className="min-w-0 flex-1">
          <h3 className="truncate text-[15px] font-bold tracking-tight text-white">
            {profile.name}
          </h3>
          <div className="mt-1 flex flex-wrap items-center gap-1.5">
            <Badge tone={difficultyTone(profile.difficulty)}>
              {difficultyLabel(profile.difficulty)}
            </Badge>
            {isActive && (
              <Badge tone="mint" dot>
                Session live
              </Badge>
            )}
          </div>
        </div>
      </div>

      <dl className="mt-3 grid grid-cols-2 gap-2">
        <div className="rounded-lg border border-line bg-canvas/45 px-2.5 py-2">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">Net worth</dt>
          <dd className="num mt-0.5 text-sm font-semibold text-lavender">
            {formatUsd(profile.net_worth_cents)}
          </dd>
        </div>
        <div className="rounded-lg border border-line bg-canvas/45 px-2.5 py-2">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">Last active</dt>
          <dd className="mt-0.5 truncate text-[11px] text-text2">
            {profile.last_played_at_ms ? formatDateTime(profile.last_played_at_ms) : 'Never played'}
          </dd>
        </div>
      </dl>

      <div className="mt-3 flex items-center justify-between gap-2">
        <span className="num truncate text-[10px] text-text3">
          Created {formatDateTime(profile.created_at_ms)}
        </span>
        <Button
          variant="primary"
          size="sm"
          loading={pending}
          disabled={blocked && !pending}
          onClick={() => onPlay(profile)}
          leftIcon={<Play className="size-3.5" />}
          rightIcon={<ArrowRight className="size-3.5" />}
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
        'group flex min-h-[168px] flex-col items-center justify-center gap-2.5 rounded-card border border-dashed p-4 text-center transition-all',
        disabled
          ? 'cursor-not-allowed border-line bg-surface/35 opacity-55'
          : 'border-purple/40 bg-purple/[0.06] hover:-translate-y-0.5 hover:border-purple/65 hover:bg-purple/[0.1] hover:shadow-pop',
      )}
    >
      <span
        className={cn(
          'flex size-11 items-center justify-center rounded-full border transition-colors',
          disabled
            ? 'border-line bg-raised text-text3'
            : 'border-purple/40 bg-purple/15 text-lavender group-hover:bg-purple/25',
        )}
      >
        <Plus className="size-5" aria-hidden />
      </span>
      <span>
        <span className="block text-sm font-semibold text-white">New profile</span>
        <span className="mt-1 block max-w-[220px] text-[11px] leading-relaxed text-text3">
          {activeSession
            ? 'End the active session first — only one profile can play at a time.'
            : 'Pick a name, avatar colour and difficulty from Casual to Hardcore.'}
        </span>
      </span>
    </button>
  )
}
