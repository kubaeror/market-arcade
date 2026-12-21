import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, Award, Crown, ExternalLink, Trophy } from 'lucide-react'

import type { LeaderboardItem } from '../../api/types'
import { useLeague, useLeaderboard, useRivalProfile } from '../../hooks/portfolioQueries'
import { useMe } from '../../hooks/queries'
import { cn } from '../../lib/cn'
import { formatSignedUsd, formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import {
  leaderboardFilterItems,
  uniqueArchetypes,
} from '../../lib/league'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { Button, buttonClasses } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { Select } from '../ui/Select'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

export function LeaderboardTab() {
  const meQuery = useMe(true)
  const [type, setType] = useState<'all' | 'profiles' | 'bots'>('all')
  const [archetype, setArchetype] = useState('all')
  const [selected, setSelected] = useState<LeaderboardItem | null>(null)
  const leaderboardQuery = useLeaderboard(type, '', true)
  const leagueQuery = useLeague(true)
  const data = leaderboardQuery.data
  const items = useMemo(
    () => leaderboardFilterItems(data?.items ?? [], type, archetype),
    [data?.items, type, archetype],
  )
  const archetypes = useMemo(() => uniqueArchetypes(data?.items ?? []), [data?.items])
  const league = leagueQuery.data
  const divisionNames = useMemo(
    () => new Map((league?.divisions ?? []).map((division) => [division.id, division.name])),
    [league?.divisions],
  )
  const completedSeasons = useMemo(
    () => (league?.seasons ?? []).filter((season) => season.completed),
    [league?.seasons],
  )
  const activeProfileId = meQuery.data?.id

  return (
    <div className="space-y-4">
      <section className="panel-surface overflow-hidden">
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
            <div className="inline-flex rounded-control border border-line bg-bg/50 p-0.5" role="group" aria-label="Participant type filter">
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
                    'h-7 rounded-[8px] px-2.5 font-display text-[11px] font-semibold capitalize transition-colors',
                    type === option ? 'bg-raised2 text-text' : 'text-text3 hover:text-text2',
                  )}
                >
                  {option === 'all' ? 'All' : option === 'profiles' ? 'Profiles' : 'Bot firms'}
                </button>
              ))}
            </div>
            <Select
              value={archetype}
              onChange={setArchetype}
              size="sm"
              containerClassName="w-40"
              aria-label="Filter bot firms by archetype"
              options={[
                { value: 'all', label: 'All archetypes' },
                ...archetypes.map((entry) => ({
                  value: entry,
                  label: humanizeKey(entry),
                })),
              ]}
            />
          </div>
        </header>

        {leaderboardQuery.isLoading && !data ? (
          <div className="p-4">
            <SkeletonRows rows={8} />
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
        ) : items.length === 0 ? (
          <div className="p-4">
            <EmptyState
              icon={<Trophy className="size-5" />}
              title="No ranked participants match these filters"
              description="Try All participants or clear the archetype filter. New profiles and bot firms appear here as they are created."
            />
          </div>
        ) : (
          <Table>
            <THead>
              <TR>
                <TH className="w-12">Rank</TH>
                <TH>Trader</TH>
                <TH>Type</TH>
                <TH>Titles</TH>
                <TH>Division</TH>
                <TH className="text-right">Net worth</TH>
                <TH className="text-right">7D Δ</TH>
                <TH className="text-right">Week score</TH>
              </TR>
            </THead>
            <TBody>
              {items.map((item) => {
                const isMe = item.participant_id === activeProfileId
                return (
                  <TR
                    key={`${item.participant_type}:${item.participant_id}`}
                    className={cn(isMe && 'bg-gold/[0.07] hover:bg-gold/[0.1]')}
                  >
                    <TD>
                      <span
                        className={cn(
                          'num inline-flex size-6 items-center justify-center rounded-lg border text-[11px] font-bold',
                          item.rank === 1
                            ? 'border-gold/40 bg-gold/15 text-gold'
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
                              className="truncate text-left hover:text-cyan"
                              title="Preview public profile"
                            >
                              {item.name}
                            </button>
                            {isMe && (
                              <Badge tone="gold" className="px-1.5 py-0 text-[9px]">
                                You
                              </Badge>
                            )}
                          </p>
                          <p className="num truncate text-[10px] text-text3">{item.participant_id}</p>
                        </div>
                      </div>
                    </TD>
                    <TD>
                      {item.participant_type === 'profile' ? (
                        <Badge tone="cyan">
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
                              <Badge key={title} tone="gold" className="px-1.5 py-0 text-[9px]">
                                {humanizeKey(title)}
                              </Badge>
                            ))}
                            {item.titles.length > 2 && (
                              <span className="num text-[10px] text-text3">+{item.titles.length - 2}</span>
                            )}
                          </>
                        )}
                      </div>
                    </TD>
                    <TD>
                      {item.division_id ? (
                        <span className="text-[11px] text-text2">
                          {divisionNames.get(item.division_id) ?? humanizeKey(item.division_id)}
                        </span>
                      ) : (
                        <span className="text-[11px] text-text3">Unranked</span>
                      )}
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
                      {item.week_score_cents != null ? formatSignedUsd(item.week_score_cents) : '—'}
                    </TD>
                  </TR>
                )
              })}
            </TBody>
          </Table>
        )}
        <p className="border-t border-line px-4 py-2 text-[10px] text-text3">
          Click a row to preview the public profile. Leaderboard rows expose net worth, 7D change
          and weekly league score; per-row historical ROI is not part of the public read model.
        </p>
      </section>

      <section className="panel-surface overflow-hidden">
        <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-gold">
            <Crown className="size-4" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-sm font-semibold text-text">Hall of Fame &amp; Vault Awards</h2>
            <p className="text-[11px] text-text3">
              Season champions, Vault Elite trophies and legacy records
            </p>
          </div>
        </header>
        <div className="grid gap-3 p-4 lg:grid-cols-2">
          <div>
            <h3 className="mb-2 flex items-center gap-1.5 text-[10px] font-semibold tracking-wide text-text3 uppercase">
              <Award className="size-3.5 text-gold" aria-hidden /> Season champions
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
                        className="rounded-card border border-gold/20 bg-gold/[0.04] px-3 py-2.5 text-xs"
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
                              <li key={champion.division_id} className="flex items-center justify-between gap-2 text-[11px]">
                                <span className="text-text2">
                                  {divisionNames.get(champion.division_id) ?? humanizeKey(champion.division_id)}:{' '}
                                  <span className="font-medium text-text">{champion.name}</span>
                                </span>
                                <span className="num text-text3">{formatUsd(champion.points_cents)}</span>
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
              <Trophy className="size-3.5 text-gold" aria-hidden /> Your trophies
            </h3>
            {(league?.trophies ?? []).length === 0 ? (
              <p className="rounded-card border border-dashed border-line px-3 py-4 text-[11px] text-text3">
                Your trophy cabinet is empty. Compete in a division to earn promotion, season titles
                and Vault Elite honours. Current season countdown:{' '}
                <span className="num text-text2">
                  {league ? `${league.weeks_remaining_in_season} week(s) remaining` : '—'}
                </span>
                .
              </p>
            ) : (
              <ul className="grid gap-2 sm:grid-cols-2">
                {league?.trophies.map((trophy, index) => (
                  <li
                    key={`${trophy.season_index}-${trophy.division_id}-${index}`}
                    className="rounded-card border border-gold/25 bg-gradient-to-br from-gold/[0.09] to-bg/40 px-3 py-2.5 text-xs"
                  >
                    <p className="flex items-center gap-1.5 font-display font-semibold text-gold">
                      <Trophy className="size-3.5" aria-hidden /> {trophy.title}
                    </p>
                    <p className="mt-1 text-[11px] text-text2">
                      {divisionNames.get(trophy.division_id) ?? humanizeKey(trophy.division_id)} · Season{' '}
                      {trophy.season_index + 1}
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
          selected?.division_id ? divisionNames.get(selected.division_id) ?? humanizeKey(selected.division_id) : null
        }
      />
    </div>
  )
}

function ProfilePreviewModal({
  selected,
  onClose,
  divisionName,
}: {
  selected: LeaderboardItem | null
  onClose: () => void
  divisionName: string | null
}) {
  const isBot = selected?.participant_type === 'bot'
  const rivalQuery = useRivalProfile(isBot && selected ? selected.participant_id : null)
  const rival = rivalQuery.data
  return (
    <Modal
      open={Boolean(selected)}
      onClose={onClose}
      size="lg"
      title="Profile preview"
      footer={
        selected ? (
          <div className="flex w-full flex-wrap items-center justify-between gap-2">
            {selected.participant_type === 'profile' ? (
              <Link
                to={`/office/public/${encodeURIComponent(selected.participant_id)}`}
                onClick={onClose}
                className={buttonClasses('primary', 'sm')}
              >
                <ExternalLink className="size-3.5" aria-hidden /> Visit office
              </Link>
            ) : (
              <Link
                to="/portfolio?tab=rivals"
                onClick={onClose}
                className={buttonClasses('secondary', 'sm')}
              >
                <ArrowRight className="size-3.5" aria-hidden /> Open Rivals
              </Link>
            )}
            <Button variant="ghost" size="sm" onClick={onClose}>
              Close
            </Button>
          </div>
        ) : undefined
      }
    >
      {selected && (
        <div className="space-y-4">
          <div className="flex flex-wrap items-center gap-3">
            <Avatar
              initials={selected.initials}
              color={selected.avatar_color}
              size="lg"
              label={`${selected.name} avatar`}
            />
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-1.5">
                <h3 className="font-display text-lg font-bold text-text">{selected.name}</h3>
                {selected.participant_type === 'profile' ? (
                  <Badge tone="cyan">{humanizeKey(selected.difficulty ?? 'profile')}</Badge>
                ) : (
                  <Badge tone="warn">{humanizeKey(selected.archetype ?? 'bot firm')}</Badge>
                )}
              </div>
              <p className="num text-[11px] text-text3">{selected.participant_id}</p>
              {rival?.firm && (
                <p className="mt-1 text-[11px] text-text2">
                  {rival.firm.tagline} · Spokesperson {rival.firm.spokesperson}
                </p>
              )}
            </div>
          </div>

          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <MiniStat label="Rank" value={`#${selected.rank}`} />
            <MiniStat label="Net worth" value={formatUsd(selected.net_worth_cents)} />
            <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
              <p className="text-[9px] tracking-wide text-text3 uppercase">7D change</p>
              {selected.change_7d_cents != null ? (
                <p
                  className={cn(
                    'num mt-0.5 text-xs font-semibold',
                    selected.change_7d_cents >= 0 ? 'text-profit' : 'text-loss',
                  )}
                >
                  {formatSignedUsd(selected.change_7d_cents)}
                </p>
              ) : (
                <p className="num mt-0.5 text-xs text-text3">—</p>
              )}
            </div>
            <MiniStat label="Division" value={divisionName ?? 'Unranked'} />
          </div>

          <div>
            <p className="micro-label mb-1.5 text-text3">Titles</p>
            <div className="flex flex-wrap gap-1.5">
              {selected.titles.length === 0 ? (
                <span className="text-[11px] text-text3">No titles yet.</span>
              ) : (
                selected.titles.map((title) => (
                  <Badge key={title} tone="gold">
                    {humanizeKey(title)}
                  </Badge>
                ))
              )}
            </div>
          </div>

          {rival?.firm && (
            <div className="rounded-card border border-line bg-bg/40 p-3 text-[11px]">
              <p className="font-display text-xs font-semibold text-text">About {rival.firm.name}</p>
              <p className="mt-1 leading-relaxed text-text2">{rival.firm.bio}</p>
              <div className="mt-2 flex flex-wrap gap-1.5">
                <Badge tone="neutral">Path {humanizeKey(rival.firm.path)}</Badge>
                <Badge tone="cyan">Risk {humanizeKey(rival.firm.risk_profile)}</Badge>
                <Badge tone="gold">Capital tier {rival.firm.capital_tier}</Badge>
              </div>
            </div>
          )}

          {rival && rival.recent_public_prints.length > 0 && (
            <div>
              <p className="micro-label mb-1.5 text-text3">Recent public prints</p>
              <Table>
                <THead>
                  <TR>
                    <TH>Time</TH>
                    <TH>SKU</TH>
                    <TH>Venue</TH>
                    <TH className="text-right">Qty</TH>
                    <TH className="text-right">Price</TH>
                  </TR>
                </THead>
                <TBody>
                  {rival.recent_public_prints.slice(0, 6).map((print) => (
                    <TR key={print.id}>
                      <TD className="num text-[10px] text-text3">{print.world_time_ms}</TD>
                      <TD className="max-w-[180px] truncate text-[11px]">{print.sku}</TD>
                      <TD className="text-[11px] capitalize">{print.venue.replace(/_/g, ' ')}</TD>
                      <TD className="num text-right">{print.qty}</TD>
                      <TD className="num text-right">{formatUsd(print.unit_price_cents)}</TD>
                    </TR>
                  ))}
                </TBody>
              </Table>
            </div>
          )}
          {isBot && !rival && !rivalQuery.isLoading && (
            <p className="text-[11px] text-text3">
              Detailed firm newsroom coverage appears when this firm becomes one of your rivals.
            </p>
          )}
        </div>
      )}
    </Modal>
  )
}

function MiniStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-xs font-semibold text-text">{value}</p>
    </div>
  )
}
