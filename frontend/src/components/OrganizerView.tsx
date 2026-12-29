import { useMemo, useState } from 'react'
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  CheckSquare,
  ChevronDown,
  ChevronUp,
  ExternalLink,
  FileText,
  FolderInput,
  FolderOpen,
  FolderTree,
  Layers,
  List,
  Play,
  RefreshCw,
  RotateCcw,
  Search,
  ShieldCheck,
  Sparkles,
  Tag,
} from 'lucide-react'
import { formatBytes, formatDateTime } from '../api'
import type { OrganizationPlan, PlanItem, ScanSummary, TidySettings } from '../types'

interface Props {
  plan: OrganizationPlan | null
  scanSummary: ScanSummary | null
  settings: TidySettings | null
  sourceDir: string
  targetRoot: string
  mode: 'existing' | 'auto_cluster' | 'hybrid'
  busy: boolean
  canUndo: boolean
  onSourceDirChange: (v: string) => void
  onTargetRootChange: (v: string) => void
  onModeChange: (v: 'existing' | 'auto_cluster' | 'hybrid') => void
  onBrowseSource: () => void
  onBrowseTarget: () => void
  onAnalyze: () => void
  onRunDemo: () => void
  onThresholdChange: (val: number) => void
  onPatchItem: (
    itemId: string,
    patch: {
      target_folder?: string
      use_standard_name?: boolean
      selected?: boolean
    },
  ) => void
  onBulkUpdate: (payload: {
    item_ids: string[]
    target_folder?: string
    use_standard_name?: boolean
    selected?: boolean
  }) => void
  onRevealPath: (path: string) => void
  onApplySelected: () => void
  onUndoLatest: () => void
}

type FilterTab = 'all' | 'recommended' | 'review' | 'duplicate' | 'applied'

