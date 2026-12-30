import { GameCaseOddsTable } from '../../components/games/GameCaseOddsTable'
import type { useGameCaseDetailPage } from './useGameCaseDetailPage'

type PageState = ReturnType<typeof useGameCaseDetailPage>

export function GameCaseDetailOdds({
  dropTable,
  dropLookup,
}: {
  dropTable: PageState['dropTable']
  dropLookup: PageState['dropLookup']
}) {
  return (
    <section className="min-w-0 space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="font-display text-sm font-semibold text-white">
          Explicit drop table
        </h2>
        <span className="num text-[11px] text-text3">
          {dropTable.length} entries · probabilities sum to 100.00%
        </span>
      </div>
      <GameCaseOddsTable entries={dropTable} lookup={dropLookup} />
    </section>
  )
}
