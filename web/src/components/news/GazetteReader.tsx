import type { GazetteIssue } from '../../api/types'
import { GazetteAnalystSections } from './gazette/GazetteAnalystSections'
import { GazetteCover } from './gazette/GazetteCover'
import { GazetteLeagueSections } from './gazette/GazetteLeagueSections'
import { GazetteTopSections } from './gazette/GazetteTopSections'

export function GazetteReader({
  issue,
  onBack,
  onOpenArticle,
}: {
  issue: GazetteIssue
  onBack: () => void
  onOpenArticle: (id: string) => void
}) {
  return (
    <article className="space-y-4">
      <GazetteCover issue={issue} onBack={onBack} />

      <div className="grid gap-4 xl:grid-cols-2 xl:items-start">
        <GazetteTopSections issue={issue} onOpenArticle={onOpenArticle} />
        <GazetteLeagueSections issue={issue} />
        <GazetteAnalystSections issue={issue} />
      </div>
    </article>
  )
}
