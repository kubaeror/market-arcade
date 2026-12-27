import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { Award, Crown, Trophy } from 'lucide-react'

import type { LeaderboardItem } from '../../api/types'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useCursorPager } from '../../hooks/useCursorPager'
import { useLeague, useLeaderboard } from '../../hooks/portfolioQueries'
import { useMe } from '../../hooks/queries'
import { cn } from '../../lib/cn'
import {
  AGENT_ARCHETYPE_OPTIONS,
  AGENT_STATUS_OPTIONS,
  isActiveAgentStatus,
} from '../../lib/agents'
import { LEADERBOARD_PAGE_LIMIT, normalizeLeaderboardQuery } from '../../lib/cursorPagination'
import { formatSignedUsd, formatUsd, formatWorldTime, humanizeKey, pluralize } from '../../lib/format'
import { AgentStatusBadge } from '../agents/AgentStatusBadge'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { CursorPagination } from '../ui/CursorPagination'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { ProfilePreviewModal } from './leaderboard/ProfilePreviewModal'

export function LeaderboardTab() {
  const meQuery = useMe(true)
  const [type, setType] = useState<'all' | 'profiles' | 'bots'>('all')
  const [archetype, setArchetype] = useState('all')
  const [status, setStatus] = useState('all')
  const [division, setDivision] = useState('all')
  const [search, setSearch] = useState('')
  const [selected, setSelected] = useState<LeaderboardItem | null>(null)
  const debouncedSearch = useDebouncedValue(search.trim(), 250)
  const resetKey = `${type}|${debouncedSearch}|${archetype}|${status}|${division}`
  const pager = useCursorPager(resetKey)
  const params = useMemo(
    () =>
      normalizeLeaderboardQuery({
        type,
        division: division === 'all' ? undefined : division,
        query: debouncedSearch,
        archetype,
        status,
        limit: LEADERBOARD_PAGE_LIMIT,
        cursor: pager.cursor,
      }),
    [archetype, debouncedSearch, division, pager.cursor, status, type],
  )
  const leaderboardQuery = useLeaderboard(params)
  const leagueQuery = useLeague(true)
  const data = leaderboardQuery.data
  const visibleItems = useMemo(
    () => (data?.items ?? []).slice(0, LEADERBOARD_PAGE_LIMIT),
    [data?.items],
  )
  const league = leagueQuery.data
  const divisionNames = useMemo(
    () => new Map((league?.divisions ?? []).map((entry) => [entry.id, entry.name])),
    [league?.divisions],
  )
  const divisionOptions = useMemo(
    () => [
      { value: 'all', label: 'All divisions' },
      ...(league?.divisions ?? []).map((entry) => ({ value: entry.id, label: entry.name })),
    ],
    [league?.divisions],
  )
  const completedSeasons = useMemo(
    () => (league?.seasons ?? []).filter((season) => season.completed),
    [league?.seasons],
  )
  const activeProfileId = meQuery.data?.id
  const archivedStatusFilter = status !== 'all' && !isActiveAgentStatus(status)

  return (
    <div className="space-y-4">
      <section className="panel-surface overflow-hidden" aria-label="Global leaderboard">
        <header className="flex flex-wrap items-center justify-between gap-3 border-b border-line px-4 py-3">
          <div>
            <h2 className="font-display text-sm font-semibold text-text">Global leaderboard</h2>
            <p className="text-[11px] text-text3">
              {data
                ? `${data.profiles_count} profile${data.profiles_count === 1 ? '' : 's'} · ${data.bots_count} bot firm${data.bots_count === 1 ? '' : 's'} ranked by net worth (FVM − debt)`
                : 'Profiles and bot firms ranked by net worth'}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <div
              className="inline-flex rounded-control border border-line bg-bg/50 p-0.5"
              role="group"
              aria-label="Participant type filter"
            >
              {(['all', 'profiles', 'bots'] as const).map((option) => (
                <button
                  key={option}
                  type="button"
                  aria-pressed={type === option}
                  onClick={() => {
                    setType(option)
                    setArchetype('all')
                  }}
                  className={cn(
                    'h-7 rounded-control px-2.5 font-display text-[11px] font-semibold capitalize transition-colors',
                    type === option ? 'bg-raised2 text-text' : 'text-text3 hover:text-text2',
                  )}
                >
                  {option === 'all' ? 'All' : option === 'profiles' ? 'Profiles' : 'Bot firms'}
                </button>
              ))}
            </div>
            <SearchInput
              value={search}
              onChange={setSearch}
              placeholder="Search leaderboard…"
              aria-label="Search leaderboard"
              inputSize="sm"
              maxLength={100}
              containerClassName="w-full sm:w-52"
            />
            <Select
              value={archetype}
              onChange={setArchetype}
              size="sm"
              containerClassName="w-full sm:w-40"
              aria-label="Filter bot firms by archetype"
              options={[
                { value: 'all', label: 'All archetypes' },
                ...AGENT_ARCHETYPE_OPTIONS.map((option) => ({
                  value: option.value,
                  label: option.label,
                })),
              ]}
            />
            <Select
              value={status}
              onChange={setStatus}
              size="sm"
              containerClassName="w-full sm:w-36"
              aria-label="Filter by status"
              options={AGENT_STATUS_OPTIONS.map((option) => ({
                value: option.value,
                label:
                  option.value === 'all' || option.value === 'active'
                    ? option.label
                    : `${option.label} (not ranked)`,
              }))}
            />
            <Select
              value={division}
              onChange={setDivision}
              size="sm"
              containerClassName="w-full sm:w-36"
              aria-label="Filter by division"
              options={divisionOptions}
            />
          </div>
        </header>

        {leaderboardQuery.isLoading && !data ? (
          <div className="p-4">
            <SkeletonRows rows={8} label="Loading leaderboard…" />
          </div>
        ) : leaderboardQuery.isError && !data ? (
          <div className="p-4">
            <ErrorState
              error={leaderboardQuery.error}
              title="Leaderboard unavailable"
              onRetry={() => void leaderboardQuery.refetch()}
              compact
            />
          </div>
        ) : visibleItems.length === 0 ? (
          <div className="p-4">
            <EmptyState
              icon={<Trophy className="size-5" />}
              title="No ranked participants match these filters"
              description={
                archivedStatusFilter ? (
                  <>
                    Former, retired and bankrupt firms are not ranked live.{' '}
                    <Link to="/directory" className="text-lavender-dim hover:underline">
                      Browse the Agent directory
                    </Link>{' '}
                    to explore archived public records.
                  </>
                ) : (
                  'Try All participants, a different archetype, division or status filter. New profiles and bot firms appear here as they are created.'
                )
              }
            />
          </div>
        ) : (
          <>
            {leaderboardQuery.isFetching && (
              <p role="status" className="border-b border-line px-4 py-2 text-[11px] text-text3">
                Updating leaderboard…
              </p>
            )}
            <Table>
              <caption className="sr-only">
                Global leaderboard ranked by net worth; page {pager.page}
              </caption>
              <THead>
                <TR>
                  <TH className="w-12">Rank</TH>
                  <TH>Trader</TH>
                  <TH>Type</TH>
                  <TH>Titles</TH>
                  <TH>Division</TH>
                  <TH>Status</TH>
                  <TH className="text-right">Net worth</TH>
                  <TH className="text-right">7D Δ</TH>
                  <TH className="text-right">Week score</TH>
                </TR>
              </THead>
              <TBody>
                {visibleItems.map((item) => {
                  const isMe = item.participant_id === activeProfileId
                  return (
                    <TR
                      key={`${item.participant_type}:${item.participant_id}`}
                      className={cn(isMe && 'bg-lavender/[0.07] hover:bg-lavender/[0.1]')}
                    >
                      <TD>
                        <span
                          className={cn(
                            'num inline-flex size-6 items-center justify-center rounded-lg border text-[11px] font-bold',
                            item.rank === 1
                              ? 'border-lavender/40 bg-lavender/15 text-lavender'
                              : 'border-line bg-raised text-text2',
                          )}
                        >
                          {item.rank}
                        </span>
                      </TD>
                      <TD>
                        <div className="flex items-center gap-2.5">
                          <Avatar
                            initials={item.initials}
                            color={item.avatar_color}
                            size="sm"
                            label={`${item.name} avatar`}
                          />
                          <div className="min-w-0">
                            <p className="flex items-center gap-1.5 truncate font-display text-xs font-semibold text-text">
                              <button
                                type="button"
                                onClick={() => setSelected(item)}
                                className="truncate text-left hover:text-lavender-dim"
                                title="Preview public profile"
                              >
                                {item.name}
                              </button>
                              {isMe && (
                                <Badge tone="lavender" className="px-1.5 py-0 text-micro">
                                  You
                                </Badge>
                              )}
                            </p>
                            <p className="truncate text-[10px] text-text3">
                              {item.participant_type === 'profile' ? 'Ranked trader' : 'Bot firm'}
                            </p>
                          </div>
                        </div>
                      </TD>
                      <TD>
                        {item.participant_type === 'profile' ? (
                          <Badge tone="info">
                            {item.difficulty ? humanizeKey(item.difficulty) : 'Profile'}
                          </Badge>
                        ) : (
                          <Badge tone="warn">{humanizeKey(item.archetype ?? 'firm')}</Badge>
                        )}
                      </TD>
                      <TD>
                        <div className="flex max-w-[180px] flex-wrap gap-1">
                          {item.titles.length === 0 ? (
                            <span className="text-[10px] text-text3">—</span>
                          ) : (
                            <>
                              {item.titles.slice(0, 2).map((title) => (
                                <Badge key={title} tone="lavender" className="px-1.5 py-0 text-micro">
                                  {humanizeKey(title)}
                                </Badge>
                              ))}
                              {item.titles.length > 2 && (
                                <span className="num text-[10px] text-text3">
                                  +{item.titles.length - 2}
                                </span>
                              )}
                            </>
                          )}
                        </div>
                      </TD>
                      <TD>
                        {item.division_id ? (
                          <span className="text-[11px] text-text2">
                            {divisionNames.get(item.division_id) ??
                              humanizeKey(item.division_id)}
                          </span>
                        ) : (
                          <span className="text-[11px] text-text3">Unranked</span>
                        )}
                      </TD>
                      <TD>
                        <AgentStatusBadge status={item.status} />
                      </TD>
                      <TD className="num text-right font-semibold text-text">
                        {formatUsd(item.net_worth_cents)}
                      </TD>
                      <TD className="text-right">
                        {item.change_7d_cents != null ? (
                          <span
                            className={cn(
                              'num text-[11px]',
                              item.change_7d_cents >= 0 ? 'text-profit' : 'text-loss',
                            )}
                          >
                            {formatSignedUsd(item.change_7d_cents)}
                          </span>
                        ) : (
                          <span className="num text-[11px] text-text3">—</span>
                        )}
                      </TD>
                      <TD className="num text-right text-[11px] text-text2">
                        {item.week_score_cents != null
                          ? formatSignedUsd(item.week_score_cents)
                          : '—'}
                      </TD>
                    </TR>
                  )
                })}
              </TBody>
            </Table>
            <CursorPagination
              page={pager.page}
              total={data?.total ?? visibleItems.length}
              pageSize={LEADERBOARD_PAGE_LIMIT}
              hasNext={Boolean(data?.next_cursor)}
              hasPrevious={pager.hasPrevious}
              onNext={() => pager.goNext(data?.next_cursor)}
              onPrevious={pager.goPrevious}
              disabled={leaderboardQuery.isFetching}
              itemLabel="entries"
              ariaLabel="Leaderboard pagination"
            />
          </>
        )}
        <p className="border-t border-line px-4 py-2 text-[10px] text-text3">
          Click a participant to preview the public profile. Leaderboard rows expose net worth, 7D
          change, lifecycle status and weekly league score; per-row historical ROI is not part of
          the public read model.
        </p>
      </section>

      <section className="panel-surface overflow-hidden">
        <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
          <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender">
            <Crown className="size-4" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-sm font-semibold text-text">
              Hall of Fame &amp; Vault Awards
            </h2>
            <p className="text-[11px] text-text3">
              Season champions, Vault Elite trophies and legacy records
            </p>
          </div>
        </header>
        <div className="grid gap-3 p-4 lg:grid-cols-2">
          <div>
            <h3 className="mb-2 flex items-center gap-1.5 text-[10px] font-semibold tracking-wide text-text3 uppercase">
              <Award className="size-3.5 text-lavender" aria-hidden /> Season champions
            </h3>
            {completedSeasons.length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-[11px] text-text3">
                No completed league seasons yet. The first champions are crowned after{' '}
                {league?.season_weeks ?? 8} weeks of league play.
              </p>
            ) : (
              <ul className="space-y-2">
                {completedSeasons
                  .slice()
                  .reverse()
                  .slice(0, 6)
                  .map((season) => {
                    const champions = Object.values(season.champions)
                    return (
                      <li
                        key={season.season_index}
                        className="rounded-card border border-lavender/20 bg-lavender/[0.04] px-3 py-2.5 text-xs"
                      >
                        <p className="flex items-center justify-between gap-2 font-display text-xs font-semibold text-text">
                          <span>Season {season.season_index + 1}</span>
                          <span className="num text-[10px] text-text3">
                            {season.completed_at_ms
                              ? `Completed ${formatWorldTime(season.completed_at_ms)}`
                              : 'Completed'}
                          </span>
                        </p>
                        {champions.length === 0 ? (
                          <p className="mt-1 text-[11px] text-text3">No champions recorded.</p>
                        ) : (
                          <ul className="mt-1.5 space-y-1">
                            {champions.map((champion) => (
                              <li
                                key={champion.division_id}
                                className="flex items-center justify-between gap-2 text-[11px]"
                              >
                                <span className="text-text2">
                                  {divisionNames.get(champion.division_id) ??
                                    humanizeKey(champion.division_id)}
                                  : <span className="font-medium text-text">{champion.name}</span>
                                </span>
                                <span className="num text-text3">
                                  {formatUsd(champion.points_cents)}
                                </span>
                              </li>
                            ))}
                          </ul>
                        )}
                      </li>
                    )
                  })}
              </ul>
            )}
          </div>
          <div>
            <h3 className="mb-2 flex items-center gap-1.5 text-[10px] font-semibold tracking-wide text-text3 uppercase">
              <Trophy className="size-3.5 text-lavender" aria-hidden /> Your trophies
            </h3>
            {(league?.trophies ?? []).length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-[11px] text-text3">
                Your trophy cabinet is empty. Compete in a division to earn promotion, season
                titles and Vault Elite honours. Current season countdown:{' '}
                <span className="num text-text2">
                  {league
                    ? `${pluralize(league.weeks_remaining_in_season, 'week')} remaining`
                    : '—'}
                </span>
                .
              </p>
            ) : (
              <ul className="grid gap-2 sm:grid-cols-2">
                {league?.trophies.map((trophy, index) => (
                  <li
                    key={`${trophy.season_index}-${trophy.division_id}-${index}`}
                    className="rounded-card border border-lavender/25 bg-gradient-to-br from-lavender/[0.09] to-bg/40 px-3 py-2.5 text-xs"
                  >
                    <p className="flex items-center gap-1.5 font-display font-semibold text-lavender">
                      <Trophy className="size-3.5" aria-hidden /> {trophy.title}
                    </p>
                    <p className="mt-1 text-[11px] text-text2">
                      {divisionNames.get(trophy.division_id) ??
                        humanizeKey(trophy.division_id)}{' '}
                      · Season {trophy.season_index + 1}
                    </p>
                    <p className="num mt-0.5 text-[10px] text-text3">
                      Awarded {formatWorldTime(trophy.awarded_at_ms)}
                    </p>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      </section>

      <ProfilePreviewModal
        selected={selected}
        onClose={() => setSelected(null)}
        divisionName={
          selected?.division_id
            ? (divisionNames.get(selected.division_id) ?? humanizeKey(selected.division_id))
            : null
        }
      />
    </div>
  )
}
