import { useMemo, useState } from 'react'

import { errorMessage } from '../../api/client'
import { useLeague, useLeagueJoin, useLeagueLeave } from '../../hooks/portfolioQueries'
import { useMe } from '../../hooks/queries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { SkeletonRows } from '../ui/Skeleton'
import { ErrorState } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { LeagueJoinedView } from './league/LeagueJoinedView'
import { LeagueUnjoinedView } from './league/LeagueUnjoinedView'

export function LeagueTab() {
  const leagueQuery = useLeague(true)
  const meQuery = useMe(true)
  const joinMutation = useLeagueJoin()
  const leaveMutation = useLeagueLeave()
  const worldNow = useWorldNow()
  const toast = useToast()
  const [confirmJoin, setConfirmJoin] = useState(false)
  const [confirmLeave, setConfirmLeave] = useState(false)

  const league = leagueQuery.data
  const membership = league?.membership ?? null
  const joined = Boolean(league?.joined && membership)
  const profileId = meQuery.data?.id

  const division = useMemo(
    () =>
      league?.divisions.find((entry) => entry.id === membership?.division_id) ??
      league?.divisions.find((entry) => entry.id === 'bronze') ??
      league?.divisions[0],
    [league?.divisions, membership?.division_id],
  )
  const currentTable = useMemo(
    () =>
      membership
        ? (league?.current_tables ?? []).find((table) => table.division_id === membership.division_id) ?? null
        : null,
    [league?.current_tables, membership],
  )
  const lastSettled = useMemo(() => {
    if (!membership || !league?.last_settled_week) return null
    return league.last_settled_week.divisions[membership.division_id] ?? null
  }, [league?.last_settled_week, membership])
  const completedSeasons = useMemo(
    () => (league?.seasons ?? []).filter((season) => season.completed).slice().reverse(),
    [league?.seasons],
  )

  const join = () => {
    joinMutation.mutate(undefined, {
      onSuccess: (data) => {
        toast.success(
          `Joined the league in ${data.membership.division_name}. Your first week starts immediately.`,
          'League joined',
        )
        setConfirmJoin(false)
      },
      onError: (err) => {
        toast.error(errorMessage(err), 'Could not join league')
        setConfirmJoin(false)
      },
    })
  }

  const leave = () => {
    leaveMutation.mutate(undefined, {
      onSuccess: () => {
        toast.info(
          'Left the league. Mid-week leave is unranked with no penalty; you can rejoin any time.',
          'League left',
        )
        setConfirmLeave(false)
      },
      onError: (err) => {
        toast.error(errorMessage(err), 'Could not leave league')
        setConfirmLeave(false)
      },
    })
  }

  if (leagueQuery.isLoading && !league) {
    return (
      <div className="panel-surface p-4">
        <SkeletonRows rows={8} label="Loading league…" />
      </div>
    )
  }
  if (leagueQuery.isError && !league) {
    return (
      <ErrorState
        error={leagueQuery.error}
        title="League unavailable"
        onRetry={() => void leagueQuery.refetch()}
      />
    )
  }
  if (!league) {
    return null
  }

  if (!joined || !membership) {
    return (
      <>
        <LeagueUnjoinedView league={league} onJoinClick={() => setConfirmJoin(true)} />
        <ConfirmDialog
          open={confirmJoin}
          onClose={() => setConfirmJoin(false)}
          onConfirm={join}
          title="Join the Trader League?"
          description="You will enter the division matched to your current net worth tier. Weekly settlement runs at every game-week boundary; leaving mid-week is unranked with no penalty."
          confirmLabel="Join league"
          loading={joinMutation.isPending}
        >
          <div className="rounded-card border border-line bg-bg/45 p-3 text-[11px] leading-relaxed text-text2">
            External inflows are excluded from League Score, so voucher codes and cash rewards never
            inflate your rank. Rewards are cosmetic titles, badges and optional Armory Credits.
          </div>
        </ConfirmDialog>
      </>
    )
  }

  const myRow = currentTable?.rows.find((row) => row.participant_id === profileId) ?? null
  const rank = myRow?.rank ?? membership.current_row?.rank ?? null

  return (
    <>
      <LeagueJoinedView
        league={league}
        membership={membership}
        profileId={profileId}
        worldNow={worldNow}
        division={division}
        currentTable={currentTable}
        lastSettled={lastSettled}
        completedSeasons={completedSeasons}
        rank={rank}
        onLeaveClick={() => setConfirmLeave(true)}
      />
      <ConfirmDialog
        open={confirmLeave}
        onClose={() => setConfirmLeave(false)}
        onConfirm={leave}
        title="Leave the Trader League?"
        description="Leaving mid-week marks you Unranked for this week with no penalty. Your trophies and season history stay on your profile, and you can rejoin later."
        confirmLabel="Leave league"
        variant="danger"
        loading={leaveMutation.isPending}
      />
    </>
  )
}
