import { useMutation, useQueryClient } from '@tanstack/react-query'

import { errorMessage } from '../api/client'
import { questsApi } from '../api/endpoints'
import type { QuestClaimRewards, QuestView } from '../api/types'
import { formatQty, formatUsd } from '../lib/format'
import { invalidateProgression } from '../lib/invalidation'
import { useToast } from '../components/ui/ToastContext'

function rewardSummaryText(rewards: QuestClaimRewards): string {
  const parts: string[] = []
  const cash = rewards.cash.reduce((sum, row) => sum + row.amount_cents, 0)
  if (cash > 0) {
    parts.push(formatUsd(cash))
  }
  if (rewards.xp > 0) {
    parts.push(`${formatQty(rewards.xp)} XP`)
  }
  if (rewards.trust.length > 0) {
    parts.push(`${rewards.trust.length} trust grant${rewards.trust.length === 1 ? '' : 's'}`)
  }
  if (rewards.armory_credits > 0) {
    parts.push(`${formatQty(rewards.armory_credits)} Armory credits`)
  }
  if (rewards.loot.length > 0) {
    parts.push(`${rewards.loot.length} loot item${rewards.loot.length === 1 ? '' : 's'}`)
  }
  if (rewards.titles.length > 0) {
    parts.push(`${rewards.titles.length} title${rewards.titles.length === 1 ? '' : 's'}`)
  }
  if (rewards.unlocked_contacts.length > 0) {
    parts.push(`${rewards.unlocked_contacts.length} contact${rewards.unlocked_contacts.length === 1 ? '' : 's'} unlocked`)
  }
  return parts.length > 0 ? parts.join(' · ') : 'Quest updated'
}

export function useQuestActions() {
  const queryClient = useQueryClient()
  const toast = useToast()

  const accept = useMutation({
    mutationFn: async (quest: QuestView) => questsApi.accept(quest.id),
    onSuccess: (quest) => {
      invalidateProgression(queryClient)
      toast.success(`${quest.title} added to your active quests.`, 'Quest accepted')
    },
    onError: (error) => toast.error(errorMessage(error), 'Could not accept quest'),
  })

  const decline = useMutation({
    mutationFn: async (quest: QuestView) => questsApi.decline(quest.id),
    onSuccess: (quest) => {
      invalidateProgression(queryClient)
      toast.info(`${quest.title} declined for this cycle.`, 'Quest declined')
    },
    onError: (error) => toast.error(errorMessage(error), 'Could not decline quest'),
  })

  const claim = useMutation({
    mutationFn: async (quest: QuestView) => questsApi.claim(quest.id),
    onSuccess: (outcome) => {
      invalidateProgression(queryClient)
      toast.success(rewardSummaryText(outcome.rewards), `Rewards claimed · ${outcome.quest.title}`)
    },
    onError: (error) => toast.error(errorMessage(error), 'Could not claim reward'),
  })

  const choose = useMutation({
    mutationFn: async ({ quest, choice }: { quest: QuestView; choice: string }) =>
      questsApi.choose(quest.id, choice),
    onSuccess: (outcome) => {
      invalidateProgression(queryClient)
      toast.success(rewardSummaryText(outcome.rewards), 'Choice recorded in The Vault Files')
    },
    onError: (error) => toast.error(errorMessage(error), 'Could not record choice'),
  })

  const track = useMutation({
    mutationFn: async ({ quest, tracked }: { quest: QuestView; tracked: boolean }) =>
      questsApi.track(quest.id, tracked),
    onSuccess: (_result, variables) => {
      invalidateProgression(queryClient)
      toast.info(
        variables.tracked ? 'Pinned to your sticky quest tracker.' : 'Removed from the quest tracker.',
        variables.tracked ? 'Quest tracked' : 'Quest untracked',
      )
    },
    onError: (error) => toast.error(errorMessage(error), 'Could not update tracker'),
  })

  return { accept, decline, claim, choose, track }
}

export type QuestActions = ReturnType<typeof useQuestActions>
