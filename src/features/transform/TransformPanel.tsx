import { useState } from 'react'

import { UiTabs } from '@/components/ui/UiTabs'
import { FormatConvertTab } from '@/features/transform/FormatConvertTab'
import { TransformAlignTab } from '@/features/transform/TransformAlignTab'
import { TransformCleanTab } from '@/features/transform/TransformCleanTab'
import { TransformSplitTab } from '@/features/transform/TransformSplitTab'
import type { TaskOutcome } from '@/stores/taskQueue'
import type { TaskProgress } from '@/types/toolkit'

export interface TransformPanelProps {
  filePath: string
  fileVersion?: number
  delimiter: string
  busy: boolean
  onTaskStart: (taskId: string, label: string, inputPath?: string | null) => void
  onTaskProgress: (taskId: string, progress: TaskProgress) => void
  onTaskEnd: (taskId: string, outcome?: TaskOutcome) => void
  onNotify: (kind: 'info' | 'error', message: string) => void
}

type TransformSubTab = 'clean' | 'split' | 'align' | 'format'

const TRANSFORM_TABS: ReadonlyArray<{ id: TransformSubTab; label: string }> = [
  { id: 'clean', label: '基础清洗与转码' },
  { id: 'split', label: '拆分与合并' },
  { id: 'align', label: '列对齐与定长' },
  { id: 'format', label: 'JSON 与 .bin 互转' },
]

/** 清洗转码主面板：四个转换页签、分片/合并、列对齐与定长、格式互转。 */
export function TransformPanel({
  filePath,
  fileVersion = 0,
  delimiter,
  busy,
  onTaskStart,
  onTaskProgress,
  onTaskEnd,
  onNotify,
}: TransformPanelProps) {
  const [activeSubTab, setActiveSubTab] = useState<TransformSubTab>('clean')

  const callbacks = { onTaskStart, onTaskProgress, onTaskEnd, onNotify }

  return (
    <div className="flex flex-col gap-4">
      {/* 4 段胶囊子页签：一屏直达，消除长页面滚动 */}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <UiTabs
          value={activeSubTab}
          items={TRANSFORM_TABS}
          ariaLabel="清洗转码子视图"
          onChange={(next) => setActiveSubTab(next)}
        />
      </div>

      <div hidden={activeSubTab !== 'clean'}>
        <TransformCleanTab
          filePath={filePath}
          fileVersion={fileVersion}
          delimiter={delimiter}
          busy={busy}
          {...callbacks}
        />
      </div>
      <div hidden={activeSubTab !== 'split'}>
        <TransformSplitTab
          filePath={filePath}
          fileVersion={fileVersion}
          busy={busy}
          {...callbacks}
        />
      </div>
      <div hidden={activeSubTab !== 'align'}>
        <TransformAlignTab
          filePath={filePath}
          fileVersion={fileVersion}
          delimiter={delimiter}
          busy={busy}
          {...callbacks}
        />
      </div>
      <div hidden={activeSubTab !== 'format'}>
        <FormatConvertTab
          filePath={filePath}
          fileVersion={fileVersion}
          delimiter={delimiter}
          busy={busy}
          {...callbacks}
        />
      </div>
    </div>
  )
}
