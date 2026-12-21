import { useMemo, useState } from 'react'
import { useSearchParams } from 'react-router-dom'
import {
  Briefcase,
  CalendarClock,
  FileText,
  ListChecks,
  RefreshCw,
  Route,
  Shield,
  Sparkles,
  Target,
  Users,
} from 'lucide-react'

import type { QuestCategory } from '../../api/types'
import { useQuestActions } from '../../hooks/useQuestActions'
import { usePaths, useQuests } from '../../hooks/progressionQueries'
import { useContacts, useMe } from '../../hooks/queries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { humanizeKey } from '../../lib/format'
import { questCategoryLabel, questStatusMeta } from '../../lib/quests'
import { CampaignView } from '../../components/quests/CampaignView'
import { ContactQuestlinesPanel } from '../../components/quests/ContactQuestlinesPanel'
import { JournalModal } from '../../components/quests/JournalModal'
import { PathsView } from '../../components/quests/PathsView'
import { QuestListPanel } from '../../components/quests/QuestListPanel'
import { QuestsHero } from '../../components/quests/QuestsHero'
import { Button } from '../../components/ui/Button'
import { SkeletonCard } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { Tabs } from '../../components/ui/Tabs'

type QuestTab = 'campaign' | 'paths' | 'weekly' | 'contracts' | 'jobs' | 'contacts' | 'armory' | 'legacy'

const TABS: Array<{ id: QuestTab; label: string }> = [
  { id: 'campaign', label: 'Campaign' },
  { id: 'paths', label: 'Paths' },
  { id: 'weekly', label: 'Weekly' },
  { id: 'contracts', label: 'Contracts' },
  { id: 'jobs', label: 'Jobs' },
  { id: 'contacts', label: 'Contacts' },
  { id: 'armory', label: 'Armory' },
  { id: 'legacy', label: 'Legacy' },
]

function parseTab(raw: string | null): QuestTab {
  return TABS.some((tab) => tab.id === raw) ? (raw as QuestTab) : 'campaign'
}

