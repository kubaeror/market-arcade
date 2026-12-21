import { Shield, RefreshCw } from 'lucide-react'

import { useQuestActions } from '../../hooks/useQuestActions'
import { useArmoryChallenges } from '../../hooks/progressionQueries'
import { useContacts } from '../../hooks/queries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { Button } from '../ui/Button'
import { SkeletonCard } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { QuestCard } from '../quests/QuestCard'
import { Panel } from '../ui/Card'

export function ArmoryChallengesPanel() {
  const challengesQuery = useArmoryChallenges()
  const contactsQuery = useContacts()
  const worldNow = useWorldNow()
  const actions = useQuestActions()
  const contactNames = Object.fromEntries(
    (contactsQuery.data?.items ?? []).map((contact) => [contact.id, contact.name]),
  )
  const items = challengesQuery.data?.items ?? []
  const rotation = challengesQuery.data?.rotation

  return (
    <Panel
      tone="lavender"
      icon={<Shield className="size-4" />}
      title="Armory challenges"
      subtitle={
        rotation
          ? `Rotation #${rotation.rotation_index} · ${rotation.theme} · re-armed each 4-week rotation`
          : 'Rotation challenges feed XP into active passes'
      }
      action={
        <Button
          variant="ghost"
          size="sm"
          leftIcon={<RefreshCw className="size-3.5" />}
          onClick={() => void challengesQuery.refetch()}
          loading={challengesQuery.isFetching}
          aria-label="Refresh Armory challenges"
        />
      }
    >
      {challengesQuery.isLoading ? (
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {Array.from({ length: 3 }).map((_, index) => (
            <SkeletonCard key={index} />
          ))}
        </div>
      ) : challengesQuery.isError ? (
        <ErrorState error={challengesQuery.error} compact onRetry={() => void challengesQuery.refetch()} />
      ) : items.length === 0 ? (
        <EmptyState
          icon={<Shield className="size-5" />}
          title="No Armory challenges this rotation"
          description="Six deterministic challenges are generated for each 4-week Armory rotation. Complete them for XP and rewards that advance active passes."
          className="py-8"
        />
      ) : (
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {items.map((quest) => (
            <QuestCard
              key={quest.id}
              quest={quest}
              contactNames={contactNames}
              nowMs={worldNow}
              actions={actions}
              highlight={quest.status === 'completed' || quest.status === 'choice_required'}
            />
          ))}
        </div>
      )}
    </Panel>
  )
}
