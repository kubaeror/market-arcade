import { useMemo, useState } from 'react'
import { Users } from 'lucide-react'

import type { Contact, QuestView } from '../../api/types'
import type { QuestActions } from '../../hooks/useQuestActions'
import { humanizeKey } from '../../lib/format'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Select } from '../ui/Select'
import { EmptyState } from '../ui/States'
import { QuestCard } from './QuestCard'

export function ContactQuestlinesPanel({
  quests,
  contacts,
  contactNames,
  nowMs,
  actions,
}: {
  quests: QuestView[]
  contacts: Contact[]
  contactNames: Record<string, string>
  nowMs: number
  actions: QuestActions
}) {
  const [contactFilter, setContactFilter] = useState('all')

  const groups = useMemo(() => {
    const map = new Map<string, QuestView[]>()
    for (const quest of quests) {
      const key = quest.contact_questline ?? quest.giver
      const list = map.get(key) ?? []
      list.push(quest)
      map.set(key, list)
    }
    for (const list of map.values()) {
      list.sort((a, b) => (a.milestone ?? 99) - (b.milestone ?? 99) || a.id.localeCompare(b.id))
    }
    return [...map.entries()].sort((a, b) => {
      const aName = contactNames[a[0]] ?? a[0]
      const bName = contactNames[b[0]] ?? b[0]
      return aName.localeCompare(bName)
    })
  }, [quests, contactNames])

  const visibleGroups = useMemo(
    () => (contactFilter === 'all' ? groups : groups.filter(([key]) => key === contactFilter)),
    [groups, contactFilter],
  )

  const options = [
    { value: 'all', label: `All contacts with quests (${groups.length})` },
    ...groups.map(([key]) => ({
      value: key,
      label: contactNames[key] ?? humanizeKey(key),
    })),
  ]

  return (
    <div className="space-y-4">
      <div className="panel-surface flex flex-col gap-3 p-4 lg:flex-row lg:items-center lg:justify-between">
        <div className="flex items-start gap-3">
          <span className="flex size-10 shrink-0 items-center justify-center rounded-xl border border-lavender-dim/30 bg-lavender-dim/10 text-lavender-dim">
            <Users className="size-5" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-base font-semibold text-text">Contact Questlines</h2>
            <p className="mt-0.5 max-w-2xl text-xs leading-relaxed text-text2">
              Each contact’s questline builds trust through intro and milestone quests. Completing them raises trust
              tiers, unlocks perks and adds entries to The Vault Files.
            </p>
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Select
            value={contactFilter}
            onChange={setContactFilter}
            size="sm"
            aria-label="Filter by contact questline"
            containerClassName="w-64"
            options={options}
          />
          {contactFilter !== 'all' && (
            <Button variant="ghost" size="sm" onClick={() => setContactFilter('all')}>
              Show all
            </Button>
          )}
        </div>
      </div>

      {visibleGroups.length === 0 ? (
        <EmptyState
          icon={<Users className="size-5" />}
          title="No contact questline quests in your pool"
          description="Meet contacts through The Vault Files campaign or alternative milestones to unlock their questlines. Unlocked intro quests auto-activate and appear here."
        />
      ) : (
        <div className="space-y-4">
          {visibleGroups.map(([key, list]) => {
            const contact = contacts.find((item) => item.id === key)
            const name = contact?.name ?? contactNames[key] ?? humanizeKey(key)
            const activeCount = list.filter((quest) =>
              ['active', 'choice_required', 'completed'].includes(quest.status),
            ).length
            const claimedCount = list.filter((quest) => quest.status === 'claimed').length
            return (
              <section key={key} className="space-y-2.5" data-testid="questline-group" data-contact={key}>
                <header className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-line bg-surface/70 px-3 py-2.5">
                  <div className="flex min-w-0 items-center gap-2.5">
                    {contact ? (
                      <Avatar
                        initials={contact.avatar.initials}
                        color={contact.avatar.color}
                        accent={contact.avatar.accent}
                        size="sm"
                      />
                    ) : (
                      <Avatar initials={name.slice(0, 2).toUpperCase()} color="#27506e" accent="#b7a7ff" size="sm" />
                    )}
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <h3 className="truncate font-display text-sm font-semibold text-text">{name}</h3>
                        {contact && (
                          <Badge tone={contact.unlocked ? 'lavender-dim' : 'outline'}>
                            {contact.unlocked ? `Trust L${contact.level}` : 'Locked contact'}
                          </Badge>
                        )}
                        <Badge tone="outline">{list.length} quest{list.length === 1 ? '' : 's'}</Badge>
                        {activeCount > 0 && <Badge tone="lavender">{activeCount} active/ready</Badge>}
                        {claimedCount > 0 && (
                          <Badge tone="profit">
                            {claimedCount} claimed
                          </Badge>
                        )}
                      </div>
                      <p className="mt-0.5 truncate text-[10px] text-text3">
                        {contact?.role ?? humanizeKey(key)}
                        {contact?.firm ? ` · ${contact.firm}` : ''}
                      </p>
                    </div>
                  </div>
                  {contact && contact.unlocked && contact.level < 5 && (
                    <span className="text-[10px] text-text3">
                      Next trust tier at{' '}
                      <span className="num text-text2">
                        {contact.trust_thresholds.find((t) => t.level === contact.level + 1)?.xp_required ??
                          contact.next_level_xp ??
                          '—'}
                      </span>{' '}
                      XP
                    </span>
                  )}
                </header>
                <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
                  {list.map((quest) => (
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
              </section>
            )
          })}
        </div>
      )}
    </div>
  )
}