export function QuestsPage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const tab = parseTab(searchParams.get('tab'))
  const questsQuery = useQuests({})
  const pathsQuery = usePaths()
  const contactsQuery = useContacts()
  const meQuery = useMe()
  const worldNow = useWorldNow()
  const actions = useQuestActions()
  const [journalOpen, setJournalOpen] = useState(false)

  const setTab = (next: QuestTab) => {
    if (next === 'campaign') {
      const nextParams = new URLSearchParams(searchParams)
      nextParams.delete('tab')
      setSearchParams(nextParams, { replace: true })
    } else {
      setSearchParams({ tab: next }, { replace: true })
    }
  }

  const data = questsQuery.data
  const items = useMemo(() => data?.items ?? [], [data?.items])
  const contacts = useMemo(() => contactsQuery.data?.items ?? [], [contactsQuery.data?.items])
  const contactNames = useMemo(
    () => Object.fromEntries(contacts.map((contact) => [contact.id, contact.name])),
    [contacts],
  )
  const paths = useMemo(() => pathsQuery.data?.items ?? [], [pathsQuery.data?.items])
  const campaign = data?.campaign ?? pathsQuery.data?.campaign ?? null
  const activePath = data?.active_path ?? pathsQuery.data?.active_path ?? null
  const activePathName = activePath
    ? paths.find((path) => path.id === activePath)?.name ?? humanizeKey(activePath)
    : null

  const byCategory = useMemo(() => {
    const map: Partial<Record<QuestCategory, typeof items>> = {}
    for (const category of ['campaign', 'weekly', 'daily', 'job', 'contact', 'armory', 'legacy']) {
      const grouped = data?.groups?.[category]
      map[category] = grouped ?? items.filter((quest) => quest.category === category)
    }
    return map
  }, [data?.groups, items])

  const counts = useMemo(() => {
    const ready = items.filter(
      (quest) => quest.status === 'completed' || quest.status === 'choice_required',
    ).length
    const active = items.filter((quest) => quest.status === 'active').length
    const available = items.filter((quest) => quest.status === 'available').length
    const claimed = items.filter((quest) => quest.status === 'claimed').length
    return { ready, active, available, claimed }
  }, [items])

  const titles = useMemo(() => {
    const set = new Set<string>([...(meQuery.data?.titles ?? [])])
    return [...set]
  }, [meQuery.data?.titles])

  if (questsQuery.isLoading && !data) {
    return (
      <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-5 lg:px-6">
        <div className="panel-surface p-5">
          <div className="h-5 w-56 animate-pulse rounded bg-white/10" />
          <div className="mt-3 h-3 w-96 animate-pulse rounded bg-white/5" />
        </div>
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {Array.from({ length: 6 }).map((_, index) => (
            <SkeletonCard key={index} />
          ))}
        </div>
      </div>
    )
  }
  if (questsQuery.isError && !data) {
    return (
      <div className="mx-auto max-w-3xl px-4 py-10">
        <ErrorState error={questsQuery.error} onRetry={() => void questsQuery.refetch()} />
      </div>
    )
  }

  const periodLabel =
    byCategory.weekly?.[0]?.period_key ?? byCategory.daily?.[0]?.period_key ?? null

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <QuestsHero
        campaign={campaign}
        activePathName={activePathName}
        periodLabel={periodLabel}
        profileXp={data?.profile_xp}
        counts={counts}
        titles={titles}
        onOpenJournal={() => setJournalOpen(true)}
      />

      <div className="flex flex-col gap-2 rounded-panel border border-line bg-surface/70 px-3 pt-1 lg:flex-row lg:items-center lg:justify-between">
        <Tabs
          items={TABS.map((item) => {
            const count =
              item.id === 'campaign'
                ? byCategory.campaign?.length
                : item.id === 'weekly'
                  ? byCategory.weekly?.length
                  : item.id === 'contracts'
                    ? byCategory.daily?.length
                    : item.id === 'jobs'
                      ? byCategory.job?.length
                      : item.id === 'contacts'
                        ? byCategory.contact?.length
                        : item.id === 'armory'
                          ? byCategory.armory?.length
                          : item.id === 'legacy'
                            ? byCategory.legacy?.length
                            : item.id === 'paths'
                              ? paths.length
                              : undefined
            return { ...item, count }
          })}
          value={tab}
          onChange={setTab}
          variant="underline"
          ariaLabel="Progression sections"
          className="min-w-0 flex-1"
        />
        <Button
          variant="ghost"
          size="sm"
          className="mb-1 shrink-0"
          leftIcon={<RefreshCw className="size-3.5" />}
          onClick={() => {
            void questsQuery.refetch()
            void pathsQuery.refetch()
            void contactsQuery.refetch()
          }}
          loading={questsQuery.isFetching || pathsQuery.isFetching}
        >
          Refresh
        </Button>
      </div>

      <div role="tabpanel" aria-label={`${tab} panel`} className="animate-fade-in">
        {tab === 'campaign' &&
          (campaign ? (
            <CampaignView
              quests={byCategory.campaign ?? []}
              campaign={campaign}
              activePath={activePath}
              activePathName={activePathName}
              contactNames={contactNames}
              nowMs={worldNow}
              actions={actions}
              onOpenJournal={() => setJournalOpen(true)}
            />
          ) : (
            <EmptyState title="Campaign progress unavailable" description="Refresh to load The Vault Files." />
          ))}

        {tab === 'paths' && (
          <PathsView
            paths={paths}
            campaign={campaign}
            activePath={activePath}
            contactNames={contactNames}
            quests={items}
            onOpenJobs={() => setTab('jobs')}
          />
        )}

        {tab === 'weekly' && (
          <QuestListPanel
            title="Weekly Missions"
            description="Auto-activated weekly objectives that reset at the start of each game week. Claim before the reset or completed rewards expire."
            icon={<CalendarClock className="size-4" />}
            tone="lavender-dim"
            quests={byCategory.weekly ?? []}
            contactNames={contactNames}
            nowMs={worldNow}
            actions={actions}
            emptyTitle="No weekly missions this cycle"
            emptyDescription="Weekly missions are selected deterministically each game week. Check back after the weekly reset."
          />
        )}

        {tab === 'contracts' && (
          <QuestListPanel
            title="Daily Contracts"
            description="Board contracts from the daily pool: accept up to 3 active slots, finish objectives and claim before the next game-day reset."
            icon={<FileText className="size-4" />}
            tone="lavender"
            quests={byCategory.daily ?? []}
            contactNames={contactNames}
            nowMs={worldNow}
            actions={actions}
            activeLimit={
              data
                ? {
                    label: 'Daily slots',
                    current: data.active_limits.daily_active,
                    max: data.active_limits.daily_max,
                  }
                : null
            }
            emptyTitle="No daily contracts available"
            emptyDescription="New daily contracts are drawn for each game day. Complete or let current ones expire to refresh your offers."
          />
        )}

        {tab === 'jobs' && (
          <QuestListPanel
            title="Path Job Board"
            description="Board jobs from the four skill paths. Accept up to 3 active job slots; path-specific jobs follow your declared path."
            icon={<Briefcase className="size-4" />}
            tone="lavender-dim"
            quests={byCategory.job ?? []}
            contactNames={contactNames}
            nowMs={worldNow}
            actions={actions}
            activeLimit={
              data
                ? {
                    label: 'Job slots',
                    current: data.active_limits.jobs_active,
                    max: data.active_limits.jobs_max,
                  }
                : null
            }
            showPathFilter
            emptyTitle="No path jobs in your pool"
            emptyDescription="Job offers refresh each game week. Declare a path at chapter 8 to focus more jobs toward your patrons."
          />
        )}

        {tab === 'contacts' && (
          <ContactQuestlinesPanel
            quests={byCategory.contact ?? []}
            contacts={contacts}
            contactNames={contactNames}
            nowMs={worldNow}
            actions={actions}
          />
        )}

        {tab === 'armory' && (
          <QuestListPanel
            title="Armory Challenges"
            description="Rotation challenges tied to the 4-week Armory cycle. Re-armed each rotation; completed challenges feed XP toward Armory Credits and Pass offers."
            icon={<Shield className="size-4" />}
            tone="lavender"
            quests={byCategory.armory ?? []}
            contactNames={contactNames}
            nowMs={worldNow}
            actions={actions}
            emptyTitle="No Armory challenges this rotation"
            emptyDescription="Armory challenges are generated deterministically for each rotation. Open the Armory page for offers and passes."
          />
        )}

        {tab === 'legacy' && (
          <QuestListPanel
            title="Legacy Contracts"
            description="Repeatable endgame contracts unlocked once any path capstone is claimed. Push high targets for continued rewards and mastery."
            icon={<Target className="size-4" />}
            quests={byCategory.legacy ?? []}
            contactNames={contactNames}
            nowMs={worldNow}
            actions={actions}
            locked={!campaign?.legacy_unlocked}
            lockedTitle="Legacy contracts are locked"
            lockedDescription="Complete any path capstone in campaign chapter 16 to unlock repeatable Legacy contracts. Declare a path at chapter 8 to begin its capstone chain."
            emptyTitle="No Legacy contracts available"
            emptyDescription="Legacy contracts appear once the Legacy pool is active after a capstone."
          />
        )}
      </div>

      <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-[10px] text-text3">
        <span className="inline-flex items-center gap-1">
          <ListChecks className="size-3" aria-hidden /> Quest kinds: {TABS.map((item) => questCategoryLabel(item.id === 'contracts' ? 'daily' : item.id === 'jobs' ? 'job' : item.id)).filter((value, index, list) => list.indexOf(value) === index).join(' · ')}
        </span>
        <span className="inline-flex items-center gap-1">
          <Sparkles className="size-3 text-lavender" aria-hidden /> Statuses:{' '}
          {['available', 'active', 'choice_required', 'completed', 'claimed', 'expired']
            .map((status) => questStatusMeta(status).label)
            .join(' · ')}
        </span>
        <span className="inline-flex items-center gap-1">
          <Route className="size-3" aria-hidden /> Switching paths never resets trust, quests, flags or journal history.
        </span>
        <span className="inline-flex items-center gap-1">
          <Users className="size-3" aria-hidden /> Contact trust and perks are managed in the Network tab.
        </span>
      </div>

      <JournalModal open={journalOpen} onClose={() => setJournalOpen(false)} />
    </div>
  )
}
