import { useState } from 'react'
import { RefreshCw, UserX, Users } from 'lucide-react'

import { errorMessage } from '../../api/client'
import type { OperatorProfileView } from '../../api/types'
import { useOperatorRetireProfile, useOperatorProfiles } from '../../hooks/operatorQueries'
import { cn } from '../../lib/cn'
import { formatDateTime, formatUsd, humanizeKey } from '../../lib/format'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { useToast } from '../ui/ToastContext'

export function ProfilesTab({
  operatorKey,
  profilesQuery,
}: {
  operatorKey: string
  profilesQuery: ReturnType<typeof useOperatorProfiles>
}) {
  const toast = useToast()
  const retireMutation = useOperatorRetireProfile(operatorKey)
  const [retireTarget, setRetireTarget] = useState<OperatorProfileView | null>(null)
  const profiles = profilesQuery.data?.items ?? []

  const confirmRetire = () => {
    if (!retireTarget) return
    const target = retireTarget
    retireMutation.mutate(target.id, {
      onSuccess: (data) => {
        toast.info(
          `${data.profile.name} retired${data.session_ended ? ' — active session ended and world paused at x1' : ''}. History stays under ${data.profile.id}; the name is reusable.`,
          'Profile retired',
        )
        setRetireTarget(null)
      },
      onError: (err) => {
        toast.error(errorMessage(err), 'Could not retire profile')
        setRetireTarget(null)
      },
    })
  }

  return (
    <section className="panel-surface overflow-hidden">
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
        <div className="flex items-center gap-2.5">
          <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender-dim">
            <Users className="size-4" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-sm font-semibold text-text">
              Profiles {profilesQuery.data ? `(${profilesQuery.data.total})` : ''}
            </h2>
            <p className="text-[11px] text-text3">
              All profiles including retired ones · retiring soft-deletes and ends any active session
            </p>
          </div>
        </div>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => void profilesQuery.refetch()}
          loading={profilesQuery.isFetching}
          leftIcon={<RefreshCw className="size-3.5" />}
        >
          Refresh
        </Button>
      </header>
      {profilesQuery.isLoading && !profilesQuery.data ? (
        <div className="p-4">
          <SkeletonRows rows={6} label="Loading…" />
        </div>
      ) : profilesQuery.isError && !profilesQuery.data ? (
        <div className="p-4">
          <ErrorState
            error={profilesQuery.error}
            title="Profiles unavailable"
            onRetry={() => void profilesQuery.refetch()}
            compact
          />
        </div>
      ) : profiles.length === 0 ? (
        <div className="p-4">
          <EmptyState
            icon={<Users className="size-5" />}
            title="No profiles in this world"
            description="Create a profile from the profile picker to get started."
          />
        </div>
      ) : (
        <Table>
          <THead>
            <TR>
              <TH>Profile</TH>
              <TH>Difficulty</TH>
              <TH>State</TH>
              <TH className="text-right">Market</TH>
              <TH className="text-right">Vault</TH>
              <TH className="text-right">Escrow</TH>
              <TH className="text-right">Net worth</TH>
              <TH>Created / last played</TH>
              <TH />
            </TR>
          </THead>
          <TBody>
            {profiles.map((profile) => (
              <TR key={profile.id} className={cn(profile.retired && 'opacity-60')}>
                <TD>
                  <div className="flex items-center gap-2.5">
                    <Avatar
                      initials={profile.avatar.initials}
                      color={profile.avatar.color}
                      size="sm"
                      label={`${profile.name} avatar`}
                    />
                    <div className="min-w-0">
                      <p className="truncate font-display text-xs font-semibold text-text">
                        {profile.name}
                      </p>
                      <p className="num text-[10px] text-text3">{profile.id}</p>
                    </div>
                  </div>
                </TD>
                <TD>
                  <Badge tone="lavender-dim">{humanizeKey(profile.difficulty)}</Badge>
                </TD>
                <TD>
                  <div className="flex flex-wrap items-center gap-1">
                    {profile.retired ? (
                      <Badge tone="loss">Retired</Badge>
                    ) : (
                      <Badge tone="profit">Active</Badge>
                    )}
                    {profile.is_playing && (
                      <Badge tone="lavender" dot>
                        Playing
                      </Badge>
                    )}
                  </div>
                </TD>
                <TD className="num text-right">{formatUsd(profile.balances.market_cents)}</TD>
                <TD className="num text-right">{formatUsd(profile.balances.vault_cents)}</TD>
                <TD className="num text-right text-text3">
                  {formatUsd(profile.escrow.market_cents + profile.escrow.vault_cents)}
                </TD>
                <TD className="num text-right font-medium">{formatUsd(profile.net_worth_cents)}</TD>
                <TD className="num text-[10px] text-text3">
                  <span className="block">{formatDateTime(profile.created_at_ms)}</span>
                  <span className="block">
                    {profile.last_played_at_ms
                      ? `played ${formatDateTime(profile.last_played_at_ms)}`
                      : 'never played'}
                  </span>
                </TD>
                <TD className="text-right">
                  {profile.retired ? (
                    <span className="text-[10px] text-text3">retired</span>
                  ) : (
                    <Button
                      variant="ghost"
                      size="xs"
                      onClick={() => setRetireTarget(profile)}
                      className="text-loss hover:bg-loss/10"
                      leftIcon={<UserX className="size-3" />}
                    >
                      Retire
                    </Button>
                  )}
                </TD>
              </TR>
            ))}
          </TBody>
        </Table>
      )}

      <ConfirmDialog
        open={Boolean(retireTarget)}
        onClose={() => setRetireTarget(null)}
        onConfirm={confirmRetire}
        title={retireTarget ? `Retire ${retireTarget.name}?` : 'Retire profile'}
        description="This soft-deletes the profile. If it is currently playing, the session ends immediately and the world pauses at x1. Open orders, offers, ads and escrow are cancelled; the profile is removed from the picker and rankings, its ledger and history stay under the stable id, and the display name becomes reusable."
        confirmLabel="Retire profile"
        variant="danger"
        loading={retireMutation.isPending}
      >
        {retireTarget?.is_playing && (
          <p className="rounded-card border border-warn/30 bg-warn/[0.06] px-3 py-2 text-[11px] text-warn">
            {retireTarget.name} is currently playing. Retiring will end the active session.
          </p>
        )}
      </ConfirmDialog>
    </section>
  )
}
