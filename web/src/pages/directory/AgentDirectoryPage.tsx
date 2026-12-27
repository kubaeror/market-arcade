import { useMemo, useState, type MouseEvent } from 'react'
import { Link, useNavigate, useParams } from 'react-router-dom'
import { Building2, Users } from 'lucide-react'

import { AgentProfileModal } from '../../components/agents/AgentProfileModal'
import { AgentStatusBadge } from '../../components/agents/AgentStatusBadge'
import { DirectoryTabs } from '../../components/agents/DirectoryTabs'
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
import { Avatar } from '../../components/ui/Avatar'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { CursorPagination } from '../../components/ui/CursorPagination'
import { SearchInput } from '../../components/ui/SearchInput'
import { Select } from '../../components/ui/Select'
import { SkeletonRows } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../../components/ui/Table'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useAgentsDirectory } from '../../hooks/directoryQueries'
import { useCursorPager } from '../../hooks/useCursorPager'
import {
  AGENT_ARCHETYPE_OPTIONS,
  AGENT_STATUS_OPTIONS,
  agentNoActivityCopy,
  capitalTierLabel,
} from '../../lib/agents'
import {
  AGENT_DIRECTORY_DEFAULT_LIMIT,
  normalizeAgentDirectoryQuery,
} from '../../lib/cursorPagination'
import { formatUsd, humanizeKey } from '../../lib/format'

