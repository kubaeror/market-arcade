import { useMemo, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import {
  KeyRound,
  LogOut,
  Plus,
  RefreshCw,
  ShieldCheck,
  UserRound,
} from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type { ActiveProfileSummary, ProfileSummary, SelectSessionResponse } from '../../api/types'
import {
  useBootstrap,
  useCreateProfile,
  useLeaveSession,
  useProfiles,
  useSelectSession,
} from '../../hooks/queries'
import { formatUsd } from '../../lib/format'
import { removeString, writeString } from '../../lib/storage'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { Skeleton } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState, InlineError } from '../../components/ui/States'
import { useToast } from '../../components/ui/ToastContext'
import { NewProfileModal, type NewProfilePayload } from './NewProfileModal'
import { OperatorKeyModal } from './OperatorKeyModal'
import { PickerHero } from './PickerHero'
import { NewProfileCard, ProfileCard } from './ProfileCard'
import { SwitchProfileModal } from './SwitchProfileModal'

export function ProfilePickerPage() {
  const navigate = useNavigate()
  const toast = useToast()
  const bootstrap = useBootstrap()
  const profiles = useProfiles()
  const selectSession = useSelectSession()
  const createProfile = useCreateProfile()
  const leaveSession = useLeaveSession()

  const [pendingId, setPendingId] = useState<string | null>(null)
  const [playError, setPlayError] = useState<unknown>(null)
  const [newOpen, setNewOpen] = useState(false)
  const [switchState, setSwitchState] = useState<{
    target: ProfileSummary
    active: ActiveProfileSummary | null
    error: string | null
  } | null>(null)
  const [operatorOpen, setOperatorOpen] = useState(false)

  const activeSession = profiles.data
    ? profiles.data.active_session
    : (bootstrap.data?.active_session ?? null)
  const profileItems = useMemo(() => profiles.data?.items ?? [], [profiles.data?.items])

  const activeProfileSummary = useMemo<ActiveProfileSummary | null>(() => {
    if (!activeSession) {
      return null
    }
    const match = profileItems.find((profile) => profile.id === activeSession.profile_id)
    if (match) {
      return { id: match.id, name: match.name, avatar: match.avatar, difficulty: match.difficulty }
    }
    return {
      id: activeSession.profile_id,
      name: activeSession.profile_name,
      avatar: { initials: activeSession.profile_name.slice(0, 2).toUpperCase(), color: '#2e5d8f' },
      difficulty: 'standard',
    }
  }, [activeSession, profileItems])

  const onSelectSuccess = (data: SelectSessionResponse) => {
    setPendingId(null)
    setSwitchState(null)
    setPlayError(null)
    const profileId = data.profile.id
    // A select response always includes a zero-tick offline summary; only flag
    // the Offline Report when catch-up actually replayed ticks (or is deferred)
    // so a first visit never stacks the report on top of the onboarding modal.
    const replayedTicks = data.offline_report?.ticks ?? 0
    if (data.offline_report_pending) {
      writeString(`vault_report_pending_${profileId}`, 'pending', 'session')
    } else if (replayedTicks > 0) {
      writeString(`vault_report_pending_${profileId}`, 'ready', 'session')
    } else {
      removeString(`vault_report_pending_${profileId}`, 'session')
    }
    navigate('/market')
  }

  const selectErr = (error: unknown, target: ProfileSummary, isSwitch: boolean) => {
    setPendingId(null)
    if (isApiError(error) && error.code === 'session_active') {
      const activeFromError =
        error.extra<ActiveProfileSummary>('active_profile') ?? activeProfileSummary
      setSwitchState({ target, active: activeFromError, error: isSwitch ? error.message : null })
      return
    }
    if (isSwitch) {
      setSwitchState((current) =>
        current ? { ...current, error: errorMessage(error) } : current,
      )
    } else {
      setPlayError(error)
      toast.error(errorMessage(error), 'Could not start session')
    }
  }

  const play = (profile: ProfileSummary) => {
    if (pendingId || selectSession.isPending) {
      return
    }
    setPlayError(null)
    setPendingId(profile.id)
    selectSession.mutate(
      { profileId: profile.id, replace: false },
      {
        onSuccess: onSelectSuccess,
        onError: (error) => selectErr(error, profile, false),
      },
    )
  }

  const confirmSwitch = () => {
    if (!switchState || selectSession.isPending) {
      return
    }
    const target = switchState.target
    setPendingId(target.id)
    selectSession.mutate(
      { profileId: target.id, replace: true },
      {
        onSuccess: onSelectSuccess,
        onError: (error) => selectErr(error, target, true),
      },
    )
  }

  const handleCreate = (payload: NewProfilePayload) => {
    if (createProfile.isPending || selectSession.isPending) {
      return
    }
    createProfile.mutate(payload, {
      onSuccess: (data) => {
        setNewOpen(false)
        setPendingId(data.profile.id)
        selectSession.mutate(
          { profileId: data.profile.id, replace: false },
          {
            onSuccess: onSelectSuccess,
            onError: (error) => {
              if (isApiError(error) && error.code === 'session_active') {
                setSwitchState({
                  target: data.profile,
                  active: error.extra<ActiveProfileSummary>('active_profile') ?? activeProfileSummary,
                  error: null,
                })
              } else {
                setPendingId(null)
                toast.error(errorMessage(error), 'Profile created, but session could not start')
              }
            },
          },
        )
      },
    })
  }

  const handleLeave = () => {
    leaveSession.mutate(undefined, {
      onSuccess: () => {
        toast.info('Active session ended. The world is paused at x1.', 'Left session')
        setPlayError(null)
      },
      onError: (error) => {
        toast.error(
          isApiError(error) && error.status === 401
            ? 'That session belongs to another browser. Select its profile to end it.'
            : errorMessage(error),
          'Could not end session',
        )
      },
    })
  }

  const storeOperatorKey = (key: string) => {
    writeString('vault_operator_key', key, 'session')
    setOperatorOpen(false)
    navigate('/operator')
  }

  const serverDown =
    (profiles.isError && !profiles.data) || (bootstrap.isError && !bootstrap.data)
  const selectPending = selectSession.isPending && pendingId != null
  const difficulties = bootstrap.data?.difficulties ?? []
  const startingBalancesCopy =
    difficulties.length > 0
      ? `Create your first profile to enter the world. ${difficulties
          .map(
            (entry) =>
              `${entry.name} starts with ${formatUsd(entry.starting_market_cents)} Market and ${formatUsd(entry.starting_vault_cents)} Vault.`,
          )
          .join(' ')}`
      : 'Create your first profile to enter the world. Each difficulty starts with its own Market and Vault balances.'

  return (
    <div className="min-h-screen">
      <header className="mx-auto flex max-w-[1320px] items-center justify-between gap-4 px-4 py-5 lg:px-8">
        <div className="flex items-center gap-2.5">
          <span className="flex size-10 items-center justify-center rounded-xl border border-gold/35 bg-gradient-to-br from-[#1b2029] to-[#0b0e12] shadow-[0_0_24px_-8px_rgba(245,196,81,0.6)]">
            <img src="/vault-mark.svg" alt="" className="size-8" />
          </span>
          <span className="leading-none">
            <span className="block font-display text-xl font-bold tracking-tight">
              VAULT<span className="text-gold">730</span>
            </span>
            <span className="mt-0.5 block text-[9px] tracking-[0.2em] text-text3 uppercase">
              Private skin economy sandbox
            </span>
          </span>
        </div>
        <div className="flex items-center gap-2">
          {activeSession && (
            <Badge tone="gold" dot className="hidden sm:inline-flex">
              Session live · {activeSession.profile_name}
            </Badge>
          )}
          <Button
            variant="ghost"
            size="sm"
            leftIcon={<KeyRound className="size-3.5" />}
            onClick={() => setOperatorOpen(true)}
          >
            Operator access
          </Button>
        </div>
      </header>

      <main className="mx-auto max-w-[1320px] px-4 pb-16 lg:px-8">
        <PickerHero bootstrap={bootstrap.data} loading={bootstrap.isLoading} />

        {serverDown ? (
          <div className="mt-8">
            <ErrorState
              error={profiles.error ?? bootstrap.error}
              title="The VAULT730 server is unavailable"
              onRetry={() => {
                void profiles.refetch()
                void bootstrap.refetch()
              }}
            />
          </div>
        ) : (
          <section className="mt-8" aria-labelledby="profiles-heading">
            <div className="mb-4 flex flex-wrap items-end justify-between gap-3">
              <div>
                <p className="micro-label text-text3">Local profiles</p>
                <h2
                  id="profiles-heading"
                  className="mt-1 font-display text-2xl font-bold tracking-tight"
                >
                  Choose your trader
                </h2>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                {profiles.isFetching && (
                  <span className="inline-flex items-center gap-1.5 text-[11px] text-text3">
                    <RefreshCw className="size-3.5 animate-spin" aria-hidden /> Refreshing…
                  </span>
                )}
                {activeSession ? (
                  <Button
                    variant="secondary"
                    size="sm"
                    loading={leaveSession.isPending}
                    onClick={handleLeave}
                    leftIcon={<LogOut className="size-3.5" />}
                  >
                    End active session ({activeSession.profile_name})
                  </Button>
                ) : (
                  <span className="text-[11px] text-text3">
                    No password — profiles live on this world server.
                  </span>
                )}
              </div>
            </div>

            {activeSession && (
              <div className="mb-4 flex flex-wrap items-center gap-3 rounded-card border border-gold/25 bg-gold/[0.05] px-4 py-3 text-xs">
                <span className="flex size-8 items-center justify-center rounded-full border border-gold/35 bg-gold/10 text-gold">
                  <ShieldCheck className="size-4" aria-hidden />
                </span>
                <div className="min-w-0 flex-1">
                  <p className="font-medium text-text">
                    {activeSession.profile_name} is currently playing in this world
                  </p>
                  <p className="text-[11px] text-text3">
                    One session at a time. Selecting another profile asks before ending this session;
                    New profile is available after the session ends.
                  </p>
                </div>
                <Badge tone="gold">x{activeSession.speed}</Badge>
              </div>
            )}

            {profiles.isError && profiles.data && (
              <div className="mb-4">
                <InlineError error={profiles.error} onRetry={() => void profiles.refetch()} />
              </div>
            )}
            {playError != null && (
              <div className="mb-4">
                <InlineError error={playError} onRetry={() => setPlayError(null)} />
              </div>
            )}

            {profiles.isLoading ? (
              <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
                {Array.from({ length: 3 }).map((_, index) => (
                  <Skeleton key={index} className="h-52 w-full rounded-panel" />
                ))}
              </div>
            ) : profileItems.length === 0 ? (
              <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
                <EmptyState
                  className="sm:col-span-2 xl:col-span-2"
                  icon={<UserRound className="size-5" />}
                  title="No trader profiles yet"
                  description={startingBalancesCopy}
                  action={
                    <Button
                      variant="primary"
                      onClick={() => setNewOpen(true)}
                      disabled={Boolean(activeSession) || !bootstrap.data}
                      leftIcon={<Plus className="size-4" />}
                    >
                      Create profile
                    </Button>
                  }
                />
                <NewProfileCard
                  disabled={Boolean(activeSession) || !bootstrap.data}
                  activeSession={Boolean(activeSession)}
                  onClick={() => setNewOpen(true)}
                />
              </div>
            ) : (
              <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
                {profileItems.map((profile) => {
                  const isActive = activeSession?.profile_id === profile.id
                  const pending = pendingId === profile.id && selectSession.isPending
                  return (
                    <ProfileCard
                      key={profile.id}
                      profile={profile}
                      isActive={isActive}
                      pending={pending}
                      blocked={selectPending && !pending}
                      onPlay={play}
                    />
                  )
                })}
                <NewProfileCard
                  disabled={Boolean(activeSession) || !bootstrap.data}
                  activeSession={Boolean(activeSession)}
                  onClick={() => setNewOpen(true)}
                />
              </div>
            )}
          </section>
        )}
      </main>

      <footer className="border-t border-line px-4 py-6 lg:px-8">
        <p className="mx-auto max-w-[1320px] text-[11px] leading-relaxed text-text3">
          VAULT730 is a private, non-commercial fan project with no affiliation with Valve or
          CS.MONEY. Item names and imagery © Valve. Catalog data by ByMykel/CSGO-API (MIT). “Steam
          Price” is a simulated reference price, not the Steam Community Market price. No real money,
          no real trades — every amount shown is simulated.
        </p>
      </footer>

      <NewProfileModal
        open={newOpen}
        bootstrap={bootstrap.data}
        loading={createProfile.isPending || (selectSession.isPending && newOpen)}
        error={createProfile.error}
        onClose={() => {
          if (!createProfile.isPending) {
            setNewOpen(false)
            createProfile.reset()
          }
        }}
        onSubmit={handleCreate}
      />

      <SwitchProfileModal
        open={switchState != null}
        target={switchState?.target ?? null}
        active={switchState?.active ?? null}
        loading={selectSession.isPending}
        errorMessage={switchState?.error ?? null}
        onClose={() => {
          if (!selectSession.isPending) {
            setSwitchState(null)
          }
        }}
        onConfirm={confirmSwitch}
      />

      <OperatorKeyModal
        open={operatorOpen}
        onClose={() => setOperatorOpen(false)}
        onStore={storeOperatorKey}
      />
    </div>
  )
}
