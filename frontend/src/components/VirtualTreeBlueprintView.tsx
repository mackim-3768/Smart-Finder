import { Fragment, useMemo, useState } from 'react'
import {
  Check,
  ChevronDown,
  ChevronRight,
  Copy,
  ExternalLink,
  FolderPlus,
  Pencil,
  RefreshCw,
  Sparkles,
} from 'lucide-react'
import { formatBytes, formatDateTime } from '../api'
import type { EvolutionRunResult, FolderTreeNode, VirtualTreeSnapshot } from '../types'
import { MacFolderIcon } from './FinderView'

interface Props {
  snapshot: VirtualTreeSnapshot | null
  evolutionRuns: EvolutionRunResult[]
  busy: boolean
  onRebuildMode: (mode: 'hybrid' | 'auto_cluster') => void
  onRunEvolution: () => void
  onAddScanFolder: () => void
  onRunDemo: () => void
  onOpenVirtualFolder: (folderPath: string) => void
  onRenameVirtualFolder: (oldFolder: string, newFolder: string) => void
  onOpenFile: (filePath: string) => void
  onJumpRealFolder: (parentDir: string, filePath: string) => void
  onNotify: (msg: string, tone?: 'info' | 'error') => void
}

const SOURCE_LABEL: Record<string, string> = {
  cluster_llm: 'AI 자율 군집',
  taxonomy: '프로젝트 연관',
  existing_folder: '기존 구조',
  version_history: '버전 이력',
  duplicate: '중복 사본',
  review: '검토',
  project_root: '프로젝트',
}