export function OrganizerView({
  plan,
  scanSummary,
  settings,
  sourceDir,
  targetRoot,
  mode,
  busy,
  canUndo,
  onSourceDirChange,
  onTargetRootChange,
  onModeChange,
  onBrowseSource,
  onBrowseTarget,
  onAnalyze,
  onRunDemo,
  onThresholdChange,
  onPatchItem,
  onBulkUpdate,
  onRevealPath,
  onApplySelected,
  onUndoLatest,
}: Props) {
  const [filter, setFilter] = useState<FilterTab>('all')
  const [searchText, setSearchText] = useState('')
  const [viewMode, setViewMode] = useState<'list' | 'tree'>('list')
  const [selectedItemId, setSelectedItemId] = useState<string | null>(null)
  const [customFolderInput, setCustomFolderInput] = useState('')
  const [bulkFolder, setBulkFolder] = useState('')
  const [expandExcerpt, setExpandExcerpt] = useState(false)

  const knownFolders = useMemo(() => {
    const set = new Set<string>()
    settings?.categories.forEach((c) => set.add(c.folder))
    plan?.items.forEach((i) => set.add(i.target_folder))
    set.add(settings?.review_folder || '99. Review')
    return Array.from(set).sort()
  }, [settings, plan])

  const filteredItems = useMemo(() => {
    if (!plan) return []
    const q = searchText.trim().toLowerCase()
    return plan.items.filter((it) => {
      if (filter !== 'all' && it.status !== filter) return false
      if (!q) return true
      return (
        it.filename.toLowerCase().includes(q) ||
        it.target_folder.toLowerCase().includes(q) ||
        it.target_filename.toLowerCase().includes(q) ||
        it.keywords.some((k) => k.toLowerCase().includes(q)) ||
        it.text_preview.toLowerCase().includes(q)
      )
    })
  }, [plan, filter, searchText])

  const selectedItem: PlanItem | null = useMemo(() => {
    if (!plan || plan.items.length === 0) return null
    return plan.items.find((i) => i.item_id === selectedItemId) ?? filteredItems[0] ?? plan.items[0]
  }, [plan, selectedItemId, filteredItems])

  const selectedItems = useMemo(
    () => (plan ? plan.items.filter((i) => i.selected && i.status !== 'applied') : []),
    [plan],
  )
  const selectedToApplyCount = selectedItems.length

  const selectableFilteredIds = useMemo(
    () => filteredItems.filter((i) => i.status !== 'applied').map((i) => i.item_id),
    [filteredItems],
  )

  const scoreColor = (item: PlanItem) => {
    if (item.status === 'duplicate') return 'text-amber-300 bg-amber-500/15 border-amber-500/30'
    if (item.status === 'applied') return 'text-emerald-300 bg-emerald-500/15 border-emerald-500/30'
    if (item.manual_override) return 'text-sky-200 bg-sky-500/20 border-sky-400/40'
    if (item.score >= (plan?.threshold ?? 85))
      return 'text-indigo-200 bg-indigo-500/20 border-indigo-400/40'
    return 'text-slate-300 bg-slate-800 border-slate-700'
  }

  return (
    <div className="space-y-5">
      {/* 경로 선택 및 분석 컨트롤 */}
      <div className="rounded-2xl border border-slate-800/90 bg-slate-900/70 p-4 shadow-lg">
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-3 items-end">
          <div className="lg:col-span-4">
            <label className="block text-[11px] font-medium text-slate-400 mb-1">
              정리할 폴더 (Before · 원본)
            </label>
            <div className="flex gap-1.5">
              <input
                value={sourceDir}
                onChange={(e) => onSourceDirChange(e.target.value)}
                placeholder="/Users/.../Downloads"
                className="w-full rounded-xl border border-slate-700/80 bg-slate-950/90 px-3 py-2 text-xs font-mono text-slate-100 focus:border-indigo-500 focus:outline-none"
              />
              <button
                onClick={onBrowseSource}
                title="폴더 찾기"
                className="rounded-xl border border-slate-700 bg-slate-800 px-2.5 text-slate-300 hover:bg-slate-700"
              >
                <FolderOpen className="w-4 h-4" />
              </button>
            </div>
          </div>

          <div className="lg:col-span-4">
            <label className="block text-[11px] font-medium text-slate-400 mb-1">
              정리 목적지 폴더 (After · Organized)
            </label>
            <div className="flex gap-1.5">
              <input
                value={targetRoot}
                onChange={(e) => onTargetRootChange(e.target.value)}
                placeholder="/Users/.../Organized"
                className="w-full rounded-xl border border-slate-700/80 bg-slate-950/90 px-3 py-2 text-xs font-mono text-slate-100 focus:border-indigo-500 focus:outline-none"
              />
              <button
                onClick={onBrowseTarget}
                title="폴더 찾기"
                className="rounded-xl border border-slate-700 bg-slate-800 px-2.5 text-slate-300 hover:bg-slate-700"
              >
                <FolderOpen className="w-4 h-4" />
              </button>
            </div>
          </div>

          <div className="lg:col-span-2">
            <label className="block text-[11px] font-medium text-slate-400 mb-1">분류 모드</label>
            <select
              value={mode}
              onChange={(e) => onModeChange(e.target.value as 'existing' | 'auto_cluster' | 'hybrid')}
              className="w-full rounded-xl border border-slate-700/80 bg-slate-950/90 px-3 py-2 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
            >
              <option value="hybrid">Hybrid (기존+군집)</option>
              <option value="existing">Mode A: 기존 폴더</option>
              <option value="auto_cluster">Mode B: AI 군집 생성</option>
            </select>
          </div>

          <div className="lg:col-span-2 flex gap-2">
            <button
              disabled={busy || !sourceDir || !targetRoot}
              onClick={onAnalyze}
              className="w-full inline-flex items-center justify-center gap-1.5 rounded-xl bg-indigo-600 px-3 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40 transition"
            >
              <RefreshCw className={`w-3.5 h-3.5 ${busy ? 'animate-spin' : ''}`} />
              미리보기 분석
            </button>
          </div>
        </div>

        <div className="mt-3 flex flex-wrap items-center justify-between gap-2 pt-3 border-t border-slate-800/80">
          <div className="flex flex-wrap items-center gap-2 text-xs text-slate-400">
            <span className="inline-flex items-center gap-1 text-emerald-400 font-medium">
              <ShieldCheck className="w-3.5 h-3.5" /> Dry Run 기본 적용 · 자동 삭제 금지
            </span>
            {scanSummary && scanSummary.total_excluded > 0 && (
              <span className="rounded-full border border-slate-700 bg-slate-800/70 px-2.5 py-0.5 text-[11px] text-slate-300">
                안전장치 제외 {scanSummary.total_excluded}건 (
                {Object.entries(scanSummary.excluded_breakdown)
                  .map(([k, v]) => `${k}: ${v}`)
                  .join(', ')}
                )
              </span>
            )}
            {scanSummary && (
              <span className="text-[11px] text-slate-500">
                {scanSummary.duration_ms}ms · {scanSummary.embedding_backend_used}
              </span>
            )}
          </div>
          <button
            disabled={busy}
            onClick={onRunDemo}
            className="inline-flex items-center gap-1.5 rounded-lg border border-indigo-500/40 bg-indigo-500/10 px-3 py-1.5 text-xs font-medium text-indigo-300 hover:bg-indigo-500/20 disabled:opacity-40 transition"
          >
            <Sparkles className="w-3.5 h-3.5" />
            기획서 시나리오 데모 파일셋 생성 &amp; 분석
          </button>
        </div>
      </div>

      {!plan ? (
        <div className="rounded-2xl border border-dashed border-slate-800 bg-slate-900/40 p-12 text-center">
          <Sparkles className="w-10 h-10 text-indigo-400 mx-auto mb-3 opacity-80" />
          <h3 className="text-base font-semibold text-white">
            정리할 폴더를 선택하고 AI 분석 미리보기를 실행해 보세요
          </h3>
          <p className="text-xs text-slate-400 mt-1.5 max-w-lg mx-auto">
            PDF, PPTX, DOCX, XLSX, HWPX, 이미지(OCR), 코드, 압축파일 내부를 로컬 AI가 직접 읽고
            프로젝트별로 분류합니다. 실제 파일은 승인 전까지 절대 변경되지 않습니다.
          </p>
          <button
            disabled={busy}
            onClick={onRunDemo}
            className="mt-5 inline-flex items-center gap-2 rounded-xl bg-indigo-600 px-5 py-2.5 text-xs font-semibold text-white hover:bg-indigo-500 transition"
          >
            <Sparkles className="w-4 h-4" /> 샌드박스 데모로 바로 체험하기
          </button>
        </div>
      ) : (
        <>
          {/* KPI 카드 + 기준 점수 슬라이더 */}
          <div className="grid grid-cols-2 lg:grid-cols-5 gap-3">
            <div className="rounded-2xl border border-slate-800 bg-slate-900/70 p-4">
              <div className="text-xs text-slate-400">전체 파일</div>
              <div className="text-2xl font-bold text-white mt-1">{plan.total_files}</div>
            </div>
            <div className="rounded-2xl border border-slate-800 bg-slate-900/70 p-4">
              <div className="text-xs text-slate-400">정리 완료</div>
              <div className="text-2xl font-bold text-emerald-400 mt-1">{plan.applied_count}</div>
            </div>
            <div className="rounded-2xl border border-slate-800 bg-slate-900/70 p-4">
              <div className="text-xs text-slate-400">검토 필요</div>
              <div className="text-2xl font-bold text-amber-300 mt-1">{plan.review_count}</div>
            </div>
            <div className="rounded-2xl border border-slate-800 bg-slate-900/70 p-4">
              <div className="text-xs text-slate-400">중복 / 버전 그룹</div>
              <div className="text-2xl font-bold text-sky-300 mt-1">
                {plan.duplicate_count}
                <span className="text-xs font-normal text-slate-400 ml-1.5">
                  / {plan.version_groups.length}그룹
                </span>
              </div>
            </div>
            <div className="col-span-2 lg:col-span-1 rounded-2xl border border-indigo-500/30 bg-indigo-950/20 p-4">
              <div className="flex items-center justify-between text-xs">
                <span className="text-slate-300">자동 분류 기준 점수</span>
                <span className="font-bold text-indigo-300">{Math.round(plan.threshold)}점</span>
              </div>
              <input
                type="range"
                min={40}
                max={95}
                step={1}
                value={Math.round(plan.threshold)}
                onChange={(e) => onThresholdChange(Number(e.target.value))}
                className="w-full mt-2.5 accent-indigo-500 cursor-pointer"
              />
              <div className="flex justify-between text-[10px] text-slate-500 mt-0.5">
                <span>40</span>
                <span>기본 85</span>
                <span>95</span>
              </div>
            </div>
          </div>

          {/* 필터 바 · 검색 입력 · 보기 전환 */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-2">
              <div className="inline-flex rounded-xl border border-slate-800 bg-slate-900/80 p-1 gap-1">
                {(
                  [
                    ['all', `전체 (${plan.total_files})`],
                    ['recommended', `추천 (${plan.recommended_count})`],
                    ['review', `검토 필요 (${plan.review_count})`],
                    ['duplicate', `중복 (${plan.duplicate_count})`],
                    ['applied', `완료 (${plan.applied_count})`],
                  ] as [FilterTab, string][]
                ).map(([tab, label]) => (
                  <button
                    key={tab}
                    onClick={() => setFilter(tab)}
                    className={`rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                      filter === tab
                        ? 'bg-indigo-600 text-white shadow'
                        : 'text-slate-400 hover:text-slate-200'
                    }`}
                  >
                    {label}
                  </button>
                ))}
              </div>

              <div className="relative">
                <Search className="w-3.5 h-3.5 text-slate-500 absolute left-2.5 top-1/2 -translate-y-1/2" />
                <input
                  value={searchText}
                  onChange={(e) => setSearchText(e.target.value)}
                  placeholder="파일명·폴더·키워드 필터..."
                  className="w-52 rounded-xl border border-slate-800 bg-slate-900/90 pl-8 pr-3 py-1.5 text-xs text-slate-100 placeholder:text-slate-500 focus:border-indigo-500 focus:outline-none"
                />
              </div>
            </div>

            <div className="inline-flex rounded-xl border border-slate-800 bg-slate-900/80 p-1 gap-1">
              <button
                onClick={() => setViewMode('list')}
                className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium ${
                  viewMode === 'list' ? 'bg-slate-800 text-white' : 'text-slate-400 hover:text-white'
                }`}
              >
                <List className="w-3.5 h-3.5" /> 파일 목록
              </button>
              <button
                onClick={() => setViewMode('tree')}
                className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium ${
                  viewMode === 'tree' ? 'bg-slate-800 text-white' : 'text-slate-400 hover:text-white'
                }`}
              >
                <FolderTree className="w-3.5 h-3.5" /> Before / After 트리
              </button>
            </div>
          </div>

          {/* 빠른 일괄 선택 및 일괄 폴더 변경 툴바 */}
          {viewMode === 'list' && (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-slate-800/80 bg-slate-900/50 px-3.5 py-2 text-xs">
              <div className="flex flex-wrap items-center gap-1.5">
                <span className="inline-flex items-center gap-1 text-[11px] text-slate-400 mr-1">
                  <CheckSquare className="w-3.5 h-3.5 text-indigo-400" />
                  선택됨 <strong className="text-white">{selectedToApplyCount}</strong>개
                </span>
                <button
                  disabled={selectableFilteredIds.length === 0}
                  onClick={() => onBulkUpdate({ item_ids: selectableFilteredIds, selected: true })}
                  className="rounded-lg border border-slate-700 bg-slate-800/80 px-2.5 py-1 text-[11px] text-slate-200 hover:bg-slate-700 disabled:opacity-40"
                >
                  현재 목록 전체 선택
                </button>
                <button
                  disabled={selectedToApplyCount === 0}
                  onClick={() =>
                    onBulkUpdate({
                      item_ids: selectedItems.map((i) => i.item_id),
                      selected: false,
                    })
                  }
                  className="rounded-lg border border-slate-700 bg-slate-800/80 px-2.5 py-1 text-[11px] text-slate-300 hover:bg-slate-700 disabled:opacity-40"
                >
                  선택 해제
                </button>
                <button
                  disabled={selectedToApplyCount === 0}
                  onClick={() =>
                    onBulkUpdate({
                      item_ids: selectedItems.map((i) => i.item_id),
                      use_standard_name: true,
                    })
                  }
                  className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-1 text-[11px] text-emerald-300 hover:bg-emerald-500/20 disabled:opacity-40"
                >
                  선택 항목 표준 파일명 적용
                </button>
              </div>

              {selectedToApplyCount > 0 && (
                <div className="flex flex-wrap items-center gap-1.5">
                  <FolderInput className="w-3.5 h-3.5 text-indigo-400" />
                  <select
                    value={bulkFolder}
                    onChange={(e) => setBulkFolder(e.target.value)}
                    className="rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1 text-[11px] text-slate-100 focus:border-indigo-500 focus:outline-none max-w-[240px]"
                  >
                    <option value="">선택한 {selectedToApplyCount}개 폴더 일괄 변경...</option>
                    {knownFolders.map((f) => (
                      <option key={f} value={f}>
                        {f}
                      </option>
                    ))}
                  </select>
                  <button
                    disabled={!bulkFolder}
                    onClick={() => {
                      if (!bulkFolder) return
                      onBulkUpdate({
                        item_ids: selectedItems.map((i) => i.item_id),
                        target_folder: bulkFolder,
                      })
                      setBulkFolder('')
                    }}
                    className="rounded-lg bg-indigo-600 px-2.5 py-1 text-[11px] font-semibold text-white hover:bg-indigo-500 disabled:opacity-40"
                  >
                    일괄 변경
                  </button>
                </div>
              )}
            </div>
          )}

          {/* 메인 미리보기 영역 */}
          {viewMode === 'tree' ? (
            <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
              <div className="rounded-2xl border border-slate-800 bg-slate-900/60 p-4">
                <h4 className="text-xs font-semibold uppercase tracking-wider text-slate-400 mb-3">
                  Before · 정리 전 ({plan.source_dir})
                </h4>
                <div className="space-y-1.5 max-h-[480px] overflow-y-auto pr-1">
                  {plan.items.map((item) => (
                    <div
                      key={item.item_id}
                      className="flex items-center justify-between rounded-lg bg-slate-950/70 px-3 py-2 text-xs border border-slate-800/60"
                    >
                      <span className="truncate text-slate-200 font-medium">{item.filename}</span>
                      <span className="text-[11px] text-slate-500 shrink-0 ml-2">
                        {item.status === 'applied' ? '이동됨' : `${item.score.toFixed(0)}점`}
                      </span>
                    </div>
                  ))}
                </div>
              </div>

              <div className="rounded-2xl border border-indigo-500/30 bg-slate-900/60 p-4">
                <h4 className="text-xs font-semibold uppercase tracking-wider text-indigo-300 mb-3">
                  After · AI 추천 폴더 트리 ({plan.target_root})
                </h4>
                <div className="space-y-3 max-h-[480px] overflow-y-auto pr-1">
                  {Object.entries(plan.folder_tree).map(([folder, files]) => (
                    <div
                      key={folder}
                      className="rounded-xl border border-slate-800 bg-slate-950/70 p-3"
                    >
                      <div className="flex items-center justify-between text-xs font-semibold text-indigo-300 mb-2">
                        <span className="flex items-center gap-1.5">
                          <FolderTree className="w-3.5 h-3.5" /> {folder}
                        </span>
                        <span className="text-[11px] text-slate-400">{files.length}개</span>
                      </div>
                      <ul className="space-y-1 pl-4">
                        {files.map((fname, idx) => (
                          <li
                            key={`${folder}-${fname}-${idx}`}
                            className="text-xs text-slate-300 flex items-center gap-1.5"
                          >
                            <FileText className="w-3 h-3 text-slate-500 shrink-0" />
                            <span className="truncate">{fname}</span>
                          </li>
                        ))}
                      </ul>
                    </div>
                  ))}
                </div>
              </div>
            </div>
          ) : (
            <div className="grid grid-cols-1 xl:grid-cols-12 gap-4">
              {/* 좌측 파일 리스트 */}
              <div className="xl:col-span-7 rounded-2xl border border-slate-800 bg-slate-900/60 overflow-hidden">
                <div className="divide-y divide-slate-800/80 max-h-[560px] overflow-y-auto">
                  {filteredItems.length === 0 ? (
                    <div className="p-10 text-center text-xs text-slate-500">
                      선택한 조건에 해당하는 파일이 없습니다.
                    </div>
                  ) : (
                    filteredItems.map((item) => {
                      const isActive = selectedItem?.item_id === item.item_id
                      return (
                        <div
                          key={item.item_id}
                          onClick={() => {
                            setSelectedItemId(item.item_id)
                            setCustomFolderInput(item.target_folder)
                            setExpandExcerpt(false)
                          }}
                          className={`flex items-center gap-3 px-4 py-3 cursor-pointer transition ${
                            isActive
                              ? 'bg-indigo-500/10 border-l-2 border-indigo-400'
                              : 'hover:bg-slate-800/40'
                          }`}
                        >
                          <input
                            type="checkbox"
                            checked={item.selected}
                            disabled={item.status === 'applied'}
                            onClick={(e) => e.stopPropagation()}
                            onChange={(e) =>
                              onPatchItem(item.item_id, { selected: e.target.checked })
                            }
                            className="rounded border-slate-600 bg-slate-900 text-indigo-500 focus:ring-indigo-500"
                          />
                          <div className="min-w-0 flex-1">
                            <div className="flex items-center gap-2">
                              <span className="text-sm font-medium text-slate-100 truncate">
                                {item.filename}
                              </span>
                              {item.manual_override && (
                                <span className="rounded bg-sky-500/15 px-1.5 py-0.5 text-[10px] text-sky-300">
                                  수동 지정
                                </span>
                              )}
                              {item.use_standard_name && (
                                <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] text-emerald-300">
                                  표준명
                                </span>
                              )}
                              {item.version_group_id && (
                                <span className="rounded bg-indigo-500/15 px-1.5 py-0.5 text-[10px] text-indigo-300">
                                  버전
                                </span>
                              )}
                            </div>
                            <div className="flex items-center gap-1.5 text-xs text-slate-400 mt-0.5 truncate">
                              <ArrowRight className="w-3 h-3 text-indigo-400 shrink-0" />
                              <span className="text-indigo-200/90 truncate">
                                {item.target_folder}
                              </span>
                              {item.target_filename !== item.filename && (
                                <span className="text-emerald-300/90 truncate">
                                  / {item.target_filename}
                                </span>
                              )}
                            </div>
                            <div className="flex items-center gap-3 text-[10px] text-slate-500 mt-0.5">
                              {item.size_bytes > 0 && <span>{formatBytes(item.size_bytes)}</span>}
                              {item.modified_at && <span>{formatDateTime(item.modified_at)}</span>}
                              {item.extraction_method && <span>{item.extraction_method}</span>}
                            </div>
                          </div>
                          <span
                            className={`shrink-0 rounded-full border px-2.5 py-1 text-xs font-semibold ${scoreColor(
                              item,
                            )}`}
                          >
                            {item.status === 'duplicate'
                              ? '중복'
                              : item.status === 'applied'
                                ? '완료'
                                : `${Math.round(item.score)}점`}
                          </span>
                        </div>
                      )
                    })
                  )}
                </div>
              </div>

              {/* 우측 파일 상세 정보 & 간편 수정 인스펙터 */}
              <div className="xl:col-span-5 rounded-2xl border border-slate-800 bg-slate-900/70 p-4 space-y-4">
                {!selectedItem ? (
                  <div className="p-8 text-center text-xs text-slate-500">
                    왼쪽 목록에서 파일을 선택하면 상세 정보와 AI 분석 근거를 확인하고 수정할 수 있습니다.
                  </div>
                ) : (
                  <>
                    <div>
                      <div className="flex items-start justify-between gap-2">
                        <h4 className="text-sm font-semibold text-white break-all">
                          {selectedItem.filename}
                        </h4>
                        <span
                          className={`shrink-0 rounded-full border px-2 py-0.5 text-[11px] font-semibold ${scoreColor(
                            selectedItem,
                          )}`}
                        >
                          {selectedItem.score.toFixed(1)}점
                        </span>
                      </div>
                      <p className="text-[11px] text-slate-400 mt-1">{selectedItem.reason}</p>

                      {/* 파일 메타데이터 요약 + OS 폴더에서 보기 버튼 */}
                      <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2 rounded-xl border border-slate-800/80 bg-slate-950/60 px-3 py-2 text-[11px]">
                        <div className="flex flex-wrap gap-x-3 gap-y-0.5 text-slate-400">
                          <span>크기: {formatBytes(selectedItem.size_bytes)}</span>
                          <span>수정: {formatDateTime(selectedItem.modified_at)}</span>
                          {selectedItem.sha256 && (
                            <span className="font-mono">SHA: {selectedItem.sha256.slice(0, 10)}</span>
                          )}
                          {selectedItem.extraction_method && (
                            <span>추출: {selectedItem.extraction_method}</span>
                          )}
                        </div>
                        <button
                          onClick={() =>
                            onRevealPath(
                              selectedItem.status === 'applied'
                                ? selectedItem.target_path
                                : selectedItem.source_path,
                            )
                          }
                          className="inline-flex items-center gap-1 rounded-lg border border-slate-700 bg-slate-800 px-2 py-1 text-[10px] text-slate-200 hover:border-indigo-500/50 hover:text-white"
                        >
                          <ExternalLink className="w-3 h-3" /> 폴더에서 보기
                        </button>
                      </div>

                      {/* Before -> After 전체 경로 비교 */}
                      <div className="mt-2 rounded-xl border border-slate-800/80 bg-slate-950/50 px-3 py-2 text-[10px] font-mono space-y-1">
                        <div className="text-slate-500 truncate" title={selectedItem.source_path}>
                          Before: {selectedItem.source_path}
                        </div>
                        <div className="text-indigo-300 truncate" title={selectedItem.target_path}>
                          After: {selectedItem.target_path}
                        </div>
                      </div>

                      {selectedItem.conflict_note && (
                        <div className="mt-2 flex items-center gap-1.5 rounded-lg border border-amber-500/30 bg-amber-500/10 px-2.5 py-1.5 text-[11px] text-amber-200">
                          <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                          {selectedItem.conflict_note}
                        </div>
                      )}
                    </div>

                    {/* Hybrid Scoring 5축 Breakdown */}
                    <div className="rounded-xl border border-slate-800 bg-slate-950/70 p-3 space-y-2">
                      <div className="flex items-center justify-between text-[11px] font-semibold text-slate-300">
                        <span className="flex items-center gap-1">
                          <Layers className="w-3.5 h-3.5 text-indigo-400" /> Hybrid Scoring 분석
                        </span>
                        {settings && (
                          <span className="text-[10px] text-slate-500">
                            가중치 {Math.round(settings.weights.content * 100)}/
                            {Math.round(settings.weights.filename * 100)}/
                            {Math.round(settings.weights.path * 100)}/
                            {Math.round(settings.weights.filetype * 100)}/
                            {Math.round(settings.weights.recency * 100)}
                          </span>
                        )}
                      </div>
                      {[
                        ['본문 의미 유사도', selectedItem.breakdown.content_score],
                        ['파일명 유사도', selectedItem.breakdown.filename_score],
                        ['기존 경로 연관성', selectedItem.breakdown.path_score],
                        ['파일 형식 적합도', selectedItem.breakdown.filetype_score],
                        ['시간 연관성', selectedItem.breakdown.recency_score],
                      ].map(([label, val]) => (
                        <div key={String(label)} className="space-y-0.5">
                          <div className="flex justify-between text-[11px]">
                            <span className="text-slate-400">{label}</span>
                            <span className="text-slate-200 font-mono">
                              {Number(val).toFixed(1)}
                            </span>
                          </div>
                          <div className="h-1.5 rounded-full bg-slate-800 overflow-hidden">
                            <div
                              className="h-full rounded-full bg-indigo-500"
                              style={{ width: `${Math.min(100, Number(val))}%` }}
                            />
                          </div>
                        </div>
                      ))}
                      {selectedItem.breakdown.feedback_boost > 0 && (
                        <div className="text-[11px] text-emerald-300 pt-1">
                          + 사용자 수동 분류 피드백 학습 보너스 (+
                          {selectedItem.breakdown.feedback_boost.toFixed(1)}점)
                        </div>
                      )}
                    </div>

                    {/* 대상 폴더 수동 수정 (피드백 학습 연동) */}
                    <div className="space-y-2">
                      <label className="block text-[11px] font-medium text-slate-400">
                        대상 폴더 변경 (변경 시 사용자 피드백으로 자동 학습됨)
                      </label>
                      {selectedItem.top_candidates.length > 0 && (
                        <div className="flex flex-wrap gap-1.5">
                          {selectedItem.top_candidates.map((cand) => (
                            <button
                              key={cand.folder}
                              disabled={selectedItem.status === 'applied'}
                              onClick={() => {
                                setCustomFolderInput(cand.folder)
                                onPatchItem(selectedItem.item_id, { target_folder: cand.folder })
                              }}
                              className={`rounded-lg border px-2 py-1 text-[11px] transition ${
                                selectedItem.target_folder === cand.folder
                                  ? 'border-indigo-400 bg-indigo-500/20 text-indigo-200'
                                  : 'border-slate-700 bg-slate-800/70 text-slate-300 hover:border-indigo-500/50'
                              }`}
                            >
                              {cand.folder} ({Math.round(cand.score)}점)
                            </button>
                          ))}
                        </div>
                      )}
                      <div className="flex gap-1.5">
                        <select
                          disabled={selectedItem.status === 'applied'}
                          value={knownFolders.includes(customFolderInput) ? customFolderInput : ''}
                          onChange={(e) => {
                            if (e.target.value) {
                              setCustomFolderInput(e.target.value)
                              onPatchItem(selectedItem.item_id, { target_folder: e.target.value })
                            }
                          }}
                          className="w-40 rounded-lg border border-slate-700 bg-slate-950 px-2 py-1.5 text-[11px] text-slate-200 focus:border-indigo-500 focus:outline-none"
                        >
                          <option value="">빠른 선택...</option>
                          {knownFolders.map((f) => (
                            <option key={f} value={f}>
                              {f}
                            </option>
                          ))}
                        </select>
                        <input
                          value={customFolderInput}
                          onChange={(e) => setCustomFolderInput(e.target.value)}
                          placeholder="직접 폴더 경로 입력"
                          className="flex-1 rounded-lg border border-slate-700 bg-slate-950 px-2.5 py-1.5 text-xs text-slate-100 focus:border-indigo-500 focus:outline-none"
                        />
                        <button
                          disabled={selectedItem.status === 'applied' || !customFolderInput.trim()}
                          onClick={() =>
                            onPatchItem(selectedItem.item_id, {
                              target_folder: customFolderInput.trim(),
                            })
                          }
                          className="rounded-lg bg-slate-800 border border-slate-700 px-3 py-1.5 text-xs text-slate-200 hover:bg-indigo-600 hover:border-indigo-500 disabled:opacity-40"
                        >
                          적용
                        </button>
                      </div>
                    </div>

                    {/* 파일명 자동 표준화 토글 */}
                    {selectedItem.recommended_standard_name && (
                      <div className="flex items-center justify-between gap-2 rounded-xl border border-slate-800 bg-slate-950/60 px-3 py-2.5">
                        <div className="min-w-0">
                          <div className="text-[11px] text-slate-400">표준 파일명 추천</div>
                          <div className="text-xs font-mono text-emerald-300 truncate mt-0.5">
                            {selectedItem.recommended_standard_name}
                          </div>
                        </div>
                        <button
                          disabled={selectedItem.status === 'applied'}
                          onClick={() =>
                            onPatchItem(selectedItem.item_id, {
                              use_standard_name: !selectedItem.use_standard_name,
                            })
                          }
                          className={`shrink-0 rounded-lg px-2.5 py-1 text-[11px] font-medium border ${
                            selectedItem.use_standard_name
                              ? 'border-emerald-500/50 bg-emerald-500/20 text-emerald-200'
                              : 'border-slate-700 bg-slate-800 text-slate-300'
                          }`}
                        >
                          {selectedItem.use_standard_name ? '적용 중' : '사용하기'}
                        </button>
                      </div>
                    )}

                    {/* 추출 키워드 & 본문 추출 내용(펼치기/접기) */}
                    <div className="space-y-2">
                      {selectedItem.keywords.length > 0 && (
                        <div className="flex flex-wrap gap-1">
                          {selectedItem.keywords.slice(0, 10).map((kw) => (
                            <span
                              key={kw}
                              className="inline-flex items-center gap-1 rounded-md bg-slate-800/90 px-2 py-0.5 text-[10px] text-slate-300"
                            >
                              <Tag className="w-2.5 h-2.5 text-indigo-400" /> {kw}
                            </span>
                          ))}
                        </div>
                      )}
                      <div className="rounded-xl border border-slate-800 bg-slate-950/80 p-3">
                        <div className="flex items-center justify-between mb-1.5">
                          <span className="text-[10px] font-semibold text-slate-400">
                            AI가 읽은 문서 본문 내용
                          </span>
                          {(selectedItem.extracted_excerpt?.length ?? 0) > 220 && (
                            <button
                              onClick={() => setExpandExcerpt((v) => !v)}
                              className="inline-flex items-center gap-0.5 text-[10px] text-indigo-400 hover:text-indigo-300"
                            >
                              {expandExcerpt ? (
                                <>
                                  접기 <ChevronUp className="w-3 h-3" />
                                </>
                              ) : (
                                <>
                                  전체 보기 <ChevronDown className="w-3 h-3" />
                                </>
                              )}
                            </button>
                          )}
                        </div>
                        <div
                          className={`text-[11px] text-slate-400 leading-relaxed whitespace-pre-wrap overflow-y-auto ${
                            expandExcerpt ? 'max-h-60' : 'max-h-24'
                          }`}
                        >
                          {(expandExcerpt
                            ? selectedItem.extracted_excerpt || selectedItem.text_preview
                            : selectedItem.text_preview) || '(추출된 텍스트 없음)'}
                        </div>
                      </div>
                    </div>
                  </>
                )}
              </div>
            </div>
          )}

          {/* 하단 일괄 정리 & 되돌리기 액션 바 */}
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-slate-800 bg-slate-900/90 px-5 py-3.5">
            <div className="flex items-center gap-3 text-xs text-slate-400">
              <CheckCircle2 className="w-4 h-4 text-emerald-400" />
              <span>
                이동 전후 <strong className="text-slate-200">SHA-256 무결성 검증</strong> 및{' '}
                <strong className="text-slate-200">배치 단위 전체 Undo</strong>를 지원합니다.
              </span>
            </div>
            <div className="flex items-center gap-2.5">
              <button
                disabled={busy || !canUndo}
                onClick={onUndoLatest}
                className="inline-flex items-center gap-1.5 rounded-xl border border-slate-700 bg-slate-800 px-4 py-2 text-xs font-semibold text-slate-200 hover:bg-slate-700 disabled:opacity-40 transition"
              >
                <RotateCcw className="w-3.5 h-3.5" /> 되돌리기
              </button>
              <button
                disabled={busy || selectedToApplyCount === 0}
                onClick={onApplySelected}
                className="inline-flex items-center gap-1.5 rounded-xl bg-indigo-600 px-5 py-2 text-xs font-semibold text-white hover:bg-indigo-500 disabled:opacity-40 shadow-lg shadow-indigo-600/20 transition"
              >
                <Play className="w-3.5 h-3.5" /> {selectedToApplyCount}개 파일 정리하기
              </button>
            </div>
          </div>
        </>
      )}
    </div>
  )
}
