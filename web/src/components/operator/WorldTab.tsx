import { Link } from 'react-router-dom'
import { Globe2, ShieldAlert } from 'lucide-react'

import type { useOperatorWorld } from '../../hooks/operatorQueries'
import { cn } from '../../lib/cn'
import {
  formatDateTime,
  formatDuration,
  formatQty,
  formatWorldTime,
} from '../../lib/format'
import { SkeletonRows } from '../ui/Skeleton'
import { ErrorState } from '../ui/States'

export function WorldTab({ query }: { query: ReturnType<typeof useOperatorWorld> }) {
  const world = query.data
  if (query.isLoading && !world) {
    return (
      <div className="panel-surface p-4">
        <SkeletonRows rows={8} label="Loading world status…" />
      </div>
    )
  }
  if (query.isError && !world) {
    return (
      <ErrorState
        error={query.error}
        title="World summary unavailable"
        onRetry={() => void query.refetch()}
      />
    )
  }
  if (!world) return null
  return (
    <div className="space-y-4">
      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <WorldKpi label="Revision" value={formatQty(world.revision)} mono />
        <WorldKpi label="Seed" value={formatQty(world.seed)} mono />
        <WorldKpi label="World time" value={formatWorldTime(world.world_time_ms)} />
        <WorldKpi label="Ticks processed" value={formatQty(world.ticks_processed)} mono />
        <WorldKpi label="Active profiles" value={`${world.active_profile_count} / ${world.profile_count}`} />
        <WorldKpi label="Retired profiles" value={String(world.retired_profile_count)} />
        <WorldKpi label="Voucher codes" value={`${world.active_code_count} active / ${world.code_count}`} />
        <WorldKpi label="Ledger entries retained" value={formatQty(world.ledger_entries)} />
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        <section className="panel-surface overflow-hidden">
          <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
            <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender-dim">
              <Globe2 className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Session &amp; clock</h2>
              <p className="text-[11px] text-text3">Single active session state and catch-up info</p>
            </div>
          </header>
          <dl className="space-y-2 p-4 text-xs">
            <InfoRow label="Schema version" value={String(world.schema_version)} />
            <InfoRow label="Catalog version" value={world.catalog_version} />
            <InfoRow label="Content version" value={world.content_version} />
            <InfoRow label="Created at" value={formatDateTime(world.created_at_ms)} />
            <InfoRow label="Server time" value={formatDateTime(world.server_time_ms)} />
            <InfoRow
              label="Active session"
              value={
                world.active_session
                  ? `${world.active_session.profile_name} (${world.active_session.profile_id}) · x${world.active_session.speed}${world.active_session.catching_up ? ' · catching up' : ''}`
                  : 'None — world paused at x1'
              }
            />
            <InfoRow
              label="Session ended at"
              value={world.session_ended_at_ms ? formatDateTime(world.session_ended_at_ms) : '—'}
            />
            <InfoRow
              label="Last catch-up"
              value={
                world.last_catchup
                  ? `${formatQty(world.last_catchup.ticks)} ticks · ${formatDuration(world.last_catchup.game_ms)} game time · ${formatDateTime(world.last_catchup.completed_at_ms)}`
                  : 'None yet'
              }
            />
          </dl>
        </section>

        <section className="panel-surface overflow-hidden">
          <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
            <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender">
              <ShieldAlert className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Operator notes</h2>
              <p className="text-[11px] text-text3">Operational guardrails for this world</p>
            </div>
          </header>
          <div className="space-y-2.5 p-4 text-[11px] leading-relaxed text-text2">
            <p>
              The world is a single PostgreSQL-backed JSONB snapshot. Operator mutations persist
              immediately and broadcast revision or session events over SSE.
            </p>
            <p>
              Retiring a profile soft-deletes it: active session ends, open orders/offers/ads are
              cancelled with escrow released, and the profile leaves the picker and rankings while
              its ledger, journal and history stay under its stable id.
            </p>
            <p>
              World reset replaces the entire snapshot with a fresh world (new seed unless supplied)
              and discards all active sessions. It is intended for dev/test resets.
            </p>
            <p className="flex flex-wrap items-center gap-2">
              <Link to="/profiles" className="text-lavender-dim hover:underline">
                Profile picker
              </Link>
              <span className="text-text3">·</span>
              <Link to="/news" className="text-lavender-dim hover:underline">
                World newsroom
              </Link>
            </p>
          </div>
        </section>
      </div>
    </div>
  )
}

function WorldKpi({
  label,
  value,
  mono = false,
}: {
  label: string
  value: string
  mono?: boolean
}) {
  return (
    <div className="card-surface p-3.5">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p className={cn('mt-1 text-sm font-semibold text-text', mono && 'num')}>{value}</p>
    </div>
  )
}

function InfoRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-wrap items-baseline justify-between gap-2 border-b border-line/60 pb-1.5 last:border-0">
      <dt className="text-text3">{label}</dt>
      <dd className="num max-w-[65%] text-right font-medium text-text">{value}</dd>
    </div>
  )
}
