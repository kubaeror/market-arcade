import type { QuestView } from '../../api/types'

export function progressLabel(quests: QuestView[]): string {
  if (quests.length === 0) {
    return ''
  }
  const active = quests.filter((q) => q.status === 'active').length
  const completed = quests.filter((q) => q.status === 'completed' || q.status === 'choice_required').length
  const claimed = quests.filter((q) => q.status === 'claimed').length
  const parts = [`${quests.length} quest${quests.length === 1 ? '' : 's'}`]
  if (active > 0) parts.push(`${active} active`)
  if (completed > 0) parts.push(`${completed} awaiting claim`)
  if (claimed > 0) parts.push(`${claimed} claimed`)
  return parts.join(' · ')
}