export function AgentDirectoryPage() {
  const { agentId } = useParams<{ agentId?: string }>()
  const navigate = useNavigate()
  const [search, setSearch] = useState('')
  const [archetype, setArchetype] = useState('all')
  const [status, setStatus] = useState('all')
  const [selectedAgentId, setSelectedAgentId] = useState<string | null>(null)
  const debouncedSearch = useDebouncedValue(search.trim(), 250)
  const resetKey = `${debouncedSearch}|${archetype}|${status}`
  const pager = useCursorPager(resetKey)
  const params = useMemo(
    () =>
      normalizeAgentDirectoryQuery({
        query: debouncedSearch,
        archetype,
        status,
        limit: AGENT_DIRECTORY_DEFAULT_LIMIT,
        cursor: pager.cursor,
      }),
    [archetype, debouncedSearch, pager.cursor, status],
  )
  const directoryQuery = useAgentsDirectory(params)
  const data = directoryQuery.data
  const visibleItems = useMemo(
    () => (data?.items ?? []).slice(0, AGENT_DIRECTORY_DEFAULT_LIMIT),
    [data?.items],
  )
  const hasFilters = search.trim() !== '' || archetype !== 'all' || status !== 'all'
  const clearFilters = () => {
    setSearch('')
    setArchetype('all')
    setStatus('all')
  }
  const activeAgentId = selectedAgentId ?? agentId ?? null
  const openProfile = (id: string) => (event: MouseEvent<HTMLAnchorElement>) => {
    if (
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey ||
      event.button !== 0
    ) {
      return
    }
    event.preventDefault()
    setSelectedAgentId(id)
  }
  const closeProfile = () => {
    if (selectedAgentId) {
      setSelectedAgentId(null)
      return
    }
    navigate('/directory')
  }

  return (
    <PageShell width="wide">
      <PageHeader
        icon={<Users className="size-5" aria-hidden />}
        eyebrow="Agents & firms"
        title="Agent directory"
        subtitle="Generated and founder firms across the economy: search public identities, filter by archetype or lifecycle status, and open profiles with bounded public activity."
        badges={
          data ? (
            <Badge tone="lavender">{data.total.toLocaleString('en-US')} agents</Badge>
          ) : undefined
        }
      />
      <DirectoryTabs active="directory" />

      <section className="panel-surface overflow-hidden" aria-label="Agent directory filters">
        <div className="flex flex-wrap items-end gap-3 border-b border-line px-4 py-3">
          <SearchInput
            value={search}
            onChange={setSearch}
            placeholder="Search agents by name, tagline or archetype…"
            aria-label="Search agents"
            inputSize="sm"
            maxLength={100}
            containerClassName="min-w-[220px] flex-1 sm:max-w-sm"
          />
          <Select
            value={archetype}
            onChange={setArchetype}
            size="sm"
            containerClassName="w-full sm:w-44"
            aria-label="Filter by archetype"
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
            containerClassName="w-full sm:w-40"
            aria-label="Filter by status"
            options={AGENT_STATUS_OPTIONS.map((option) => ({
              value: option.value,
              label: option.label,
            }))}
          />
          {hasFilters && (
            <Button variant="ghost" size="sm" onClick={clearFilters}>
              Clear filters
            </Button>
          )}
        </div>

        {directoryQuery.isLoading && !data ? (
          <div className="p-4">
            <SkeletonRows rows={8} label="Loading agent directory…" />
          </div>
        ) : directoryQuery.isError && !data ? (
          <div className="p-4">
            <ErrorState
              error={directoryQuery.error}
              title="Agent directory unavailable"
              onRetry={() => void directoryQuery.refetch()}
              compact
            />
          </div>
        ) : visibleItems.length === 0 ? (
          <div className="p-4">
            <EmptyState
              icon={<Building2 className="size-5" />}
              title="No agents match these filters"
              description="Try a different name, archetype or lifecycle status. Generated, retired and bankrupt firms appear here as the simulation registers and archives them."
              action={
                hasFilters ? (
                  <Button variant="secondary" size="sm" onClick={clearFilters}>
                    Clear filters
                  </Button>
                ) : undefined
              }
            />
          </div>
        ) : (
          <>
            {directoryQuery.isFetching && (
              <p role="status" className="border-b border-line px-4 py-2 text-[11px] text-text3">
                Updating agent directory…
              </p>
            )}
            <Table>
              <caption className="sr-only">
                Agent directory page {pager.page}, bounded to {AGENT_DIRECTORY_DEFAULT_LIMIT}{' '}
                entries per page
              </caption>
              <THead>
                <TR>
                  <TH>Agent</TH>
                  <TH>Archetype</TH>
                  <TH>Status</TH>
                  <TH>Risk / tier</TH>
                  <TH>Public activity</TH>
                  <TH className="text-right">Action</TH>
                </TR>
              </THead>
              <TBody>
                {visibleItems.map((agent) => (
                  <TR key={agent.id}>
                    <TD>
                      <div className="flex items-center gap-2.5">
                        <Avatar
                          initials={agent.initials}
                          color={agent.avatar_color}
                          size="sm"
                          label={`${agent.name} avatar`}
                        />
                        <div className="min-w-0">
                          <Link
                            to={`/directory/${encodeURIComponent(agent.id)}`}
                            onClick={openProfile(agent.id)}
                            className="block truncate font-display text-xs font-semibold text-text hover:text-lavender-dim"
                          >
                            {agent.name}
                          </Link>
                          <p className="max-w-[260px] truncate text-[10px] text-text3">
                            {agent.tagline}
                          </p>
                        </div>
                      </div>
                    </TD>
                    <TD>
                      <div className="flex flex-wrap items-center gap-1">
                        <Badge tone="neutral">{agent.archetype_label}</Badge>
                        {agent.is_analyst && <Badge tone="info">Analyst</Badge>}
                      </div>
                    </TD>
                    <TD>
                      <AgentStatusBadge status={agent.status} />
                    </TD>
                    <TD>
                      <span className="text-[11px] text-text2">
                        {humanizeKey(agent.risk_profile)}
                      </span>
                      <span className="block text-[10px] text-text3">
                        {capitalTierLabel(agent.capital_tier)}
                      </span>
                    </TD>
                    <TD>
                      {agent.public_stats.prints === 0 ? (
                        <span className="text-[11px] text-text3">
                          {agentNoActivityCopy(agent.status)}
                        </span>
                      ) : (
                        <div className="space-y-0.5 text-[11px]">
                          <p className="num text-text2">
                            {agent.public_stats.prints.toLocaleString('en-US')} prints
                          </p>
                          <p className="num text-text3">
                            {formatUsd(agent.public_stats.volume_cents)} volume
                          </p>
                        </div>
                      )}
                    </TD>
                    <TD className="text-right">
                      <Link
                        to={`/directory/${encodeURIComponent(agent.id)}`}
                        onClick={openProfile(agent.id)}
                        className="font-display text-[11px] font-semibold text-lavender-dim hover:underline"
                        aria-label={`View profile for ${agent.name}`}
                      >
                        View profile
                      </Link>
                    </TD>
                  </TR>
                ))}
              </TBody>
            </Table>
            <CursorPagination
              page={pager.page}
              total={data?.total ?? visibleItems.length}
              pageSize={AGENT_DIRECTORY_DEFAULT_LIMIT}
              hasNext={Boolean(data?.next_cursor)}
              hasPrevious={pager.hasPrevious}
              onNext={() => pager.goNext(data?.next_cursor)}
              onPrevious={pager.goPrevious}
              disabled={directoryQuery.isFetching}
              itemLabel="agents"
              ariaLabel="Agent directory pagination"
            />
          </>
        )}
      </section>

      <AgentProfileModal
        agentId={activeAgentId}
        onClose={closeProfile}
      />
    </PageShell>
  )
}
