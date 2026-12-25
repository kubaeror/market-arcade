import { KeyRound, LogOut, Plus, RefreshCw, ShieldCheck, UserRound } from 'lucide-react'

import type { ProfileSummary } from '../../api/types'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { Skeleton } from '../../components/ui/Skeleton'
import { EmptyState, InlineError } from '../../components/ui/States'
import { NewProfileCard, ProfileCard } from './ProfileCard'

export interface TraderPickerSectionProps {
  profileItems: ProfileSummary[]
  activeSession: {
    profile_id: string
    profile_name: string
    speed: number
  } | null
  isLoading: boolean
  isFetching: boolean
  isError: boolean
  error: unknown
  pendingId: string | null
  selectPending: boolean
  playError: unknown
  startingBalancesCopy: string
  leavePending: boolean
  canCreate: boolean
  onRetry: () => void
  onDismissPlayError: () => void
  onLeave: () => void
  onOpenNew: () => void
  onOpenOperator: () => void
  onPlay: (profile: ProfileSummary) => void
}

/** Compact "Choose your trader" profile picker embedded in the storefront landing. */
export function TraderPickerSection({
  profileItems,
  activeSession,
  isLoading,
  isFetching,
  isError,
  error,
  pendingId,
  selectPending,
  playError,
  startingBalancesCopy,
  leavePending,
  canCreate,
  onRetry,
  onDismissPlayError,
  onLeave,
  onOpenNew,
  onOpenOperator,
  onPlay,
}: TraderPickerSectionProps) {
  return (
    <section id="profiles" className="scroll-mt-20" aria-labelledby="profiles-heading">
      <div className="mb-4 flex flex-wrap items-end justify-between gap-3">
        <div>
          <p className="micro-label text-text3">Local profiles</p>
          <h2 id="profiles-heading" className="mt-1 text-[24px] font-bold tracking-tight text-white">
            Choose your trader
          </h2>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {isFetching && (
            <span className="inline-flex items-center gap-1.5 text-[11px] text-text3">
              <RefreshCw className="size-3.5 animate-spin" aria-hidden /> Refreshing…
            </span>
          )}
          {activeSession ? (
            <Button
              variant="secondary"
              size="sm"
              loading={leavePending}
              onClick={onLeave}
              leftIcon={<LogOut className="size-3.5" />}
            >
              End active session ({activeSession.profile_name})
            </Button>
          ) : (
            <span className="inline-flex items-center gap-1.5 text-[11px] text-text3">
              <KeyRound className="size-3" aria-hidden /> No password — profiles live on this world
              server.
            </span>
          )}
          <Button
            variant="ghost"
            size="sm"
            leftIcon={<KeyRound className="size-3.5" />}
            onClick={onOpenOperator}
          >
            Operator access
          </Button>
        </div>
      </div>

      {activeSession && (
        <div className="mb-4 flex flex-wrap items-center gap-3 rounded-card border border-purple/30 bg-purple/[0.07] px-4 py-3 text-xs">
          <span className="flex size-8 items-center justify-center rounded-full border border-purple/40 bg-purple/15 text-lavender">
            <ShieldCheck className="size-4" aria-hidden />
          </span>
          <div className="min-w-0 flex-1">
            <p className="font-medium text-white">
              {activeSession.profile_name} is currently playing in this world
            </p>
            <p className="text-[11px] text-text3">
              One session at a time. Selecting another profile asks before ending this session; New
              profile is available after the session ends.
            </p>
          </div>
          <Badge tone="lavender">x{activeSession.speed}</Badge>
        </div>
      )}

      {isError && profileItems.length > 0 && (
        <div className="mb-4">
          <InlineError error={error} onRetry={onRetry} />
        </div>
      )}
      {playError != null && (
        <div className="mb-4">
          <InlineError error={playError} onRetry={onDismissPlayError} />
        </div>
      )}

      {isLoading ? (
        <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
          {Array.from({ length: 3 }).map((_, index) => (
            <Skeleton key={index} className="h-44 w-full rounded-card" />
          ))}
        </div>
      ) : profileItems.length === 0 ? (
        <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
          <EmptyState
            className="sm:col-span-2"
            icon={<UserRound className="size-5" />}
            title="No trader profiles yet"
            description={startingBalancesCopy}
            action={
              <Button
                variant="primary"
                onClick={onOpenNew}
                disabled={!canCreate}
                leftIcon={<Plus className="size-4" />}
              >
                Create profile
              </Button>
            }
          />
          <NewProfileCard
            disabled={!canCreate}
            activeSession={Boolean(activeSession)}
            onClick={onOpenNew}
          />
        </div>
      ) : (
        <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
          {profileItems.map((profile) => {
            const isActive = activeSession?.profile_id === profile.id
            const pending = pendingId === profile.id && selectPending
            return (
              <ProfileCard
                key={profile.id}
                profile={profile}
                isActive={isActive}
                pending={pending}
                blocked={selectPending && !pending}
                onPlay={onPlay}
              />
            )
          })}
          <NewProfileCard
            disabled={!canCreate}
            activeSession={Boolean(activeSession)}
            onClick={onOpenNew}
          />
        </div>
      )}
    </section>
  )
}