export function VirtualTreeBlueprintView({
  snapshot,
  evolutionRuns,
  busy,
  onRebuildMode,
  onRunEvolution,
  onAddScanFolder,
  onRunDemo,
  onOpenVirtualFolder,
  onRenameVirtualFolder,
  onOpenFile,
  onJumpRealFolder,
  onNotify,
}: Props) {
  const [expandedNodes, setExpandedNodes] = useState<Record<string, boolean>>({})
  const [expandedRow, setExpandedRow] = useState<string | null>(null)
  const [showEvolutionLog, setShowEvolutionLog] = useState(false)
  const [editingFolder, setEditingFolder] = useState<string | null>(null)
  const [editValue, setEditValue] = useState('')
  const [copiedMd, setCopiedMd] = useState(false)

  const mappingsByFolder = useMemo(() => {
    const map: Record<string, VirtualTreeSnapshot['mappings']> = {}
    snapshot?.mappings.forEach((m) => {
      if (!map[m.virtual_folder]) map[m.virtual_folder] = []
      map[m.virtual_folder].push(m)
    })
    return map
  }, [snapshot])

  const isExpanded = (id: string) => expandedNodes[id] !== false
  const toggleNode = (id: string) =>
    setExpandedNodes((prev) => ({ ...prev, [id]: !(prev[id] !== false) }))

  const handleCopyMarkdown = async () => {
    if (!snapshot?.tree_markdown) return
    try {
      await navigator.clipboard.writeText(snapshot.tree_markdown)
      setCopiedMd(true)
      onNotify('AI 폴더 트리 구조표(Markdown)를 복사했습니다.')
      window.setTimeout(() => setCopiedMd(false), 1800)
    } catch {
      onNotify('복사 실패', 'error')
    }
  }

  const renderTreeNode = (node: FolderTreeNode) => {
    const open = isExpanded(node.node_id)
    const hasSub = node.children.length > 0

    return (
      <div key={node.node_id}>
        <div
          className="group flex items-center justify-between gap-2 rounded-lg py-1.5 pr-2 hover:bg-black/[0.04]"
          style={{ paddingLeft: `${node.depth * 18 + 6}px` }}
        >
          <div className="flex items-center gap-1.5 min-w-0">
            <button
              type="button"
              onClick={() => toggleNode(node.node_id)}
              className="w-4 h-4 flex items-center justify-center text-[#86868b]"
            >
              {hasSub ? (
                open ? (
                  <ChevronDown className="w-3.5 h-3.5" />
                ) : (
                  <ChevronRight className="w-3.5 h-3.5" />
                )
              ) : null}
            </button>
            <button
              type="button"
              onClick={() => onOpenVirtualFolder(node.full_path)}
              className="flex items-center gap-1.5 min-w-0 text-left"
            >
              <MacFolderIcon size={16} />
              <span className="text-[13px] font-medium text-[#1d1d1f] group-hover:text-[#007aff] truncate">
                {node.name}
              </span>
            </button>
            <span className="text-[11px] text-[#86868b] shrink-0">{node.file_count}</span>
            <span className="text-[10px] rounded-full bg-[#f5f5f7] border border-black/[0.06] px-2 py-0.5 text-[#6e6e73] shrink-0">
              연관성 {Math.round(node.cohesion_score)}%
            </span>
          </div>

          <div className="flex items-center gap-1 opacity-0 group-hover:opacity-100 transition">
            <button
              type="button"
              onClick={() => {
                setEditingFolder(node.full_path)
                setEditValue(node.full_path)
              }}
              title="가상 폴더명 변경"
              className="rounded p-1 text-[#86868b] hover:bg-black/5 hover:text-[#1d1d1f]"
            >
              <Pencil className="w-3 h-3" />
            </button>
            <button
              type="button"
              onClick={() => onOpenVirtualFolder(node.full_path)}
              className="rounded-md bg-[#007aff] px-2 py-0.5 text-[11px] text-white"
            >
              열기
            </button>
          </div>
        </div>

        {editingFolder === node.full_path && (
          <div
            className="flex items-center gap-1.5 py-1 pr-2"
            style={{ paddingLeft: `${node.depth * 18 + 28}px` }}
          >
            <input
              autoFocus
              value={editValue}
              onChange={(e) => setEditValue(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter' && editValue.trim()) {
                  onRenameVirtualFolder(node.full_path, editValue.trim())
                  setEditingFolder(null)
                }
                if (e.key === 'Escape') setEditingFolder(null)
              }}
              className="flex-1 max-w-sm rounded-md border border-[#007aff] bg-white px-2 py-1 text-xs focus:outline-none"
            />
            <button
              type="button"
              onClick={() => {
                if (editValue.trim()) onRenameVirtualFolder(node.full_path, editValue.trim())
                setEditingFolder(null)
              }}
              className="rounded-md bg-[#007aff] px-2.5 py-1 text-[11px] text-white"
            >
              저장
            </button>
            <button
              type="button"
              onClick={() => setEditingFolder(null)}
              className="text-[11px] text-[#86868b]"
            >
              취소
            </button>
          </div>
        )}

        {hasSub && open && <div>{node.children.map((ch) => renderTreeNode(ch))}</div>}
      </div>
    )
  }

  return (
    <div className="h-full overflow-y-auto bg-white p-6 space-y-6">
      {/* 상단 깔끔한 macOS 스타일 헤더 */}
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[#e5e5ea] pb-4">
        <div>
          <h2 className="text-[18px] font-semibold text-[#1d1d1f]">AI 폴더 트리 구조표</h2>
          <p className="text-[12px] text-[#6e6e73] mt-0.5">
            원본 파일은 옮기지 않고, 아무 데나 둔 파일들을 AI가 프로젝트·작업 연관성으로 묶어 만든
            가상 폴더 구조입니다.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div className="inline-flex rounded-lg border border-black/10 bg-[#f5f5f7] p-0.5 text-[11px]">
            <button
              type="button"
              disabled={busy}
              onClick={() => onRebuildMode('hybrid')}
              className={`rounded-md px-2.5 py-1 font-medium transition ${
                snapshot?.mode !== 'auto_cluster'
                  ? 'bg-white text-[#1d1d1f] shadow-sm'
                  : 'text-[#6e6e73]'
              }`}
            >
              프로젝트 + 군집
            </button>
            <button
              type="button"
              disabled={busy}
              onClick={() => onRebuildMode('auto_cluster')}
              className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 font-medium transition ${
                snapshot?.mode === 'auto_cluster'
                  ? 'bg-white text-[#1d1d1f] shadow-sm'
                  : 'text-[#6e6e73]'
              }`}
            >
              {busy && <RefreshCw className="w-3 h-3 animate-spin" />}
              순수 AI 자율 군집
            </button>
          </div>

          <button
            type="button"
            disabled={busy}
            onClick={onRunEvolution}
            className="inline-flex items-center gap-1 rounded-lg bg-[#007aff] px-3 py-1.5 text-[12px] font-medium text-white hover:bg-[#0063e1] disabled:opacity-40"
          >
            <Sparkles className="w-3.5 h-3.5" /> 지금 진화
          </button>

          <button
            type="button"
            disabled={busy}
            onClick={onAddScanFolder}
            className="inline-flex items-center gap-1 rounded-lg border border-black/10 bg-[#f5f5f7] px-3 py-1.5 text-[12px] font-medium text-[#1d1d1f] hover:bg-black/5"
          >
            <FolderPlus className="w-3.5 h-3.5 text-[#007aff]" /> 폴더 추가
          </button>

          <button
            type="button"
            disabled={!snapshot?.tree_markdown}
            onClick={() => void handleCopyMarkdown()}
            className="inline-flex items-center gap-1 rounded-lg border border-black/10 bg-[#f5f5f7] px-3 py-1.5 text-[12px] font-medium text-[#1d1d1f] hover:bg-black/5 disabled:opacity-40"
          >
            {copiedMd ? <Check className="w-3.5 h-3.5 text-emerald-600" /> : <Copy className="w-3.5 h-3.5" />}
            {copiedMd ? '복사됨' : '구조표 복사'}
          </button>
        </div>
      </div>

      {evolutionRuns.length > 0 && (
        <div className="rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] overflow-hidden">
          <button
            type="button"
            onClick={() => setShowEvolutionLog((v) => !v)}
            className="w-full flex items-center justify-between px-4 py-2.5 text-left text-[12px] hover:bg-black/[0.02]"
          >
            <span className="flex items-center gap-2 min-w-0">
              <Sparkles className="w-3.5 h-3.5 text-[#007aff] shrink-0" />
              <span className="font-semibold text-[#1d1d1f]">
                AI 자동 진화 {evolutionRuns[0].generation}세대
              </span>
              <span className="text-[#6e6e73] truncate">{evolutionRuns[0].summary}</span>
            </span>
            <span className="text-[11px] text-[#007aff] shrink-0 ml-2">
              {showEvolutionLog ? '접기' : `변경 내역 (${evolutionRuns[0].changes_count}건)`}
            </span>
          </button>

          {showEvolutionLog && (
            <div className="border-t border-[#e5e5ea] bg-white px-4 py-3 space-y-3 max-h-64 overflow-y-auto">
              {evolutionRuns.slice(0, 5).map((run) => (
                <div key={run.run_id} className="space-y-1.5">
                  <div className="flex items-center justify-between text-[11px] text-[#86868b]">
                    <span className="font-semibold text-[#1d1d1f]">
                      {run.generation}세대 · {run.summary}
                    </span>
                    <span>
                      응집도 {Math.round(run.avg_cohesion_before)}% →{' '}
                      <strong className="text-[#007aff]">{Math.round(run.avg_cohesion_after)}%</strong> ·{' '}
                      {formatDateTime(run.created_at)}
                    </span>
                  </div>
                  <div className="space-y-1">
                    {run.changes.slice(0, 12).map((ch, idx) => (
                      <div
                        key={`${run.run_id}-${idx}`}
                        className="flex items-center justify-between gap-2 rounded-lg bg-[#f5f5f7] px-2.5 py-1.5 text-[11px]"
                      >
                        <div className="min-w-0">
                          <span className="font-medium text-[#1d1d1f]">
                            {ch.kind === 'rehome'
                              ? '재배치'
                              : ch.kind === 'merge'
                                ? '폴더 병합'
                                : '폴더 분화'}
                            : {ch.title}
                          </span>
                          <span className="text-[#6e6e73] ml-2">{ch.reason}</span>
                        </div>
                        <span className="font-mono text-[10px] text-[#007aff] shrink-0">
                          {ch.to_folder.split('/').slice(-2).join('/')}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}

      {!snapshot || snapshot.total_files === 0 ? (
        <div className="rounded-2xl border border-dashed border-black/15 bg-[#f5f5f7]/60 p-12 text-center space-y-3">
          <p className="text-sm font-medium text-[#1d1d1f]">아직 분석된 파일이 없습니다</p>
          <p className="text-xs text-[#6e6e73]">
            내 PC 폴더를 추가 스캔하거나 데모 파일로 AI 폴더 트리를 바로 만들어 보세요.
          </p>
          <div className="flex justify-center gap-2 pt-1">
            <button
              type="button"
              onClick={onAddScanFolder}
              className="rounded-lg border border-black/10 bg-white px-4 py-1.5 text-xs font-medium text-[#1d1d1f]"
            >
              폴더 스캔
            </button>
            <button
              type="button"
              onClick={onRunDemo}
              className="rounded-lg bg-[#007aff] px-4 py-1.5 text-xs font-medium text-white"
            >
              데모로 체험하기
            </button>
          </div>
        </div>
      ) : (
        <>
          {/* 계층형 폴더 트리 */}
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            {snapshot.tree_nodes.map((rootNode) => (
              <div
                key={rootNode.node_id}
                className="rounded-xl border border-[#e5e5ea] bg-[#fbfbfd] p-3"
              >
                {renderTreeNode(rootNode)}
              </div>
            ))}
          </div>

          {/* AI 폴더 트리 구조표 (Table) */}
          <div className="rounded-xl border border-[#e5e5ea] overflow-x-auto bg-white">
            <table className="w-full text-left border-collapse text-[12px]">
              <thead className="bg-[#f5f5f7] border-b border-[#e5e5ea] text-[11px] text-[#6e6e73] whitespace-nowrap">
                <tr>
                  <th className="py-2 pl-4 pr-3 font-semibold">프로젝트</th>
                  <th className="py-2 px-3 font-semibold">AI 폴더 경로</th>
                  <th className="py-2 px-3 font-semibold">방식</th>
                  <th className="py-2 px-3 font-semibold text-right">파일 수</th>
                  <th className="py-2 px-3 font-semibold text-right">용량</th>
                  <th className="py-2 px-3 font-semibold w-28">작업 연관성</th>
                  <th className="py-2 px-3 font-semibold">AI 설계 근거</th>
                  <th className="py-2 pr-4 pl-2 font-semibold text-right">탐색</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[#f0f0f3]">
                {snapshot.structure_table.map((row) => {
                  const open = expandedRow === row.folder_path
                  const files = mappingsByFolder[row.folder_path] ?? []
                  return (
                    <Fragment key={row.folder_path}>
                      <tr
                        onClick={() => setExpandedRow(open ? null : row.folder_path)}
                        className={`cursor-pointer transition ${
                          open ? 'bg-[#007aff]/[0.06]' : 'hover:bg-[#f5f5f7]/70'
                        }`}
                      >
                        <td className="py-2 pl-4 pr-3 font-medium text-[#1d1d1f] whitespace-nowrap">
                          {row.project_group}
                        </td>
                        <td className="py-2 px-3 font-mono text-[11px] text-[#007aff]">
                          {row.folder_path}
                        </td>
                        <td className="py-2 px-3 text-[11px] text-[#6e6e73] whitespace-nowrap">
                          {SOURCE_LABEL[row.source_type] ?? row.source_type}
                        </td>
                        <td className="py-2 px-3 text-right font-semibold text-[#1d1d1f]">
                          {row.file_count}
                        </td>
                        <td className="py-2 px-3 text-right text-[#6e6e73] whitespace-nowrap">
                          {formatBytes(row.total_size_bytes)}
                        </td>
                        <td className="py-2 px-3">
                          <div className="flex items-center gap-1.5">
                            <div className="flex-1 h-1.5 rounded-full bg-[#e5e5ea] overflow-hidden">
                              <div
                                className="h-full rounded-full bg-[#007aff]"
                                style={{ width: `${Math.min(100, row.cohesion_score)}%` }}
                              />
                            </div>
                            <span className="text-[11px] text-[#6e6e73] w-8 text-right">
                              {Math.round(row.cohesion_score)}%
                            </span>
                          </div>
                        </td>
                        <td className="py-2 px-3 text-[11px] text-[#6e6e73] max-w-sm truncate">
                          {row.rationale}
                        </td>
                        <td className="py-2 pr-4 pl-2 text-right whitespace-nowrap">
                          <button
                            type="button"
                            onClick={(e) => {
                              e.stopPropagation()
                              onOpenVirtualFolder(row.folder_path)
                            }}
                            className="rounded-md bg-[#007aff] px-2.5 py-1 text-[11px] font-medium text-white hover:bg-[#0063e1]"
                          >
                            열기
                          </button>
                        </td>
                      </tr>

                      {open && (
                        <tr className="bg-[#f9f9fb]">
                          <td colSpan={8} className="px-5 py-3 space-y-1.5">
                            {files.map((mf) => (
                              <div
                                key={mf.file_id}
                                className="flex items-center justify-between gap-2 rounded-lg border border-[#e5e5ea] bg-white px-3 py-1.5 text-xs"
                              >
                                <div className="min-w-0">
                                  <div className="font-medium text-[#1d1d1f] truncate">
                                    {mf.filename}
                                  </div>
                                  <div className="text-[10px] font-mono text-[#86868b] truncate">
                                    실제 위치: {mf.source_path}
                                  </div>
                                </div>
                                <div className="flex items-center gap-1.5 shrink-0">
                                  <button
                                    type="button"
                                    onClick={() => onOpenFile(mf.source_path)}
                                    className="inline-flex items-center gap-1 rounded bg-[#007aff] px-2 py-0.5 text-[11px] text-white"
                                  >
                                    <ExternalLink className="w-3 h-3" /> 열기
                                  </button>
                                  <button
                                    type="button"
                                    onClick={() => onJumpRealFolder(mf.parent_dir, mf.source_path)}
                                    className="rounded border border-black/10 bg-[#f5f5f7] px-2 py-0.5 text-[11px] text-[#1d1d1f]"
                                  >
                                    실제 폴더
                                  </button>
                                </div>
                              </div>
                            ))}
                          </td>
                        </tr>
                      )}
                    </Fragment>
                  )
                })}
              </tbody>
            </table>
          </div>
        </>
      )}
    </div>
  )
}
