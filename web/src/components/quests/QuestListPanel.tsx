import { useMemo, useState } from 'react'
import { CheckCircle2, Clock3, Filter, Lock } from 'lucide-react'

import type { QuestView } from '../../api/types'
import type { QuestActions } from '../../hooks/useQuestActions'
import { humanizeKey } from '../../lib/format'
import { questStatusMeta } from '../../lib/quests'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { EmptyState } from '../ui/States'
import { QuestCard } from './QuestCard'

const OPEN_STATUSES = new Set(['available', 'active', 'choice_required', 'completed'])
const STATUS_ORDER: Record<string, number> = {
  active: 0,
  choice_required: 1,
  completed: 2,
  available: 3,
  claimed: 4,
  expired: 5,
  declined: 6,
}

export interface QuestListPanelProps {
  title: string
  description: string
  icon?: React.ReactNode
  tone?: 'default' | 'lavender' | 'lavender-dim'
  quests: QuestView[]
  contactNames: Record<string, string>
  nowMs: number
  actions: QuestActions
  emptyTitle: string
  emptyDescription: string
  activeLimit?: { label: string; current: number; max: number } | null
  showPathFilter?: boolean
  locked?: boolean
  lockedTitle?: string
  lockedDescription?: string
}

export function QuestListPanel({
  title,
  description,
  icon,
  tone = 'default',
  quests,
  contactNames,
  nowMs,
  actions,
  emptyTitle,
  emptyDescription,
  activeLimit,
  showPathFilter = false,
  locked = false,
  lockedTitle = 'Locked for now',
  lockedDescription = 'Progress further in the campaign to unlock this board.',
}: QuestListPanelProps) {
  const [statusFilter, setStatusFilter] = useState('open')
  const [pathFilter, setPathFilter] = useState('all')
  const [search, setSearch] = useState('')

  const pathOptions = useMemo(() => {
    const ids = [...new Set(quests.map((quest) => quest.path).filter((path): path is string => Boolean(path)))].sort()
    return [{ value: 'all', label: 'All paths' }, ...ids.map((id) => ({ value: id, label: humanizeKey(id) }))]
  }, [quests])

  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase()
    return quests
      .filter((quest) => {
        if (statusFilter === 'open' && !OPEN_STATUSES.has(quest.status)) {
          return false
        }
        if (statusFilter !== 'open' && statusFilter !== 'all' && quest.status !== statusFilter) {
          return false
        }
        if (showPathFilter && pathFilter !== 'all' && quest.path !== pathFilter) {
          return false
        }
        if (
          needle &&
          ![quest.title, quest.description, quest.id, quest.giver, quest.contact_questline ?? '']
            .join(' ')
            .toLowerCase()
            .includes(needle)
        ) {
          return false
        }
        return true
      })
      .sort((a, b) => (STATUS_ORDER[a.status] ?? 9) - (STATUS_ORDER[b.status] ?? 9) || a.id.localeCompare(b.id))
  }, [quests, statusFilter, pathFilter, showPathFilter, search])

  const counts = useMemo(() => {
    const open = quests.filter((quest) => OPEN_STATUSES.has(quest.status)).length
    const ready = quests.filter((quest) => quest.status === 'completed' || quest.status === 'choice_required').length
    return { open, ready }
  }, [quests])

  return (
    <div className="space-y-4">
      <Panel
        tone={tone}
        title={title}
        subtitle={description}
        icon={icon}
        action={
          <div className="hidden items-center gap-1.5 sm:flex">
            {counts.ready > 0 && (
              <Badge tone="profit" className="gap-1">
                <CheckCircle2 className="size-3" aria-hidden /> {counts.ready} ready
              </Badge>
            )}
            <Badge tone="outline" className="gap-1">
              <Clock3 className="size-3" aria-hidden /> {counts.open} open
            </Badge>
          </div>
        }
      >
        <div className="flex flex-wrap items-center gap-2">
          {activeLimit && (
            <div className="flex items-center gap-2 rounded-xl border border-line bg-bg/50 px-3 py-1.5 text-[11px] text-text2">
              <span className="micro-label text-micro text-text3">{activeLimit.label}</span>
              <span className="num font-semibold text-text">
                {activeLimit.current} / {activeLimit.max}
              </span>
              <div className="flex gap-0.5" aria-hidden>
                {Array.from({ length: activeLimit.max }).map((_, index) => (
                  <span
                    key={index}
                    className={
                      index < activeLimit.current
                        ? 'h-2 w-3 rounded-sm bg-lavender'
                        : 'h-2 w-3 rounded-sm bg-white/10'
                    }
                  />
                ))}
              </div>
            </div>
          )}
          <Select
            value={statusFilter}
            onChange={setStatusFilter}
            size="sm"
            aria-label="Filter quests by status"
            containerClassName="w-44"
            options={[
              { value: 'open', label: 'Open & ready' },
              { value: 'all', label: 'All statuses' },
              { value: 'available', label: 'Available' },
              { value: 'active', label: 'Active' },
              { value: 'choice_required', label: 'Choice required' },
              { value: 'completed', label: 'Ready to claim' },
              { value: 'claimed', label: 'Claimed' },
              { value: 'expired', label: 'Expired' },
              { value: 'declined', label: 'Declined' },
            ]}
          />
          {showPathFilter && pathOptions.length > 1 && (
            <Select
              value={pathFilter}
              onChange={setPathFilter}
              size="sm"
              aria-label="Filter jobs by path"
              containerClassName="w-40"
              options={pathOptions}
            />
          )}
          <SearchInput
            value={search}
            onChange={setSearch}
            placeholder="Filter by title, giver or id…"
            inputSize="sm"
            containerClassName="w-56"
          />
          <span className="ml-auto flex items-center gap-1 text-[11px] text-text3">
            <Filter className="size-3" aria-hidden />
            <span className="num text-text2">{filtered.length}</span> of {quests.length}
          </span>
        </div>
      </Panel>

      {locked ? (
        <EmptyState
          icon={<Lock className="size-5" />}
          title={lockedTitle}
          description={lockedDescription}
        />
      ) : filtered.length === 0 ? (
        <EmptyState
          title={quests.length === 0 ? emptyTitle : 'No quests match these filters'}
          description={quests.length === 0 ? emptyDescription : 'Try another status, path or search term.'}
          action={
            quests.length > 0 ? (
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  setStatusFilter('open')
                  setPathFilter('all')
                  setSearch('')
                }}
              >
                Reset filters
              </Button>
            ) : undefined
          }
        />
      ) : (
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {filtered.map((quest) => (
            <QuestCard
              key={quest.id}
              quest={quest}
              contactNames={contactNames}
              nowMs={nowMs}
              actions={actions}
              highlight={quest.status === 'completed' || quest.status === 'choice_required'}
            />
          ))}
        </div>
      )}

      {quests.length > 0 && (
        <p className="text-[10px] text-text3">
          Status summary:{' '}
          {Object.entries(
            quests.reduce<Record<string, number>>((acc, quest) => {
              acc[quest.status] = (acc[quest.status] ?? 0) + 1
              return acc
            }, {}),
          ).map(([status, count], index) => (
            <span key={status}>
              {index > 0 ? ' · ' : ''}
              {questStatusMeta(status).label} <span className="num text-text2">{count}</span>
            </span>
          ))}
        </p>
      )}
    </div>
  )
}
