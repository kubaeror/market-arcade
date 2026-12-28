import { Link } from 'react-router-dom'
import { Building2, Crown, Landmark, ScrollText, Swords, Users } from 'lucide-react'

import type {
  FactionView,
  LegacyHallEntryView,
  MarketEventView,
  NarrativeArcView,
  SeasonChampionView,
} from '../../api/types'
import { DirectoryTabs } from '../../components/agents/DirectoryTabs'
import { AgentStatusBadge } from '../../components/agents/AgentStatusBadge'
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
import { Badge } from '../../components/ui/Badge'
import { SkeletonRows } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../../components/ui/Table'
import { useLegacyHall, useNarratives } from '../../hooks/directoryQueries'
import { formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'

function trustLabel(trustBps: number | null | undefined): string {
  if (trustBps == null || !Number.isFinite(trustBps)) {
    return '—'
  }
  return `${Math.round((trustBps / 100) * 10) / 10}% trust`
}

function ArcCard({ arc }: { arc: NarrativeArcView }) {
  return (
    <article className="rounded-card border border-line bg-bg/40 px-3 py-2.5 text-[11px]">
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge tone="lavender">Season {arc.season_index + 1}</Badge>
        <span className="font-display text-xs font-semibold text-text">{arc.title}</span>
      </div>
      <p className="mt-1 text-text2">
        Theme: {arc.theme} · Rotation: {arc.rotation}
        {arc.campaign ? ` · ${arc.campaign}` : ''}
      </p>
      <p className="mt-1 text-[11px] leading-relaxed text-text3">{arc.summary}</p>
      {arc.leader_faction_name && (
        <p className="mt-1 text-[10px] text-text3">
          Leading faction: {arc.leader_faction_name}
        </p>
      )}
    </article>
  )
}

function FactionCard({ faction }: { faction: FactionView }) {
  return (
    <article className="rounded-card border border-line bg-bg/40 px-3 py-3 text-[11px]">
      <div className="flex flex-wrap items-center gap-1.5">
        <Users className="size-3.5 text-text3" aria-hidden />
        <h3 className="font-display text-sm font-semibold text-text">{faction.name}</h3>
        <Badge tone="neutral">{humanizeKey(faction.kind)}</Badge>
      </div>
      <p className="mt-1 text-text2">{faction.motto}</p>
      <div className="mt-2 grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-4">
        <div>
          <p className="text-micro tracking-wide text-text3 uppercase">Members</p>
          <p className="num mt-0.5 text-xs font-semibold text-text">{faction.active_member_count}</p>
        </div>
        <div>
          <p className="text-micro tracking-wide text-text3 uppercase">Archived</p>
          <p className="num mt-0.5 text-xs font-semibold text-text">{faction.archived_member_count}</p>
        </div>
        <div>
          <p className="text-micro tracking-wide text-text3 uppercase">Public volume</p>
          <p className="num mt-0.5 text-xs font-semibold text-text">
            {formatUsd(faction.public_volume_cents)}
          </p>
        </div>
        <div>
          <p className="text-micro tracking-wide text-text3 uppercase">Influence</p>
          <p className="num mt-0.5 text-xs font-semibold text-text">
            {(faction.influence_bps / 100).toFixed(1)}%
          </p>
        </div>
      </div>
      <p className="mt-2 text-[10px] leading-relaxed text-text3">
        {faction.member_accounts} separate member account
        {faction.member_accounts === 1 ? '' : 's'} · metadata only, no pooled faction wallet.
      </p>
      {faction.alignment_traits.length > 0 && (
        <div className="mt-2 flex flex-wrap gap-1">
          {faction.alignment_traits.slice(0, 4).map((traitId) => (
            <Badge key={traitId} tone="outline">
              {humanizeKey(traitId)}
            </Badge>
          ))}
        </div>
      )}
    </article>
  )
}

function ChampionCard({ champion }: { champion: SeasonChampionView }) {
  return (
    <article className="rounded-card border border-line bg-bg/40 px-3 py-2.5 text-[11px]">
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge tone="lavender">Season {champion.season_index + 1}</Badge>
        <span className="font-display text-xs font-semibold text-text">{champion.name}</span>
      </div>
      <p className="mt-1 text-text2">
        {champion.season_title || `Season ${champion.season_index + 1}`} · {humanizeKey(champion.division_id)}
      </p>
      <p className="mt-1 text-[10px] text-text3">
        {formatUsd(champion.points_cents)} points
        {champion.rotation ? ` · ${champion.rotation}` : ''}
      </p>
    </article>
  )
}

function EventMarketCard({ event }: { event: MarketEventView }) {
  const targets = event.target_names.length > 0 ? event.target_names : event.targets
  return (
    <article className="rounded-card border border-line bg-bg/40 px-3 py-2.5 text-[11px]">
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge tone="neutral">{humanizeKey(event.family)}</Badge>
        <span className="font-display text-xs font-semibold text-text">{event.name}</span>
        <Badge tone={event.outcome_yes ? 'info' : 'warn'}>
          {event.outcome_yes == null ? humanizeKey(event.status) : event.outcome_yes ? 'YES' : 'NO'}
        </Badge>
      </div>
      <p className="mt-1 text-text2">{event.description}</p>
      <p className="mt-1 text-[10px] text-text3">
        {event.resolved_at_ms != null ? `Resolved ${formatWorldTime(event.resolved_at_ms)}` : `Resolves ${formatWorldTime(event.resolves_at_ms)}`}
        {targets.length > 0 ? ` · ${targets.slice(0, 2).join(', ')}` : ''}
      </p>
    </article>
  )
}

function ArchivedEntryRow({ entry }: { entry: LegacyHallEntryView }) {
  return (
    <TR>
      <TD>
        <div className="min-w-0">
          <Link
            to={`/directory/${encodeURIComponent(entry.firm_id)}`}
            className="block truncate font-display text-xs font-semibold text-text hover:text-lavender-dim"
          >
            {entry.name}
          </Link>
          <p className="max-w-[260px] truncate text-[10px] text-text3">
            {entry.slug || entry.firm_id}
          </p>
          {entry.aliases.length > 0 && (
            <p className="max-w-[260px] truncate text-[10px] text-text3" title={entry.aliases.join(', ')}>
              Formerly {entry.aliases.slice(0, 2).join(', ')}
            </p>
          )}
        </div>
      </TD>
      <TD>
        <div className="flex flex-wrap items-center gap-1">
          <Badge tone="neutral">{humanizeKey(entry.archetype)}</Badge>
          <AgentStatusBadge status={entry.status} />
        </div>
      </TD>
      <TD>
        <span className="text-[11px] text-text2">Career tier {entry.career_tier}</span>
        <span className="block text-[10px] text-text3">
          Rep {entry.reputation} · {trustLabel(entry.trust_bps)}
        </span>
      </TD>
      <TD>
        <p className="num text-[11px] text-text2">
          {entry.public_prints.toLocaleString('en-US')} prints
        </p>
        <p className="num text-[10px] text-text3">
          {formatUsd(entry.public_volume_cents)} volume
        </p>
      </TD>
      <TD>
        <p className="text-[11px] text-text2">{entry.faction_name ?? 'Independent'}</p>
        <p className="text-[10px] text-text3">
          {entry.archived_at_ms > 0 ? formatWorldTime(entry.archived_at_ms) : '—'}
        </p>
      </TD>
      <TD>
        <p className="max-w-[260px] text-[11px] leading-snug text-text2">
          {entry.obituary || 'Archived firm record preserved.'}
        </p>
      </TD>
    </TR>
  )
}

export function LegacyHall() {
  const hallQuery = useLegacyHall()
  const narrativesQuery = useNarratives()
  const hall = hallQuery.data
  const narratives = narrativesQuery.data
  const loading = hallQuery.isLoading && !hall
  const error = hallQuery.isError && !hall
  const disabled = hall?.enabled === false || narratives?.enabled === false
  const entries = hall?.entries ?? []
  const arcs = hall?.seasonal_arcs ?? []
  const obituaries = hall?.obituaries ?? []
  const champions = hall?.season_champions ?? []
  const eventHistory = hall?.narrative_event_history ?? []
  const factions = narratives?.factions ?? []
  const flows = narratives?.inter_faction_flows ?? []
  const empty =
    entries.length === 0 &&
    arcs.length === 0 &&
    obituaries.length === 0 &&
    champions.length === 0 &&
    eventHistory.length === 0 &&
    factions.length === 0 &&
    flows.length === 0

  return (
    <PageShell width="wide">
      <PageHeader
        icon={<ScrollText className="size-5" aria-hidden />}
        eyebrow="Agents & firms"
        title="Legacy hall"
        subtitle="Archived firm records with former public stats, obituaries, seasonal arcs and config-gated faction metadata. Every member keeps a separate account."
        badges={
          hall?.enabled ? (
            <Badge tone="lavender">{entries.length.toLocaleString('en-US')} archived firms</Badge>
          ) : undefined
        }
      />
      <DirectoryTabs active="legacy" />

      <section className="panel-surface overflow-hidden" aria-label="Legacy hall records">
        {loading ? (
          <div className="p-4">
            <SkeletonRows rows={8} label="Loading legacy hall…" />
          </div>
        ) : error ? (
          <div className="p-4">
            <ErrorState
              error={hallQuery.error}
              title="Legacy hall unavailable"
              onRetry={() => void hallQuery.refetch()}
              compact
            />
          </div>
        ) : disabled ? (
          <div className="p-4">
            <EmptyState
              icon={<Landmark className="size-5" />}
              title="Legacy hall disabled"
              description="Narrative and faction metadata is disabled in this world configuration. No narrative state is recorded while disabled."
              action={
                <Link
                  to="/directory"
                  className="font-display text-[11px] font-semibold text-lavender-dim hover:underline"
                >
                  Back to firm directory
                </Link>
              }
            />
          </div>
        ) : empty ? (
          <div className="p-4">
            <EmptyState
              icon={<Building2 className="size-5" />}
              title="No archived firms yet"
              description="Retired and bankrupt firms appear here with preserved public stats, aliases and seasonal narrative arcs once they leave the active roster."
              action={
                <Link
                  to="/directory"
                  className="font-display text-[11px] font-semibold text-lavender-dim hover:underline"
                >
                  Browse active firms
                </Link>
              }
            />
          </div>
        ) : (
          <div className="space-y-5 p-4">
            {arcs.length > 0 && (
              <section aria-label="Seasonal narrative arcs">
                <p className="micro-label mb-2 flex items-center gap-1.5 text-text3">
                  <Crown className="size-3.5" aria-hidden /> Seasonal arcs
                </p>
                <div className="grid gap-2 md:grid-cols-2">
                  {arcs.slice(0, 4).map((arc) => (
                    <ArcCard key={arc.id} arc={arc} />
                  ))}
                </div>
              </section>
            )}

            {champions.length > 0 && (
              <section aria-label="League season champions">
                <p className="micro-label mb-2 flex items-center gap-1.5 text-text3">
                  <Crown className="size-3.5" aria-hidden /> League season champions
                </p>
                <div className="grid gap-2 md:grid-cols-2 xl:grid-cols-3">
                  {champions.slice(0, 6).map((champion) => (
                    <ChampionCard key={`${champion.season_index}-${champion.division_id}`} champion={champion} />
                  ))}
                </div>
              </section>
            )}

            {eventHistory.length > 0 && (
              <section aria-label="Narrative event market history">
                <p className="micro-label mb-2 flex items-center gap-1.5 text-text3">
                  <Landmark className="size-3.5" aria-hidden /> Narrative event markets
                </p>
                <div className="grid gap-2 md:grid-cols-2 xl:grid-cols-3">
                  {eventHistory.slice(0, 6).map((event) => (
                    <EventMarketCard key={event.id} event={event} />
                  ))}
                </div>
              </section>
            )}

            {entries.length > 0 && (
              <section aria-label="Archived firms">
                <p className="micro-label mb-2 flex items-center gap-1.5 text-text3">
                  <Building2 className="size-3.5" aria-hidden /> Archived firms
                </p>
                <div className="overflow-x-auto">
                  <Table>
                    <caption className="sr-only">
                      Archived former firms with preserved public statistics
                    </caption>
                    <THead>
                      <TR>
                        <TH>Firm</TH>
                        <TH>Archetype / status</TH>
                        <TH>Career / reputation</TH>
                        <TH>Public activity</TH>
                        <TH>Faction / archived</TH>
                        <TH>Obituary</TH>
                      </TR>
                    </THead>
                    <TBody>
                      {entries.slice(0, 50).map((entry) => (
                        <ArchivedEntryRow key={entry.firm_id} entry={entry} />
                      ))}
                    </TBody>
                  </Table>
                </div>
              </section>
            )}

            {factions.length > 0 && (
              <section aria-label="Factions and syndicates">
                <p className="micro-label mb-2 flex items-center gap-1.5 text-text3">
                  <Swords className="size-3.5" aria-hidden /> Factions &amp; syndicates
                </p>
                <div className="grid gap-2 md:grid-cols-2 xl:grid-cols-3">
                  {factions.slice(0, 6).map((faction) => (
                    <FactionCard key={faction.id} faction={faction} />
                  ))}
                </div>
                {flows.length > 0 && (
                  <div className="mt-2 rounded-card border border-line bg-bg/35 px-3 py-2 text-[11px]">
                    <p className="text-micro tracking-wide text-text3 uppercase">
                      Inter-faction tape flow
                    </p>
                    <ul className="mt-1 space-y-1">
                      {flows.slice(0, 4).map((flow) => (
                        <li key={flow.key} className="flex flex-wrap justify-between gap-2 text-text2">
                          <span>
                            {flow.faction_a_name} ↔ {flow.faction_b_name}
                          </span>
                          <span className="num text-text3">
                            {flow.trade_count} trades · {formatUsd(flow.volume_cents)}
                          </span>
                        </li>
                      ))}
                    </ul>
                  </div>
                )}
              </section>
            )}

            {obituaries.length > 0 && (
              <section aria-label="Obituaries">
                <p className="micro-label mb-2 flex items-center gap-1.5 text-text3">
                  <ScrollText className="size-3.5" aria-hidden /> Obituaries
                </p>
                <ul className="space-y-1.5">
                  {obituaries.slice(-8).reverse().map((obituary) => (
                    <li
                      key={obituary.id}
                      className="rounded-card border border-line bg-bg/35 px-3 py-2 text-[11px]"
                    >
                      <p className="font-medium text-text">{obituary.firm_name}</p>
                      <p className="mt-0.5 text-text2">
                        {obituary.note || `${obituary.firm_name} closed its books.`}
                      </p>
                      <p className="mt-0.5 text-[10px] text-text3">
                        {obituary.closed_at_ms > 0 ? formatWorldTime(obituary.closed_at_ms) : '—'}
                      </p>
                    </li>
                  ))}
                </ul>
              </section>
            )}
          </div>
        )}
      </section>
    </PageShell>
  )
}

export const LegacyHallPage = LegacyHall
